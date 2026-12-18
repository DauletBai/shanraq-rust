//! Synchronously mirrored local RTGS commands for synthetic business days.
//! The optional consensus module uses three voters instead of a shared witness.
mod command;
pub mod consensus;
mod group;
mod storage;
pub use group::{MAX_GROUP, Submission};
pub use storage::Files;

use command::Record;
pub use command::{Command, Outcome};
use sha2::{Digest, Sha256};
use shanraq_core::{Id, Money};
use shanraq_ledger::Transfer;
use shanraq_rtgs::{Day, Priority, Report, Status};
use std::{fmt, fs::File, io, path::Path};

#[derive(Debug)]
pub enum Error {
    Business(shanraq_rtgs::Error),
    Io(io::Error),
    InvalidId,
    InvalidData,
    InvalidGroupSize,
    CheckpointMismatch,
    Uncertain(io::Error),
    RecoveryRequired,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Business(e) => e.fmt(f),
            Self::Io(e) => e.fmt(f),
            Self::InvalidId => f.write_str("invalid book, payment or account ID"),
            Self::InvalidGroupSize => write!(f, "expected 1 to {MAX_GROUP} commands"),
            Self::InvalidData => f.write_str("damaged, mismatched or incomplete RTGS history"),
            Self::CheckpointMismatch => f.write_str("history does not match trusted checkpoint"),
            Self::Uncertain(e) => write!(f, "unknown commit outcome, reopen before retry: {e}"),
            Self::RecoveryRequired => f.write_str("writer disabled, recovery required"),
        }
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<shanraq_rtgs::Error> for Error {
    fn from(e: shanraq_rtgs::Error) -> Self {
        Self::Business(e)
    }
}

/// Retain independently. Counts state changes, including non-posting commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    pub commands: u64,
    pub digest: [u8; 32],
}

impl Checkpoint {
    fn next(self, record: &Record) -> Self {
        let commands = self.commands + 1;
        let digest = Sha256::new()
            .chain_update(self.digest)
            .chain_update(commands.to_be_bytes())
            .chain_update(record)
            .finalize()
            .into();
        Self { commands, digest }
    }
}

/// Immutable trusted inputs. Use a unique book ID for each business day.
#[derive(Clone, Copy)]
pub struct Book<'a> {
    pub id: &'a str,
    pub opening: &'a [(&'a str, Money)],
    pub limit: usize,
}

impl Book<'_> {
    fn initial(self) -> Result<(Day, Checkpoint), Error> {
        Id::new(self.id).map_err(|_| Error::InvalidId)?;
        let day = Day::new(self.opening, self.limit)?;
        let mut h = Sha256::new()
            .chain_update(b"shanraq-rtgs-v1\0")
            .chain_update(self.id)
            .chain_update([0])
            .chain_update((self.limit as u64).to_be_bytes());
        let mut accounts = self.opening.to_vec();
        accounts.sort_unstable_by_key(|a| a.0);
        for (id, amount) in accounts {
            h.update(id);
            h.update([0]);
            h.update(amount.currency().code());
            h.update(amount.minor_units().to_be_bytes());
        }
        Ok((
            day,
            Checkpoint {
                commands: 0,
                digest: h.finalize().into(),
            },
        ))
    }
}

/// The witness is the exclusive lock and append-only commit log for both copies.
pub struct MirroredDay {
    day: Day,
    head: Checkpoint,
    primary: storage::LockedFile,
    standby: storage::LockedFile,
    witness: storage::LockedFile,
    disabled: bool,
}

impl MirroredDay {
    pub fn day(&self) -> Result<&Day, Error> {
        if self.disabled {
            return Err(Error::RecoveryRequired);
        }
        Ok(&self.day)
    }

    pub fn checkpoint(&self) -> Result<Checkpoint, Error> {
        self.day()?;
        Ok(self.head)
    }

    // Keep the direct path allocation-free for the commit buffers.
    fn execute(&mut self, command: Command<'_>) -> Result<Outcome, Error> {
        self.day()?;
        self.disabled = true;
        let mut next = self.head;
        let mut record = None;
        let result = self.stage(command, &mut next, |bytes, _| record = Some(bytes))?;
        if let Some(bytes) = record {
            self.publish(&bytes, &next.digest, next)?;
        }
        self.disabled = false;
        result
    }

    fn payment(&mut self, command: Command<'_>) -> Result<Status, Error> {
        match self.execute(command)? {
            Outcome::Payment(status) => Ok(status),
            Outcome::Closed(_) => unreachable!(),
        }
    }

    pub fn submit(&mut self, transfer: Transfer, priority: Priority) -> Result<Status, Error> {
        self.payment(Command::Submit(transfer, priority))
    }

    pub fn reserve(&mut self, transfer: Transfer) -> Result<Status, Error> {
        self.payment(Command::Reserve(transfer))
    }

    pub fn confirm(&mut self, id: &str) -> Result<Status, Error> {
        self.payment(Command::Confirm(id))
    }

    pub fn cancel(&mut self, id: &str) -> Result<Status, Error> {
        self.payment(Command::Cancel(id))
    }

    pub fn close(&mut self) -> Result<Report, Error> {
        match self.execute(Command::Close)? {
            Outcome::Closed(report) => Ok(report),
            Outcome::Payment(_) => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests;
