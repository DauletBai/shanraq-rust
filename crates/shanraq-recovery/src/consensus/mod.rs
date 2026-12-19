//! Fixed-membership, crash-fault consensus for a synthetic settlement day.
//! A successful campaign fences older writers and re-proposes the highest
//! accepted value for each uncovered slot. See CONSENSUS.md for
//! the trusted transport, durable storage and single-book assumptions.
use super::command::canonical;
use super::*;
use std::io::{Read, Seek, Write};

mod batch;
use batch::BATCH;
#[cfg(feature = "latency-profile")]
pub use batch::journal_timings;
pub use batch::{BatchTransport, payload_len};
mod election;
mod pipeline;
mod replication;
mod snapshot;
pub use election::Election;
pub use pipeline::{PIPELINE_DEPTH, Pipeline, PipelineTransport};
pub use snapshot::Snapshot;
#[cfg(feature = "mtls")]
pub mod mtls;

const PREFIX: u8 = 6;
const PROBE: u8 = 4;
const HEARTBEAT: u8 = 5;
const PREPARE: u8 = 1;
const READ: u8 = 2;
const ACCEPT: u8 = 3;
const BODY: usize = 50;
const EMPTY: Record = [0; command::SIZE];
/// Fixed frames: operation, voter, book digest, ballot, slot and command.
pub type Request = [u8; BODY + command::SIZE];
/// Request fingerprint, numeric result and optional command.
pub type Reply = [u8; 40 + command::SIZE];
pub type Frames = [Option<Request>; 3];
pub type Replies = [Option<Reply>; 3];
type Vote = (u64, Record);
type Digest32 = [u8; 32];

/// Return None for timeout, refusal or disconnect. Implementations must
/// route to independently provisioned voters 0, 1 and 2 on a trusted link.
pub trait Transport {
    fn exchange(&mut self, voter: u8, request: &Request) -> Option<Reply>;

    /// A write still in the ordered transport queue. This never counts as
    /// a vote. Keep the same transport for the whole ballot when deferring.
    fn pending_write(&self) -> Option<usize> {
        None
    }

    /// Replies must stay indexed by voter, regardless of completion order.
    fn broadcast(&mut self, frames: Frames) -> Replies {
        std::array::from_fn(|id| self.exchange(id as u8, frames[id].as_ref()?))
    }
}

#[derive(Debug)]
pub enum Fault {
    Storage(Error),
    Unavailable,
    NoQuorum,
    UnknownOutcome,
    Inconsistent,
}
impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(e) => e.fmt(f),
            Self::Unavailable => f.write_str("replication peer unavailable"),
            Self::NoQuorum => f.write_str("no voting majority in this ballot"),
            Self::UnknownOutcome => f.write_str("outcome unknown, recover with a higher ballot"),
            Self::Inconsistent => f.write_str("inconsistent consensus history"),
        }
    }
}
impl std::error::Error for Fault {}
impl From<Error> for Fault {
    fn from(e: Error) -> Self {
        Self::Storage(e)
    }
}

fn number(bytes: &[u8]) -> u64 {
    u64::from_be_bytes(bytes.try_into().unwrap())
}
fn tag(seed: Digest32, id: u8) -> Digest32 {
    Sha256::new()
        .chain_update(b"shanraq-vote-v1")
        .chain_update(seed)
        .chain_update([id])
        .finalize()
        .into()
}
fn chain(prev: Digest32, request: &Request) -> Digest32 {
    Sha256::new()
        .chain_update(prev)
        .chain_update(request)
        .finalize()
        .into()
}

/// A voter has no authority to settle on its own. Never initialize a new
/// journal in place of a missing voter. Reopen only its original log.
pub struct Voter {
    file: storage::LockedFile,
    id: u8,
    seed: Digest32,
    ballot: u64,
    activity: u64,
    votes: Vec<Vote>,
    prefix_cache: Option<(usize, Sha256)>,
    batch_bytes: Vec<u8>,
    head: Digest32,
    disabled: bool,
}

