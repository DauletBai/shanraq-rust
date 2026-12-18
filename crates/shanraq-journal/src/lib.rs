//! Single-process file journal for synthetic accounts on a local filesystem.
//! A hash chain detects accidental corruption, not malicious edits or rollback.
use sha2::{Digest, Sha256};
use shanraq_core::{Currency, Id, MAX_ID_BYTES, Money};
use shanraq_ledger::{JournalEntry, Ledger, LedgerError, Outcome, Transfer};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

type Hash = [u8; 32];
const FORMAT: &[u8] = b"shanraq-journal-v1";
const ID: usize = 64;
const PAYLOAD: usize = 3 * ID + 3 + 8;
const RECORD: usize = PAYLOAD + 32;
const _: () = assert!(ID == MAX_ID_BYTES);

#[derive(Debug)]
pub enum Error {
    Ledger(LedgerError),
    Io(io::Error),
    InvalidData,
    RecoveryRequired,
}
impl From<LedgerError> for Error {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}
impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ledger(e) => e.fmt(f),
            Self::Io(e) => e.fmt(f),
            Self::InvalidData => f.write_str("invalid journal or mismatched opening balances"),
            Self::RecoveryRequired => f.write_str("unknown commit outcome, reopen the journal"),
        }
    }
}
impl std::error::Error for Error {}

/// Keep outside the journal in trusted storage to verify a known prefix.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub entries: u64,
    pub digest: [u8; 32],
}

pub struct FileLedger {
    file: File,
    ledger: Ledger,
    head: Hash,
    uncertain: bool,
}

fn initial(opening: &[(&str, Money)], limit: usize) -> Result<(Ledger, Hash), Error> {
    let mut ledger = Ledger::with_entry_limit(limit);
    let mut accounts = opening.to_vec();
    accounts.sort_unstable_by_key(|p| p.0);
    let mut h = Sha256::new();
    h.update(FORMAT);
    for (name, balance) in accounts {
        ledger.open_account(name, balance)?;
        h.update(name.as_bytes());
        h.update([0]);
        h.update(balance.currency().code());
        h.update(balance.minor_units().to_be_bytes());
    }
    Ok((ledger, h.finalize().into()))
}

// Fixed-width, zero-padded ASCII fields keep the replay buffer bounded.
fn encode(t: &Transfer) -> [u8; PAYLOAD] {
    let mut bytes = [0; PAYLOAD];
    for (chunk, id) in bytes.chunks_mut(ID).zip([&t.id, &t.from, &t.to]) {
        chunk[..id.len()].copy_from_slice(id.as_bytes());
    }
    bytes[3 * ID..3 * ID + 3].copy_from_slice(t.amount.currency().code().as_bytes());
    bytes[3 * ID + 3..].copy_from_slice(&t.amount.minor_units().to_be_bytes());
    bytes
}

fn decode(record: &[u8; RECORD]) -> Result<Transfer, Error> {
    fn name(bytes: &[u8]) -> Result<String, Error> {
        let s = std::str::from_utf8(bytes)
            .map_err(|_| Error::InvalidData)?
            .trim_end_matches('\0');
        Id::new(s).map_err(|_| Error::InvalidData)?;
        Ok(s.to_owned())
    }
    let currency = match &record[3 * ID..3 * ID + 3] {
        b"USD" => Currency::Usd,
        b"KZT" => Currency::Kzt,
        _ => return Err(Error::InvalidData),
    };
    let minor = u64::from_be_bytes(record[3 * ID + 3..PAYLOAD].try_into().unwrap());
    Ok(Transfer {
        id: name(&record[..ID])?,
        from: name(&record[ID..2 * ID])?,
        to: name(&record[2 * ID..3 * ID])?,
        amount: Money::from_minor(currency, minor),
    })
}

// Bind the record to its position and to both recomputed closing balances.
fn checksum(head: Hash, payload: &[u8], e: &JournalEntry) -> Hash {
    Sha256::new()
        .chain_update(head)
        .chain_update(payload)
        .chain_update((e.sequence as u64).to_be_bytes())
        .chain_update(e.from_after.minor_units().to_be_bytes())
        .chain_update(e.to_after.minor_units().to_be_bytes())
        .finalize()
        .into()
}

