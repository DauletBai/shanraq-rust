//! Bounded, ordered consensus over already available commands.
use super::*;
use std::collections::VecDeque;

/// At most four rounds outstanding and MAX_GROUP command slots per call.
pub const PIPELINE_DEPTH: usize = 4;

/// Preserve FIFO order per voter. Each ticket owns its responses, indexed
/// by voter. Always drain a ticket, even if an earlier round lost quorum.
pub trait PipelineTransport: Transport {
    type Ticket;
    fn enqueue(&mut self, frames: Frames, payload: &[u8]) -> Self::Ticket;
    fn finish(&mut self, ticket: Self::Ticket) -> Replies;
}

/// Reuse one policy per writer. Adaptive mode follows ready queue depth
/// without a collection timer or a minimum fill requirement.
#[derive(Debug)]
pub struct Pipeline {
    width: usize,
    adaptive: bool,
    depth: usize,
}

impl Pipeline {
    pub fn fixed(width: usize) -> Result<Self, Error> {
        if !(1..=MAX_GROUP).contains(&width) {
            return Err(Error::InvalidGroupSize);
        }
        Ok(Self {
            width,
            adaptive: false,
            depth: PIPELINE_DEPTH,
        })
    }

    pub fn adaptive() -> Self {
        Self {
            width: 8,
            adaptive: true,
            depth: PIPELINE_DEPTH,
        }
    }

    /// Limit outstanding rounds to one when voters share a storage device.
    /// Voters still run in parallel. Independent disks can use the default
    /// four-round window. This choice never changes the batch size.
    #[must_use]
    pub fn paced(mut self) -> Self {
        self.depth = 1;
        self
    }

    /// Current cap. The last partial batch is sent immediately.
    pub fn width(&self) -> usize {
        self.width
    }

    fn adjust(&mut self, ready: usize) {
        if self.adaptive {
            // Grow one step for sustained demand. Shrink promptly after a
            // burst, retaining a small floor so the next burst can ramp up.
            let target = ready.next_power_of_two().clamp(8, MAX_GROUP / 2);
            self.width = target.min(self.width * 2);
        }
    }
}

struct Pending<T> {
    frames: Frames,
    ticket: T,
    start: usize,
    end: usize,
    kind: u8,
}

impl Coordinator {
    /// Validate the entire input before issuing any votes. Return one result
    /// per command, in order. On protocol failure even later in-flight slots
    /// can be durable. Recover and reconcile all original IDs before retry.
    pub fn submit_ready(
        &mut self,
        net: &mut impl PipelineTransport,
        policy: &mut Pipeline,
        commands: &[Command<'_>],
    ) -> Result<Vec<Result<Outcome, Error>>, Fault> {
        if !(1..=MAX_GROUP).contains(&commands.len()) {
            return Err(Error::InvalidGroupSize.into());
        }
        if !self.active.contains(&true) {
            return Err(Fault::NoQuorum);
        }
        let records = commands
            .iter()
            .map(Command::encode)
            .collect::<Result<Vec<_>, _>>()?;
        let base = self.next;
        base.checked_add(records.len() as u64)
            .ok_or(Fault::Inconsistent)?;
        policy.adjust(records.len());
        let mut pending =
            VecDeque::with_capacity(policy.depth.min(records.len().div_ceil(policy.width)));
        let mut results = Vec::with_capacity(records.len());
        let mut start = 0;
        while results.len() < records.len() {
            while pending.len() < policy.depth && start < records.len() {
                let end = (start + policy.width).min(records.len());
                let (kind, body, payload) = if end == start + 1 {
                    (ACCEPT, records[start], &[][..])
                } else {
                    let bytes = records[start..end].as_flattened();
                    (BATCH, batch::descriptor(bytes), bytes)
                };
                let frames = self.frames_at(kind, base + start as u64, &body);
                let ticket = net.enqueue(frames, payload);
                pending.push_back(Pending {
                    frames,
                    ticket,
                    start,
                    end,
                    kind,
                });
                start = end;
            }
            let round = pending.pop_front().expect("nonempty validated input");
            let replies = net.finish(round.ticket);
            let outcome = self
                .collect(&round.frames, replies, round.kind)
                .and_then(|_| {
                    for record in &records[round.start..round.end] {
                        results.push(self.apply_decision(Command::decode(record)?)?);
                    }
                    Ok(())
                });
            if let Err(fault) = outcome {
                self.active = [false; 3];
                for later in pending {
                    net.finish(later.ticket);
                }
                return Err(fault);
            }
        }
        Ok(results)
    }
}

impl Election<'_> {
    /// Use only the elected writer. Relinquish leadership on an uncertain round.
    pub fn submit_ready(
        &mut self,
        net: &mut impl PipelineTransport,
        policy: &mut Pipeline,
        commands: &[Command<'_>],
    ) -> Result<Vec<Result<Outcome, Error>>, Fault> {
        let leader = self.leader.as_mut().ok_or(Fault::NoQuorum)?;
        let result = leader.submit_ready(net, policy, commands);
        if !leader.active.contains(&true) {
            self.leader = None;
        }
        result
    }
}
