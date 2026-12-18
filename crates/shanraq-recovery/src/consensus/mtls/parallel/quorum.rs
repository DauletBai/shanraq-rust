//! Early write acknowledgement on the same ordered, authenticated lanes.
use super::*;
use std::collections::VecDeque;
use std::sync::mpsc::TryRecvError;

struct Late {
    id: usize,
    request: Request,
    ticket: Receiver<(usize, Option<Reply>)>,
}

fn accepted(request: &Request, reply: Option<Reply>) -> bool {
    reply.is_some_and(|r| r == response(request, number(&request[34..42]), &EMPTY))
}

/// Use one instance per coordinator. Enable only after full campaign replay.
/// Failed lanes stay excluded until a fresh campaign with a new transport.
pub struct Quorum {
    inner: Parallel,
    enabled: bool,
    late: VecDeque<Late>,
    failed: [bool; 3],
    pending: Option<usize>,
}

impl Quorum {
    pub fn new(inner: Parallel) -> Self {
        Self {
            inner,
            enabled: false,
            late: VecDeque::new(),
            failed: [false; 3],
            pending: None,
        }
    }

    pub fn enable_writes(&mut self) {
        self.enabled = true;
    }

    // Each lane sends its previous reply before starting its next job.
    // Never let a newer reply erase a failed acknowledgement on that lane.
    fn retire(&mut self, barrier: bool) {
        let mut index = 0;
        while index < self.late.len() {
            let item = &self.late[index];
            let reply = if barrier || self.late.len() >= PIPELINE_DEPTH {
                item.ticket.recv().ok()
            } else {
                match item.ticket.try_recv() {
                    Ok(v) => Some(v),
                    Err(TryRecvError::Disconnected) => None,
                    Err(TryRecvError::Empty) => {
                        index += 1;
                        continue;
                    }
                }
            };
            if !reply.is_some_and(|(id, r)| id == item.id && accepted(&item.request, r)) {
                self.failed[item.id] = true;
            }
            self.late.remove(index);
        }
    }

    fn send(&mut self, mut frames: Frames, payload: &[u8]) -> Replies {
        self.pending = None;
        if !self.enabled {
            return self.inner.dispatch(frames, payload);
        }
        let early = frames
            .iter()
            .all(|f| f.is_some_and(|r| matches!(r[0], ACCEPT | BATCH)));
        self.retire(!early);
        if !early || self.failed.contains(&true) {
            self.retire(true);
            for (id, frame) in frames.iter_mut().enumerate() {
                if self.failed[id] {
                    *frame = None;
                }
            }
            return self.inner.dispatch(frames, payload);
        }
        let ticket = self.inner.enqueue(frames, payload);
        let mut replies = [None; 3];
        let mut seen = [false; 3];
        let mut confirmed = 0;
        while let Ok((id, reply)) = ticket.recv() {
            if seen[id] {
                continue;
            }
            seen[id] = true;
            self.retire(false);
            if self.failed[id] || !accepted(frames[id].as_ref().unwrap(), reply) {
                self.failed[id] = true;
                continue;
            }
            replies[id] = reply;
            confirmed += 1;
            if confirmed == 2 {
                if let Some(id) = seen.iter().position(|v| !v)
                    && !self.failed[id]
                {
                    self.pending = Some(id);
                    self.late.push_back(Late {
                        id,
                        request: frames[id].unwrap(),
                        ticket,
                    });
                }
                break;
            }
        }
        replies
    }
}

impl Transport for Quorum {
    fn pending_write(&self) -> Option<usize> {
        self.pending
    }

    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        self.pending = None;
        self.retire(true);
        if *self.failed.get(usize::from(id))? {
            return None;
        }
        self.inner.exchange(id, request)
    }

    fn broadcast(&mut self, frames: Frames) -> Replies {
        self.send(frames, &[])
    }
}

impl BatchTransport for Quorum {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        self.send(frames, payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(kind: u8, slot: u64) -> Frames {
        std::array::from_fn(|id| {
            let mut req = [0; BODY + command::SIZE];
            req[0] = kind;
            req[1] = id as u8;
            req[34..42].copy_from_slice(&4u64.to_be_bytes());
            req[42..BODY].copy_from_slice(&slot.to_be_bytes());
            Some(req)
        })
    }

    fn gated(corrupt: bool) -> (Quorum, SyncSender<()>) {
        let (release, gate) = sync_channel(1);
        let mut gate = Some(gate);
        let lanes = std::array::from_fn(|id| {
            let (send, jobs) = sync_channel::<Job>(PIPELINE_DEPTH);
            let wait = if id == 2 { gate.take() } else { None };
            let thread = std::thread::spawn(move || {
                for (i, job) in jobs.into_iter().enumerate() {
                    let mut ballot = 4;
                    if i == 0
                        && let Some(ref wait) = wait
                    {
                        wait.recv_timeout(Duration::from_secs(5)).unwrap();
                        if corrupt {
                            ballot = 8;
                        }
                    }
                    let reply = response(&job.header, ballot, &EMPTY);
                    let _ = job.reply.send((id, Some(reply)));
                }
            });
            Lane {
                send: Some(send),
                thread: Some(thread),
            }
        });
        let mut links = Quorum::new(Parallel { lanes });
        links.enable_writes();
        (links, release)
    }

    #[test]
    fn third_lane_can_lag_a_bounded_window_then_rejoin() {
        let (mut links, release) = gated(false);
        for i in 0..PIPELINE_DEPTH {
            let replies = links.broadcast(frames(ACCEPT, i as u64));
            assert_eq!(links.pending_write(), Some(2));
            assert!(replies[0].is_some() && replies[1].is_some() && replies[2].is_none());
            assert_eq!(links.late.len(), i + 1);
        }
        release.send(()).unwrap();
        let _ = links.broadcast(frames(ACCEPT, PIPELINE_DEPTH as u64));
        assert!(links.late.len() <= PIPELINE_DEPTH);
        assert!(
            links
                .broadcast(frames(HEARTBEAT, 5))
                .iter()
                .all(Option::is_some)
        );
        assert!(links.late.is_empty());
        assert_eq!(links.pending_write(), None);
    }

    #[test]
    fn later_success_never_covers_a_bad_late_ballot() {
        let (mut links, release) = gated(true);
        for i in 0..2 {
            let _ = links.broadcast_batch(frames(BATCH, i), &[1, 2]);
            assert_eq!(links.pending_write(), Some(2));
        }
        release.send(()).unwrap();
        assert!(links.broadcast(frames(HEARTBEAT, 2))[2].is_none());
        assert_eq!(links.failed, [false, false, true]);
        let mut pair = frames(ACCEPT, 2);
        pair[1] = None;
        assert_eq!(links.broadcast(pair).iter().flatten().count(), 1);
        assert_eq!(links.pending_write(), None);
    }

    #[test]
    fn acknowledgements_bind_to_slot_voter_ballot_and_empty_body() {
        let a = frames(ACCEPT, 0)[0].unwrap();
        let vote = Some(response(&a, 4, &EMPTY));
        assert!(accepted(&a, vote));
        assert!(!accepted(&frames(ACCEPT, 1)[0].unwrap(), vote));
        assert!(!accepted(&frames(ACCEPT, 0)[1].unwrap(), vote));
        assert!(!accepted(&a, Some(response(&a, 8, &EMPTY))));
        assert!(!accepted(&a, Some(response(&a, 4, &[1; command::SIZE]))));
        assert!(!accepted(&a, None));
    }
}
