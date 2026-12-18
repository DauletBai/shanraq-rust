//! One bounded, ordered lane per authenticated voter. No speculative retry.
use super::*;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{Builder, JoinHandle};

struct Job {
    header: Request,
    reply: SyncSender<(usize, Option<Reply>)>,
    payload: Arc<[u8]>,
}

struct Lane {
    send: Option<SyncSender<Job>>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Lane {
    fn drop(&mut self) {
        self.send.take();
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

impl Lane {
    fn start(id: usize, mut net: Network) -> io::Result<Self> {
        let (send, jobs) = sync_channel::<Job>(PIPELINE_DEPTH);

        let worker = Builder::new()
            .name(format!("rtgs-voter-{id}"))
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let response = net.call(id, &job.header, &job.payload).ok();
                    let _ = job.reply.send((id, response));
                }
            })?;
        Ok(Self {
            send: Some(send),
            thread: Some(worker),
        })
    }
}

/// Three long-lived workers. A round waits for every requested response or
/// transport failure. It never leaves a late response for a later round.
pub struct Parallel {
    lanes: [Lane; 3],
}

impl Network {
    /// Preserve the existing authentication, deadlines and session policy.
    pub fn into_parallel(mut self) -> io::Result<Parallel> {
        let mut start = |id: usize| {
            let mut net = Network {
                config: self.config.clone(),
                channels: std::array::from_fn(|_| None),
                reuse: self.reuse,
                addresses: self.addresses,
                voters: self.voters.clone(),
                timeout: self.timeout,
            };
            net.channels[id] = self.channels[id].take();
            Lane::start(id, net)
        };
        Ok(Parallel {
            lanes: [start(0)?, start(1)?, start(2)?],
        })
    }
}

impl Parallel {
    fn dispatch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        let ticket = self.enqueue(frames, payload);
        self.finish(ticket)
    }
}

impl PipelineTransport for Parallel {
    type Ticket = Receiver<(usize, Option<Reply>)>;

    fn enqueue(&mut self, frames: Frames, payload: &[u8]) -> Self::Ticket {
        // One mailbox per round. Each worker sends once, so no worker can
        // block on a later round while the caller retires an earlier one.
        let (reply, ticket) = sync_channel(3);
        if payload.len() <= MAX_GROUP * command::SIZE {
            let payload: Arc<[u8]> = payload.into();
            for (id, frame) in frames.into_iter().enumerate() {
                if let Some(header) = frame {
                    let job = Job {
                        header,
                        payload: payload.clone(),
                        reply: reply.clone(),
                    };
                    let _ = self.lanes[id].send.as_ref().unwrap().send(job);
                }
            }
        }
        ticket
    }

    fn finish(&mut self, ticket: Self::Ticket) -> Replies {
        let mut replies = [None; 3];
        for (id, reply) in ticket {
            replies[id] = reply;
        }
        replies
    }
}

impl Transport for Parallel {
    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        let mut frames = [None; 3];
        *frames.get_mut(usize::from(id))? = Some(*request);
        self.dispatch(frames, &[])[usize::from(id)]
    }
    fn broadcast(&mut self, frames: Frames) -> Replies {
        self.dispatch(frames, &[])
    }
}
impl BatchTransport for Parallel {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        self.dispatch(frames, payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_outstanding_requests_and_reverse_order_replies() {
        let (started, observed) = sync_channel(3);
        let (release, mut gates): (Vec<_>, Vec<_>) = (0..3).map(|_| sync_channel::<()>(0)).unzip();
        let mut transport = Parallel {
            lanes: std::array::from_fn(|id| {
                let (send, jobs) = sync_channel::<Job>(PIPELINE_DEPTH);

                let started = started.clone();
                let gate = gates.remove(0);
                let thread = std::thread::spawn(move || {
                    let job = jobs.recv_timeout(Duration::from_secs(5)).unwrap();
                    assert_eq!(job.header[1], id as u8);
                    started.send(id).unwrap();
                    gate.recv_timeout(Duration::from_secs(5)).unwrap();
                    job.reply
                        .send((id, Some([id as u8; 40 + command::SIZE])))
                        .unwrap();
                });
                Lane {
                    send: Some(send),
                    thread: Some(thread),
                }
            }),
        };
        let run = std::thread::spawn(move || {
            transport.broadcast(std::array::from_fn(|id| {
                Some([id as u8; BODY + command::SIZE])
            }))
        });
        let mut seen = [false; 3];
        for _ in 0..3 {
            seen[observed.recv_timeout(Duration::from_secs(5)).unwrap()] = true;
        }
        assert!(seen.into_iter().all(|v| v));
        for gate in release.into_iter().rev() {
            gate.send(()).unwrap();
        }
        for (id, reply) in run.join().unwrap().iter().enumerate() {
            assert_eq!(reply.unwrap()[0], id as u8);
        }
    }

    #[test]
    fn fast_lane_finishes_next_slot_before_slow_first_reply() {
        let (release, gate) = sync_channel(1);
        let mut slow = Some(gate);
        let (advanced, signal) = sync_channel(1);
        let mut links = Parallel {
            lanes: std::array::from_fn(|id| {
                let (send, jobs) = sync_channel::<Job>(PIPELINE_DEPTH);
                let gate = if id == 2 { slow.take() } else { None };
                let advanced = advanced.clone();
                let thread = std::thread::spawn(move || {
                    for slot in 0..2 {
                        let job = jobs.recv_timeout(Duration::from_secs(5)).unwrap();
                        assert_eq!(job.header[0], slot);
                        if slot == 0 && id == 2 {
                            gate.as_ref()
                                .unwrap()
                                .recv_timeout(Duration::from_secs(5))
                                .unwrap();
                        }
                        job.reply
                            .send((id, Some([slot; 40 + command::SIZE])))
                            .unwrap();
                        if slot == 1 && id == 0 {
                            advanced.send(()).unwrap();
                        }
                    }
                });
                Lane {
                    send: Some(send),
                    thread: Some(thread),
                }
            }),
        };
        let a = links.enqueue([Some([0; BODY + command::SIZE]); 3], &[]);
        let b = links.enqueue([Some([1; BODY + command::SIZE]); 3], &[]);
        signal.recv_timeout(Duration::from_secs(5)).unwrap();
        release.send(()).unwrap();
        assert_eq!(links.finish(a), [Some([0; 40 + command::SIZE]); 3]);
        assert_eq!(links.finish(b), [Some([1; 40 + command::SIZE]); 3]);
    }
}

mod quorum;
pub use quorum::Quorum;
