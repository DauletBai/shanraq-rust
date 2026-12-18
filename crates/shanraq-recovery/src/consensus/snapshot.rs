//! Immutable, externally anchored images of decided business-day state.
//! The voters keep every vote. Only a fresh promise majority with a matching
//! command prefix can authorize skipping that prefix in the new ballot.
use super::*;
use std::io::{BufReader, BufWriter};

const MAGIC: &[u8; 8] = b"SHRQIMG1";
const HEADER: usize = 8 + 32 + 8 + 32 + 1 + 8;
const ROW: usize = command::SIZE + 9;

/// Retain this value independently of the image in trusted storage.
/// Slots include duplicates and business rejections, unlike instruction rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub slots: u64,
    pub digest: [u8; 32],
}

impl Coordinator {
    /// Pause submissions, verify the decided boundary, write a fresh file and
    /// read it back. Never publish the path until the anchor has been returned.
    pub fn snapshot(&mut self, net: &mut impl Transport, path: &Path) -> Result<Snapshot, Fault> {
        let votes = self.round(net, PREFIX, &EMPTY)?;
        let (length, prefix) = votes[0];
        if length != self.next || votes.iter().any(|&v| v != votes[0]) {
            self.active = [false; 3];
            return Err(Fault::Inconsistent);
        }
        self.day
            .reconcile(self.day.journal())
            .map_err(Error::from)?;
        let mut file = storage::writer(path, true)?;
        let anchor = self.write_image(&file, &prefix[..32])?;
        storage::sync(&file, path).map_err(Error::from)?;
        verify_file(&mut file, anchor)?;
        Ok(anchor)
    }

    fn write_image(&self, file: &File, prefix: &[u8]) -> Result<Snapshot, Error> {
        let mut hash = Sha256::new();
        let mut out = BufWriter::new(file);
        let mut put = |bytes: &[u8]| -> io::Result<()> {
            hash.update(bytes);
            out.write_all(bytes)
        };
        put(MAGIC)?;
        put(&self.seed)?;
        put(&self.next.to_be_bytes())?;
        put(prefix)?;
        put(&[self.day.is_closed() as u8])?;
        let rows = self.day.instructions();
        put(&(rows.len() as u64).to_be_bytes())?;
        for (transfer, priority, status) in rows {
            let admission = match self.day.references().get(&transfer.id) {
                Some(r) => Command::Referenced(transfer.clone(), r),
                None => match priority {
                    Some(p) => Command::Submit(transfer.clone(), p),
                    None => Command::Reserve(transfer.clone()),
                },
            };
            put(&admission.encode()?)?;
            let (code, sequence) = match status {
                Status::Queued => (1, 0),
                Status::Held => (2, 0),
                Status::Settled { sequence } => (3, sequence as u64),
                Status::Cancelled => (4, 0),
                Status::Expired => (5, 0),
                Status::CreditOverflow => (6, 0),
            };
            put(&[code])?;
            put(&sequence.to_be_bytes())?;
        }
        out.flush()?;
        Ok(Snapshot {
            slots: self.next,
            digest: hash.finalize().into(),
        })
    }

    /// Validate local state before fencing any writer. After prepare, check
    /// every participating voter's prefix before recovering the uncertain tail.
    pub fn campaign_from_snapshot(
        book: Book<'_>,
        ballot: u64,
        net: &mut impl Transport,
        path: &Path,
        anchor: Snapshot,
    ) -> Result<Self, Fault> {
        let (day, checkpoint) = book.initial()?;
        let (day, digest) = load_image(path, anchor, day, checkpoint.digest, book.limit)?;
        Self {
            day,
            seed: checkpoint.digest,
            ballot,
            active: [true; 3],
            next: 0,
        }
        .recover(net, Some((anchor.slots, digest)))
    }

    pub(super) fn verify_snapshot(
        &mut self,
        net: &mut impl Transport,
        slots: u64,
        digest: Digest32,
    ) -> Result<u64, Fault> {
        let frames = self.frames_at(PREFIX, slots, &EMPTY);
        let replies = net.broadcast(frames);
        let mut end = slots;
        let mut expected = EMPTY;
        expected[..32].copy_from_slice(&digest);
        for (id, active) in self.active.iter_mut().enumerate() {
            let reply = frames[id]
                .as_ref()
                .zip(replies[id].as_ref())
                .and_then(|(req, reply)| verify(req, reply));
            *active = match reply {
                Some((count, prefix)) if count >= slots && prefix == expected => {
                    end = end.max(count);
                    true
                }
                _ => false,
            };
        }
        if self.active.iter().filter(|&&a| a).count() < 2 {
            return Err(Fault::NoQuorum);
        }
        self.next = slots;
        Ok(end)
    }
}