impl Voter {
    /// Read under the journal lock for a local single-writer restart.
    pub fn promised_ballot(&self) -> u64 {
        self.ballot
    }

    pub fn create(book: Book<'_>, id: u8, path: &Path) -> Result<Self, Error> {
        Self::load(book, id, path, true)
    }
    pub fn open(book: Book<'_>, id: u8, path: &Path) -> Result<Self, Error> {
        Self::load(book, id, path, false)
    }
    fn load(book: Book<'_>, id: u8, path: &Path, create: bool) -> Result<Self, Error> {
        if id >= 3 {
            return Err(Error::InvalidId);
        }
        let seed = book.initial()?.1.digest;
        let mut file = storage::writer(path, create)?;
        let head = tag(seed, id);
        if create {
            file.write_all(&head)?;
            storage::sync(&file, path)?;
        }
        file.rewind()?;
        let mut header = [0; 32];
        file.read_exact(&mut header)?;
        if header != head {
            return Err(Error::InvalidData);
        }
        let mut node = Self {
            file,
            id,
            seed,
            ballot: 0,
            activity: 0,
            votes: Vec::new(),
            prefix_cache: None,
            batch_bytes: Vec::new(),
            head,
            disabled: false,
        };
        // Read ahead on a duplicate handle under the original exclusive lock.
        // Replay never appends. Still reject a torn frame or digest at EOF.
        let mut input = io::BufReader::with_capacity(64 * 1024, node.file.try_clone()?);
        let mut frame = [0; BODY + command::SIZE];
        while input.read(&mut frame[..1])? != 0 {
            input.read_exact(&mut frame[1..])?;
            input.read_exact(&mut header)?;
            if header != chain(node.head, &frame)
                || frame[0] == READ
                || node.step(&frame, true)?.is_none()
            {
                return Err(Error::InvalidData);
            }
            node.head = header;
        }
        Ok(node)
    }
    /// A refused request produces no vote. An I/O failure disables this instance.
    pub fn handle(&mut self, request: &Request) -> Result<Option<Reply>, Error> {
        self.step(request, false)
    }
    fn step(&mut self, r: &Request, replay: bool) -> Result<Option<Reply>, Error> {
        if self.disabled {
            return Err(Error::RecoveryRequired);
        }
        if r[1] != self.id || r[2..34] != self.seed {
            return Ok(None);
        }
        let ballot = number(&r[34..42]);
        let Ok(slot) = usize::try_from(number(&r[42..BODY])) else {
            return Ok(None);
        };
        let value: Record = r[BODY..].try_into().unwrap();
        if ballot == 0 && r[0] != PROBE {
            return Ok(None);
        }
        let (num, body) = match r[0] {
            PROBE if !replay && ballot == 0 && slot == 0 && value == EMPTY => {
                let mut observation = EMPTY;
                observation[..8].copy_from_slice(&self.activity.to_be_bytes());
                (self.ballot, observation)
            }
            PREFIX if !replay && self.ballot == ballot && value == EMPTY => self.prefix(slot),
            HEARTBEAT if !replay && self.ballot == ballot && value == EMPTY => (ballot, EMPTY),
            PREPARE if slot == 0 && value == EMPTY && ballot > self.ballot => {
                (self.votes.len() as u64, EMPTY)
            }
            READ if self.ballot == ballot && value == EMPTY => {
                self.votes.get(slot).copied().unwrap_or((0, EMPTY))
            }
            ACCEPT if self.ballot == ballot && slot <= self.votes.len() => {
                if self.votes.get(slot).is_some_and(|v| v.0 >= ballot) || !canonical(&value) {
                    return Ok(None);
                }
                (ballot, EMPTY)
            }
            _ => return Ok(None),
        };
        if matches!(r[0], PREPARE | ACCEPT) {
            self.disabled = true;
            if !replay {
                let digest = chain(self.head, r);
                self.file.write_all(r)?;
                self.file.write_all(&digest)?;
                self.file.sync_all()?;
                self.head = digest;
            }
            if r[0] == PREPARE {
                self.ballot = ballot
            } else if slot == self.votes.len() {
                self.votes.push((ballot, value))
            } else {
                if self
                    .prefix_cache
                    .as_ref()
                    .is_some_and(|(end, _)| slot < *end)
                {
                    self.prefix_cache = None;
                }
                self.votes[slot] = (ballot, value)
            }
            self.disabled = false;
        }
        if !replay && matches!(r[0], PREPARE | ACCEPT | HEARTBEAT) {
            self.activity = self.activity.wrapping_add(1);
        }
        Ok(Some(response(r, num, &body)))
    }
}
fn response(r: &Request, num: u64, body: &Record) -> Reply {
    let mut reply = [0; 40 + command::SIZE];
    reply[32..40].copy_from_slice(&num.to_be_bytes());
    reply[40..].copy_from_slice(body);
    let digest = Sha256::new()
        .chain_update(r)
        .chain_update(&reply[32..])
        .finalize();
    reply[..32].copy_from_slice(&digest);
    reply
}