impl FileLedger {
    /// Create a new journal without overwriting any existing file.
    pub fn create(path: &Path, opening: &[(&str, Money)], limit: usize) -> Result<Self, Error> {
        let (ledger, head) = initial(opening, limit)?;
        let mut options = OpenOptions::new();
        options.create_new(true).read(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(path)?;
        file.try_lock().map_err(io::Error::from)?;
        file.write_all(&head)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            File::open(parent)?.sync_all()?;
        }
        Ok(Self {
            file,
            ledger,
            head,
            uncertain: false,
        })
    }

    /// Rebuild the replay index and balances. Never skip or truncate bad data.
    pub fn open(path: &Path, opening: &[(&str, Money)], limit: usize) -> Result<Self, Error> {
        Self::recover(path, opening, limit, None)
    }

    /// Require a trusted prefix when one is available. Later valid entries are allowed.
    pub fn recover(
        path: &Path,
        opening: &[(&str, Money)],
        limit: usize,
        anchor: Option<Checkpoint>,
    ) -> Result<Self, Error> {
        let mut file = OpenOptions::new().read(true).append(true).open(path)?;
        file.try_lock().map_err(io::Error::from)?;
        let (ledger, head) = Self::replay(&mut file, opening, limit, anchor)?;
        // A previous process may have exited after write_all but before sync_all.
        file.sync_all()?;
        Ok(Self {
            file,
            ledger,
            head,
            uncertain: false,
        })
    }

    /// Recompute a checkpoint under a shared lock, without opening for writing.
    /// Compare it with a separately trusted value before accepting the journal.
    pub fn inspect(
        path: &Path,
        opening: &[(&str, Money)],
        limit: usize,
    ) -> Result<Checkpoint, Error> {
        let mut file = File::open(path)?;
        file.try_lock_shared().map_err(io::Error::from)?;
        let (ledger, digest) = Self::replay(&mut file, opening, limit, None)?;
        Ok(Checkpoint {
            entries: ledger.journal().len() as u64,
            digest,
        })
    }

    fn replay(
        file: &mut File,
        opening: &[(&str, Money)],
        limit: usize,
        anchor: Option<Checkpoint>,
    ) -> Result<(Ledger, Hash), Error> {
        let (mut ledger, mut head) = initial(opening, limit)?;
        let size = file
            .metadata()?
            .len()
            .checked_sub(32)
            .ok_or(Error::InvalidData)?;
        if size % RECORD as u64 != 0 {
            return Err(Error::InvalidData);
        }
        let count = size / RECORD as u64;
        if count > limit as u64 {
            return Err(LedgerError::JournalFull.into());
        }
        let mut header = [0; 32];
        file.read_exact(&mut header)?;
        if header != head
            || anchor.is_some_and(|c| c.entries > count || (c.entries == 0 && c.digest != head))
        {
            return Err(Error::InvalidData);
        }
        let mut record = [0; RECORD];
        for _ in 0..count {
            file.read_exact(&mut record)?;
            let instruction = decode(&record)?;
            let Ok(Outcome::Settled(entry)) = ledger.settle(instruction) else {
                return Err(Error::InvalidData);
            };
            head = checksum(head, &record[..PAYLOAD], entry);
            if head != record[PAYLOAD..]
                || anchor.is_some_and(|c| c.entries == entry.sequence as u64 && c.digest != head)
            {
                return Err(Error::InvalidData);
            }
        }
        Ok((ledger, head))
    }

    /// Expose read-only state only while the last commit outcome is known.
    pub fn ledger(&self) -> Result<&Ledger, Error> {
        if self.uncertain {
            return Err(Error::RecoveryRequired);
        }
        Ok(&self.ledger)
    }

    pub fn checkpoint(&self) -> Result<Checkpoint, Error> {
        Ok(Checkpoint {
            entries: self.ledger()?.journal().len() as u64,
            digest: self.head,
        })
    }

    pub fn settle(&mut self, transfer: Transfer) -> Result<Outcome<'_>, Error> {
        if self.uncertain {
            return Err(Error::RecoveryRequired);
        }
        self.ledger.settle_with(transfer, |entry| {
            let payload = encode(&entry.transfer);
            let next = checksum(self.head, &payload, entry);
            let mut record = [0; RECORD];
            record[..PAYLOAD].copy_from_slice(&payload);
            record[PAYLOAD..].copy_from_slice(&next);
            self.uncertain = true;
            self.file.write_all(&record)?;
            self.file.sync_all()?;
            self.head = next;
            self.uncertain = false;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
