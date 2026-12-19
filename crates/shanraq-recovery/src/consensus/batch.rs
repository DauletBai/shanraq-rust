//! One durability barrier per voter for consecutive new slots.
//! A group is a transport optimization, never an atomic business transaction.
use super::*;

// Separate per-voter buffers keep the diagnostic off the shared write path.
#[cfg(feature = "latency-profile")]
static TIMINGS: [std::sync::Mutex<Vec<[u64; 3]>>; 3] =
    [const { std::sync::Mutex::new(Vec::new()) }; 3];

/// Process-local samples by voter, collected after draining a diagnostic run.
/// First 1,024 successful batches per voter: preparation, write_all, sync_all (ns).
#[cfg(feature = "latency-profile")]
pub fn journal_timings() -> [Vec<[u64; 3]>; 3] {
    std::array::from_fn(|id| TIMINGS[id].lock().unwrap().clone())
}

pub(super) const BATCH: u8 = 7;

/// Deliver each header and the same ordered command bytes to the indicated
/// voter. One response covers the whole payload via the header digest.
pub trait BatchTransport: Transport {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies;
}

pub(super) fn descriptor(payload: &[u8]) -> Record {
    let mut body = EMPTY;
    body[..8].copy_from_slice(&((payload.len() / command::SIZE) as u64).to_be_bytes());
    body[8..40].copy_from_slice(&Sha256::digest(payload));
    body
}

/// Reject invalid counts before allocating or reading a variable-length body.
pub fn payload_len(header: &Request) -> Option<usize> {
    let count = usize::try_from(number(&header[BODY..BODY + 8])).ok()?;
    (header[0] == BATCH && (2..=MAX_GROUP).contains(&count)).then(|| count * command::SIZE)
}

impl Voter {
    /// Append only a complete, canonical group at the next empty slot.
    /// On disk every command remains an ordinary independently replayable vote.
    pub fn handle_batch(
        &mut self,
        header: &Request,
        payload: &[u8],
    ) -> Result<Option<Reply>, Error> {
        #[cfg(feature = "latency-profile")]
        let started = std::time::Instant::now();
        if self.disabled {
            return Err(Error::RecoveryRequired);
        }
        let start = self.votes.len();
        if payload_len(header) != Some(payload.len())
            || header[1] != self.id
            || header[2..34] != self.seed
            || self.ballot == 0
            || number(&header[34..42]) != self.ballot
            || number(&header[42..BODY]) != start as u64
            || header[BODY..] != descriptor(payload)
        {
            return Ok(None);
        }
        let mut frame = *header;
        frame[0] = ACCEPT;
        let mut head = self.head;
        let (records, _) = payload.as_chunks::<{ command::SIZE }>();
        // A rejected group may have left an encoded prefix in scratch space.
        let bytes = &mut self.batch_bytes;
        bytes.clear();
        bytes.reserve_exact(records.len() * (frame.len() + head.len()));
        for (offset, record) in records.iter().enumerate() {
            if !canonical(record) {
                return Ok(None);
            }
            frame[42..BODY].copy_from_slice(&((start + offset) as u64).to_be_bytes());
            frame[BODY..].copy_from_slice(record);
            head = chain(head, &frame);
            bytes.extend_from_slice(&frame);
            bytes.extend_from_slice(&head);
        }
        // Grow the vote index before the first durable side effect. No
        // allocation or incremental growth between sync and the local reply.
        self.votes.reserve(records.len());
        self.disabled = true;
        #[cfg(feature = "latency-profile")]
        let prepared = std::time::Instant::now();
        self.file.write_all(bytes)?;
        #[cfg(feature = "latency-profile")]
        let written = std::time::Instant::now();
        self.file.sync_all()?;
        #[cfg(feature = "latency-profile")]
        {
            let synced = std::time::Instant::now();
            let mut times = TIMINGS[usize::from(self.id)].lock().unwrap();
            if times.len() < 1024 {
                times.push([
                    (prepared - started).as_nanos() as u64,
                    (written - prepared).as_nanos() as u64,
                    (synced - written).as_nanos() as u64,
                ]);
            }
        }
        self.head = head;
        for &record in records {
            self.votes.push((self.ballot, record));
        }
        self.activity = self.activity.wrapping_add(1);
        self.disabled = false;
        Ok(Some(response(header, self.ballot, &EMPTY)))
    }
}

impl Coordinator {
    /// Submit 1..=MAX_GROUP ready commands in order. Invalid encodings fail
    /// before voting. Each ordered command gets its own business result.
    /// UnknownOutcome may leave a recoverable prefix. Recover before retrying.
    pub fn submit_batch(
        &mut self,
        net: &mut impl BatchTransport,
        commands: &[Command<'_>],
    ) -> Result<Vec<Result<Outcome, Error>>, Fault> {
        if !(1..=MAX_GROUP).contains(&commands.len()) {
            return Err(Error::InvalidGroupSize.into());
        }
        if commands.len() == 1 {
            let value = commands[0].encode()?;
            return Ok(vec![self.choose(net, &value)?]);
        }
        let mut payload = Vec::with_capacity(commands.len() * command::SIZE);
        for command in commands {
            payload.extend_from_slice(&command.encode()?);
        }
        let frames = self.frames(BATCH, &descriptor(&payload));
        let replies = net.broadcast_batch(frames, &payload);
        self.collect_live(net, &frames, replies, BATCH)?;
        payload
            .as_chunks::<{ command::SIZE }>()
            .0
            .iter()
            .map(|bytes| self.apply_decision(Command::decode(bytes)?))
            .collect()
    }
}

impl Election<'_> {
    /// Retain leadership on preflight errors. Quorum loss disables the writer.
    pub fn submit_batch(
        &mut self,
        net: &mut impl BatchTransport,
        commands: &[Command<'_>],
    ) -> Result<Vec<Result<Outcome, Error>>, Fault> {
        let leader = self.leader.as_mut().ok_or(Fault::NoQuorum)?;
        let result = leader.submit_batch(net, commands);
        if !leader.active.contains(&true) {
            self.leader = None;
        }
        result
    }
}