/// One coordinator for a fixed ballot. Never clone or reuse its ballot.
/// Reads describe a local decided prefix, which can lag a newer coordinator.
pub struct Coordinator {
    seed: Digest32,
    ballot: u64,
    active: [bool; 3],
    next: u64,
    day: Day,
}

impl Coordinator {
    /// Supply a fresh, strictly increasing ballot. Promises cover all slots.
    /// Even a partially accepted tail may be chosen during recovery.
    pub fn campaign(book: Book<'_>, ballot: u64, net: &mut impl Transport) -> Result<Self, Fault> {
        let (day, checkpoint) = book.initial()?;
        let leader = Self {
            day,
            seed: checkpoint.digest,
            ballot,
            active: [true; 3],
            next: 0,
        };
        leader.recover(net, None)
    }

    fn recover(
        mut self,
        net: &mut impl Transport,
        snapshot: Option<(u64, Digest32)>,
    ) -> Result<Self, Fault> {
        let ballot = self.ballot;
        let promises = self.round(net, PREPARE, &EMPTY)?;
        let end = if let Some((slots, digest)) = snapshot {
            self.verify_snapshot(net, slots, digest)?
        } else {
            promises.iter().map(|v| v.0).max().unwrap()
        };
        while self.next < end {
            let votes = self.round(net, READ, &EMPTY)?;
            let &(term, value) = votes.iter().max_by_key(|v| v.0).unwrap();
            if term == 0 || term >= ballot || votes.iter().any(|&(t, v)| t == term && v != value) {
                return Err(Fault::Inconsistent);
            }
            let _decision = self.choose(net, &value)?;
        }
        Ok(self)
    }

    /// Outer errors are protocol failures. Inner errors are ordered business
    /// rejections. Replaying the same ID never creates a second posting.
    pub fn submit(
        &mut self,
        net: &mut impl Transport,
        command: Command<'_>,
    ) -> Result<Result<Outcome, Error>, Fault> {
        let value = match command.encode() {
            Ok(value) => value,
            Err(e) => return Ok(Err(e)),
        };
        self.choose(net, &value)
    }
    /// Check this ballot before serving local cached results. This is not a lease.
    pub fn check_quorum(&mut self, net: &mut impl Transport) -> Result<(), Fault> {
        self.round(net, HEARTBEAT, &EMPTY).map(|_| ())
    }
    pub fn day(&self) -> &Day {
        &self.day
    }
    pub fn decided(&self) -> u64 {
        self.next
    }

