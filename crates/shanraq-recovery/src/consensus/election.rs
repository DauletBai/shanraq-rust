//! Clock-driven liveness. Only durable majority votes authorize a command.
use super::*;
use std::time::{Duration, Instant};

/// Drive one candidate per identity with regular ticks on a monotonic clock.
/// The timeout is a base delay, staggered by candidate ID. It is never a lease.
pub struct Election<'a> {
    book: Book<'a>,
    seed: Digest32,
    id: u8,
    delay: Duration,
    quiet_since: Instant,
    observations: [Option<(u64, u64)>; 3],
    highest: u64,
    pub(super) leader: Option<Coordinator>,
}

impl<'a> Election<'a> {
    pub fn new(book: Book<'a>, id: u8, timeout: Duration, now: Instant) -> Result<Self, Error> {
        if id >= 3 || timeout.is_zero() {
            return Err(Error::InvalidData);
        }
        let delay = timeout
            .checked_mul(1 + u32::from(id))
            .ok_or(Error::InvalidData)?;
        Ok(Self {
            book,
            seed: book.initial()?.1.digest,
            id,
            delay,
            quiet_since: now,
            observations: [None; 3],
            highest: 0,
            leader: None,
        })
    }

    /// A local role snapshot only. A higher ballot may already have fenced it.
    pub fn ballot(&self) -> Option<u64> {
        self.leader.as_ref().map(|c| c.ballot)
    }

    pub fn day(&self) -> Option<&Day> {
        self.leader.as_ref().map(Coordinator::day)
    }

    /// Poll followers or check the current majority. Return true while leading.
    /// Expected quorum loss demotes the writer and lets future ticks retry.
    pub fn tick(&mut self, now: Instant, net: &mut impl Transport) -> Result<bool, Fault> {
        if let Some(leader) = &mut self.leader {
            self.quiet_since = now;
            if leader.round(net, HEARTBEAT, &EMPTY).is_ok() {
                return Ok(true);
            }
            self.leader = None;
            return Ok(false);
        }
        let mut probe = [0; BODY + command::SIZE];
        probe[0] = PROBE;
        probe[2..34].copy_from_slice(&self.seed);
        let mut advanced = [None; 3];
        let mut reachable = 0;
        for (id, seen) in self.observations.iter_mut().enumerate() {
            probe[1] = id as u8;
            let Some((term, data)) = net
                .exchange(id as u8, &probe)
                .and_then(|reply| verify(&probe, &reply))
            else {
                continue;
            };
            reachable += 1;
            self.highest = self.highest.max(term);
            let update = (term, number(&data[..8]));
            if term != 0 && *seen != Some(update) {
                advanced[id] = Some(term);
            }
            *seen = Some(update);
        }
        // A stale minority must not keep a standby waiting indefinitely.
        if advanced
            .iter()
            .flatten()
            .any(|t| advanced.iter().filter(|v| **v == Some(*t)).count() >= 2)
        {
            self.quiet_since = now;
        }
        if reachable < 2 || now.saturating_duration_since(self.quiet_since) < self.delay {
            return Ok(false);
        }
        self.quiet_since = now;
        // Low two bits identify the proposer. Any probe majority intersects
        // every previously elected majority, including after a cold restart.
        let ballot = (self.highest & !3)
            .checked_add(4 + u64::from(self.id))
            .ok_or(Fault::Inconsistent)?;
        self.highest = ballot;
        match Coordinator::campaign(self.book, ballot, net) {
            Ok(leader) => {
                self.leader = Some(leader);
                Ok(true)
            }
            Err(Fault::NoQuorum | Fault::UnknownOutcome) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Never retry an ambiguous command implicitly. Reuse the original ID
    /// after recovery. Business rejections do not disable the leader.
    pub fn submit(
        &mut self,
        net: &mut impl Transport,
        command: Command<'_>,
    ) -> Result<Result<Outcome, Error>, Fault> {
        let mut leader = self.leader.take().ok_or(Fault::NoQuorum)?;
        let result = leader.submit(net, command)?;
        self.leader = Some(leader);
        Ok(result)
    }
}
