//! One bounded, ordered lane per authenticated voter. No speculative retry.
use super::*;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{Builder, JoinHandle};

struct Job {
    header: Request,
    payload: Arc<[u8]>,
}

struct Lane {
    send: Option<SyncSender<Job>>,
    responses: Receiver<Option<Reply>>,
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
        let (send, jobs) = sync_channel::<Job>(1);
        let (results, responses) = sync_channel(1);
        let worker = Builder::new()
            .name(format!("rtgs-voter-{id}"))
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let response = net.call(id, &job.header, &job.payload).ok();
                    if results.send(response).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            send: Some(send),
            responses,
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
        if payload.len() > MAX_GROUP * command::SIZE {
            return [None; 3];
        }
        let payload: Arc<[u8]> = payload.into();
        let mut pending = [false; 3];
        for (id, frame) in frames.into_iter().enumerate() {
            if let Some(header) = frame {
                let job = Job {
                    header,
                    payload: payload.clone(),
                };
                pending[id] = self.lanes[id].send.as_ref().unwrap().send(job).is_ok();
            }
        }
        std::array::from_fn(|id| {
            if pending[id] {
                self.lanes[id].responses.recv().ok().flatten()
            } else {
                None
            }
        })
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
                let (send, jobs) = sync_channel::<Job>(1);
                let (done, responses) = sync_channel(1);
                let started = started.clone();
                let gate = gates.remove(0);
                let thread = std::thread::spawn(move || {
                    let job = jobs.recv_timeout(Duration::from_secs(5)).unwrap();
                    assert_eq!(job.header[1], id as u8);
                    started.send(id).unwrap();
                    gate.recv_timeout(Duration::from_secs(5)).unwrap();
                    done.send(Some([id as u8; 40 + command::SIZE])).unwrap();
                });
                Lane {
                    send: Some(send),
                    responses,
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
}