    fn choose(
        &mut self,
        net: &mut impl Transport,
        value: &Record,
    ) -> Result<Result<Outcome, Error>, Fault> {
        let cmd = Command::decode(value)?;
        self.round(net, ACCEPT, value)?;
        self.apply_decision(cmd)
    }

    fn apply_decision(&mut self, cmd: Command<'_>) -> Result<Result<Outcome, Error>, Fault> {
        self.next += 1;
        match cmd.apply(&mut self.day) {
            Ok((outcome, _)) => Ok(Ok(outcome)),
            Err(Error::Business(shanraq_rtgs::Error::Reconciliation)) => {
                self.active = [false; 3];
                Err(Fault::Inconsistent)
            }
            Err(e) => Ok(Err(e)),
        }
    }

    fn frame(&self, kind: u8, slot: u64, value: &Record) -> Request {
        let mut req = [0; BODY + command::SIZE];
        req[0] = kind;
        req[2..34].copy_from_slice(&self.seed);
        req[34..42].copy_from_slice(&self.ballot.to_be_bytes());
        req[42..BODY].copy_from_slice(&slot.to_be_bytes());
        req[BODY..].copy_from_slice(value);
        req
    }

    // Only campaign members and fully verified returning voters may vote.
    fn round(
        &mut self,
        net: &mut impl Transport,
        kind: u8,
        value: &Record,
    ) -> Result<Vec<Vote>, Fault> {
        let frames = self.frames(kind, value);
        let replies = net.broadcast(frames);
        self.collect_live(net, &frames, replies, kind)
    }

    fn collect_live(
        &mut self,
        net: &impl Transport,
        frames: &Frames,
        replies: Replies,
        kind: u8,
    ) -> Result<Vec<Vote>, Fault> {
        // Only a verified majority can leave another lane in flight. Keep
        // sending to it, without treating a missing reply as evidence.
        let votes = self.collect(frames, replies, kind)?;
        if matches!(kind, ACCEPT | BATCH)
            && let Some(id @ 0..3) = net.pending_write()
            && frames[id].is_some()
            && replies[id].is_none()
        {
            self.active[id] = true;
        }
        Ok(votes)
    }

    fn frames(&self, kind: u8, value: &Record) -> Frames {
        self.frames_at(kind, self.next, value)
    }

    fn frames_at(&self, kind: u8, slot: u64, value: &Record) -> Frames {
        let frame = self.frame(kind, slot, value);
        std::array::from_fn(|id| {
            self.active[id].then(|| {
                let mut req = frame;
                req[1] = id as u8;
                req
            })
        })
    }

    fn collect(&mut self, frames: &Frames, replies: Replies, kind: u8) -> Result<Vec<Vote>, Fault> {
        let mut votes = Vec::with_capacity(3);
        for (id, active) in self.active.iter_mut().enumerate() {
            // A pre-issued round cannot readmit a voter dropped by an older one.
            if !*active {
                continue;
            }
            *active = false;
            let (Some(req), Some(reply)) = (&frames[id], &replies[id]) else {
                continue;
            };
            let Some(vote) = verify(req, reply) else {
                continue;
            };
            if matches!(kind, ACCEPT | HEARTBEAT | BATCH) && vote != (self.ballot, EMPTY) {
                continue;
            }
            votes.push(vote);
            *active = true;
        }
        if votes.len() < 2 {
            self.active = [false; 3];
            return Err(if matches!(kind, ACCEPT | BATCH) {
                Fault::UnknownOutcome
            } else {
                Fault::NoQuorum
            });
        }
        Ok(votes)
    }
}

fn verify(req: &Request, reply: &Reply) -> Option<Vote> {
    let expected = Sha256::new()
        .chain_update(req)
        .chain_update(&reply[32..])
        .finalize();
    if reply[..32] != expected[..] {
        return None;
    }
    Some((number(&reply[32..40]), reply[40..].try_into().unwrap()))
}

#[cfg(test)]
mod tests;