fn verify_file(file: &mut File, anchor: Snapshot) -> Result<(), Error> {
    file.rewind()?;
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    if hash.finalize()[..] != anchor.digest {
        return Err(Error::CheckpointMismatch);
    }
    Ok(())
}

fn load_image(
    path: &Path,
    anchor: Snapshot,
    day: Day,
    seed: Digest32,
    limit: usize,
) -> Result<(Day, Digest32), Error> {
    let file = storage::reader(path)?;
    let size = file.metadata()?.len();
    let mut input = BufReader::new(&*file);
    let mut header = [0; HEADER];
    input.read_exact(&mut header)?;
    let count = number(&header[81..]);
    if &header[..8] != MAGIC
        || header[8..40] != seed
        || number(&header[40..48]) != anchor.slots
        || header[80] > 1
        || count > anchor.slots
        || count > limit as u64
        || count
            .checked_mul(ROW as u64)
            .and_then(|n| n.checked_add(HEADER as u64))
            != Some(size)
    {
        return Err(Error::InvalidData);
    }
    let mut hash = Sha256::new().chain_update(header);
    let mut rows = Vec::new();
    let mut references = Vec::new();
    for _ in 0..count {
        let mut row = [0; ROW];
        input.read_exact(&mut row)?;
        hash.update(row);
        let record: &Record = row[..command::SIZE].try_into().unwrap();
        let cmd = Command::decode(record)?;
        if cmd.encode()? != *record {
            return Err(Error::InvalidData);
        }
        let (transfer, priority) = match cmd {
            Command::Submit(t, p) => (t, Some(p)),
            Command::Reserve(t) => (t, None),
            Command::Referenced(t, r) => {
                references.push((t.clone(), r));
                (t, Some(Priority::Normal))
            }
            _ => return Err(Error::InvalidData),
        };
        let sequence =
            usize::try_from(number(&row[command::SIZE + 1..])).map_err(|_| Error::InvalidData)?;
        let status = match (row[command::SIZE], sequence) {
            (1, 0) => Status::Queued,
            (2, 0) => Status::Held,
            (3, 1..) => Status::Settled { sequence },
            (4, 0) => Status::Cancelled,
            (5, 0) => Status::Expired,
            (6, 0) => Status::CreditOverflow,
            _ => return Err(Error::InvalidData),
        };
        rows.push((transfer, priority, status));
    }
    if hash.finalize()[..] != anchor.digest || input.read(&mut [0; 1])? != 0 {
        return Err(Error::CheckpointMismatch);
    }
    let mut day = day.restore(header[80] == 1, rows)?;
    for (t, r) in references {
        // The instruction already exists, so this only restores the binding.
        day.submit_referenced(t, r)?;
    }
    Ok((day, header[48..80].try_into().unwrap()))
}

impl Transport for [Voter; 3] {
    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        self.get_mut(id as usize)?.handle(request).ok().flatten()
    }
}

impl Coordinator {
    /// Rebuild a transient snapshot from three exclusively locked local logs.
    /// Only identical (ballot, command) triples prove a common decided prefix.
    /// A new durable prepare and prefix check still precede serving any state.
    /// The first disagreement or missing vote starts ordinary slot recovery.
    pub fn campaign_local(
        book: Book<'_>,
        ballot: u64,
        nodes: &mut [Voter; 3],
    ) -> Result<Self, Fault> {
        let (day, checkpoint) = book.initial()?;
        if nodes.iter().enumerate().any(|(id, v)| {
            v.disabled || v.id as usize != id || v.seed != checkpoint.digest || v.ballot >= ballot
        }) {
            return Err(Fault::Inconsistent);
        }
        let mut leader = Self {
            seed: checkpoint.digest,
            day,
            ballot,
            active: [true; 3],
            next: 0,
        };
        let [a, b, c] = nodes;
        for ((x, y), z) in a.votes.iter().zip(&b.votes).zip(&c.votes) {
            if x != y || x != z {
                break;
            }
            let _decision = leader.apply_decision(Command::decode(&x.1)?)?;
        }
        let slots = leader.next;
        let (_, prefix) = a.prefix(slots as usize);
        // recover() sends PREPARE at slot zero, including on a full match.
        leader.next = 0;
        leader.recover(nodes, Some((slots, prefix[..32].try_into().unwrap())))
    }
}
