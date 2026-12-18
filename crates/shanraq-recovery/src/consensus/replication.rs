//! Reattach an original voter without changing the ballot or reapplying payments.
use super::*;

impl Voter {
    // Compare ordered commands across voters, independent of local promises,
    // ballot numbers and the voter-specific on-disk integrity chain.
    pub(super) fn prefix(&self, limit: usize) -> Vote {
        let mut hash = Sha256::new()
            .chain_update(b"shanraq-prefix-v1")
            .chain_update(self.seed);
        for (_, value) in self.votes.iter().take(limit) {
            hash.update(value);
        }
        let mut digest = EMPTY;
        digest[..32].copy_from_slice(&hash.finalize());
        (self.votes.len() as u64, digest)
    }
}

impl Coordinator {
    fn query(
        &self,
        net: &mut impl Transport,
        id: u8,
        kind: u8,
        slot: u64,
        value: &Record,
    ) -> Result<Vote, Fault> {
        let mut req = self.frame(kind, slot, value);
        req[1] = id;
        if kind == PROBE {
            req[34..42].fill(0);
        }
        net.exchange(id, &req)
            .and_then(|reply| verify(&req, &reply))
            .ok_or(Fault::Unavailable)
    }

    /// Repair one original voter, returning the count of newly acknowledged slots.
    /// Supply its original journal. A mismatch requires a new campaign. On a
    /// transport failure the target remains excluded and a retry checks its log.
    pub fn catch_up(&mut self, net: &mut impl Transport, id: u8) -> Result<u64, Fault> {
        let target = usize::from(id);
        if target >= self.active.len() {
            return Err(Error::InvalidId.into());
        }
        self.round(net, HEARTBEAT, &EMPTY)?;
        if self.active[target] {
            return Ok(0);
        }
        // The two remaining voters have accepted the decided prefix. Keep
        // them as the only quorum throughout repair, including the final fence.
        let source = self.active.iter().position(|&a| a).ok_or(Fault::NoQuorum)? as u8;
        let (promised, _) = self.query(net, id, PROBE, 0, &EMPTY)?;
        if promised > self.ballot {
            return Err(Fault::Inconsistent);
        }
        if promised < self.ballot {
            self.query(net, id, PREPARE, 0, &EMPTY)?;
        }
        let (start, existing) = self.query(net, id, PREFIX, self.next, &EMPTY)?;
        if start > self.next
            || self.query(net, source, PREFIX, start, &EMPTY)? != (self.next, existing)
        {
            return Err(Fault::Inconsistent);
        }
        for slot in start..self.next {
            let (term, value) = self.query(net, source, READ, slot, &EMPTY)?;
            if term == 0
                || term > self.ballot
                || self.query(net, id, ACCEPT, slot, &value)? != (self.ballot, EMPTY)
            {
                return Err(Fault::Inconsistent);
            }
        }
        let complete = self.query(net, id, PREFIX, self.next, &EMPTY)?;
        if complete.0 != self.next
            || complete != self.query(net, source, PREFIX, self.next, &EMPTY)?
        {
            return Err(Fault::Inconsistent);
        }
        self.round(net, HEARTBEAT, &EMPTY)?;
        self.active[target] = true;
        Ok(self.next - start)
    }
}

impl Election<'_> {
    /// Explicit maintenance on a live leader. Losing the original majority
    /// demotes this candidate. An unreachable target can be tried again later.
    pub fn catch_up(&mut self, net: &mut impl Transport, id: u8) -> Result<u64, Fault> {
        let leader = self.leader.as_mut().ok_or(Fault::NoQuorum)?;
        let result = leader.catch_up(net, id);
        if matches!(result, Err(Fault::NoQuorum)) {
            self.leader = None;
        }
        result
    }
}
