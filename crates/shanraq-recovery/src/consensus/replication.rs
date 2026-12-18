//! Reattach an original voter without changing the ballot or reapplying payments.
use super::*;

impl Voter {
    // Compare ordered commands across voters, independent of local promises,
    // ballot numbers and the voter-specific on-disk integrity chain.
    pub(super) fn prefix(&mut self, limit: usize) -> Vote {
        // Cache just one hash state. Appends preserve it, while an overlapping
        // ACCEPT invalidates it. Smaller repair probes do not evict it.
        let end = limit.min(self.votes.len());
        let (start, mut hash) = self
            .prefix_cache
            .as_ref()
            .filter(|(len, _)| *len <= end)
            .cloned()
            .unwrap_or_else(|| {
                (
                    0,
                    Sha256::new()
                        .chain_update(b"shanraq-prefix-v1")
                        .chain_update(self.seed),
                )
            });
        for (_, value) in &self.votes[start..end] {
            hash.update(value);
        }
        if self.prefix_cache.as_ref().is_none_or(|(len, _)| *len < end) {
            self.prefix_cache = Some((end, hash.clone()));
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
        self.repair(net, id, |leader, net, source, start| {
            for slot in start..leader.next {
                let value = leader.read_slot(net, source, slot)?;
                leader.copy_one(net, id, slot, &value)?;
            }
            Ok(())
        })
    }

    /// Share a journal sync across up to MAX_GROUP missing slots on the
    /// returning voter. A lost acknowledgement still requires a fresh
    /// prefix check. Never count the target toward its own repair quorum.
    pub fn catch_up_batched(
        &mut self,
        net: &mut impl BatchTransport,
        id: u8,
    ) -> Result<u64, Fault> {
        self.repair(net, id, |leader, net, source, mut start| {
            let mut payload = Vec::new();
            while start < leader.next {
                let count = (leader.next - start).min(MAX_GROUP as u64);
                if count == 1 {
                    let value = leader.read_slot(net, source, start)?;
                    return leader.copy_one(net, id, start, &value);
                }
                payload.clear();
                payload.reserve_exact(count as usize * command::SIZE);
                for slot in start..start + count {
                    payload.extend_from_slice(&leader.read_slot(net, source, slot)?);
                }
                let mut request = leader.frame(BATCH, start, &batch::descriptor(&payload));
                request[1] = id;
                let mut frames = [None; 3];
                frames[id as usize] = Some(request);
                let replies = net.broadcast_batch(frames, &payload);
                let vote = replies[id as usize]
                    .and_then(|r| verify(&request, &r))
                    .ok_or(Fault::Unavailable)?;
                if vote != (leader.ballot, EMPTY) {
                    return Err(Fault::Inconsistent);
                }
                start += count;
            }
            Ok(())
        })
    }

    fn read_slot(&self, net: &mut impl Transport, source: u8, slot: u64) -> Result<Record, Fault> {
        let (term, value) = self.query(net, source, READ, slot, &EMPTY)?;
        if term == 0 || term > self.ballot {
            return Err(Fault::Inconsistent);
        }
        Ok(value)
    }

    fn copy_one(
        &self,
        net: &mut impl Transport,
        id: u8,
        slot: u64,
        value: &Record,
    ) -> Result<(), Fault> {
        if self.query(net, id, ACCEPT, slot, value)? != (self.ballot, EMPTY) {
            return Err(Fault::Inconsistent);
        }
        Ok(())
    }

    fn repair<T: Transport>(
        &mut self,
        net: &mut T,
        id: u8,
        copy: impl FnOnce(&Self, &mut T, u8, u64) -> Result<(), Fault>,
    ) -> Result<u64, Fault> {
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
        copy(self, net, source, start)?;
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
        self.maintain(|leader| leader.catch_up(net, id))
    }

    /// As for catch_up, with bounded group writes to the returning voter.
    pub fn catch_up_batched(
        &mut self,
        net: &mut impl BatchTransport,
        id: u8,
    ) -> Result<u64, Fault> {
        self.maintain(|leader| leader.catch_up_batched(net, id))
    }

    fn maintain(
        &mut self,
        repair: impl FnOnce(&mut Coordinator) -> Result<u64, Fault>,
    ) -> Result<u64, Fault> {
        let result = repair(self.leader.as_mut().ok_or(Fault::NoQuorum)?);
        if matches!(result, Err(Fault::NoQuorum)) {
            self.leader = None;
        }
        result
    }
}
