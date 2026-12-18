//! Bounded, single-writer execution over a fixed set of synthetic accounts.
//! The lock covers one state transition or snapshot and never crosses network I/O.
use shanraq_core::{Id, InvalidId, Money};
use shanraq_ledger::{Ledger, LedgerError, Outcome, Transfer};
use std::sync::{Arc, Mutex, MutexGuard};

pub use shanraq_core::MAX_ID_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidId,
    Unavailable,
    Ledger(LedgerError),
}

impl From<LedgerError> for Error {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId => InvalidId.fmt(f),
            Self::Unavailable => f.write_str("runtime unavailable"),
            Self::Ledger(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

/// A receipt always reports balances directly after the original posting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receipt {
    pub sequence: usize,
    pub replayed: bool,
    pub from_after: Money,
    pub to_after: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub first: Money,
    pub second: Money,
    pub postings: usize,
}

#[derive(Clone)]
pub struct Runtime(Arc<Mutex<Ledger>>);

impl From<InvalidId> for Error {
    fn from(_: InvalidId) -> Self {
        Self::InvalidId
    }
}

impl Runtime {
    /// Account set and journal capacity stay fixed for the lifetime of this instance.
    pub fn new(opening: &[(&str, Money)], max_postings: usize) -> Result<Self, Error> {
        let mut ledger = Ledger::with_entry_limit(max_postings);
        for &(id, amount) in opening {
            Id::new(id)?;
            ledger.open_account(id, amount)?;
        }
        Ok(Self(Arc::new(Mutex::new(ledger))))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Ledger>, Error> {
        self.0.lock().map_err(|_| Error::Unavailable)
    }

    pub fn transfer(
        &self,
        id: &str,
        from: &str,
        to: &str,
        amount: Money,
    ) -> Result<Receipt, Error> {
        for value in [id, from, to] {
            Id::new(value)?;
        }
        // Copy only bounded strings. The request buffer can be released independently.
        let instruction = Transfer {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            amount,
        };
        let mut ledger = self.lock()?;
        let (entry, replayed) = match ledger.settle(instruction)? {
            Outcome::Settled(e) => (e, false),
            Outcome::Replayed(e) => (e, true),
        };
        Ok(Receipt {
            sequence: entry.sequence,
            replayed,
            from_after: entry.from_after,
            to_after: entry.to_after,
        })
    }

    pub fn posting(&self, sequence: usize) -> Result<Option<shanraq_ledger::JournalEntry>, Error> {
        let ledger = self.lock()?;
        Ok(sequence
            .checked_sub(1)
            .and_then(|i| ledger.journal().get(i))
            .cloned())
    }

    /// The pair and the journal length come from the same point in time.
    pub fn snapshot(&self, first: &str, second: &str) -> Result<Snapshot, Error> {
        Id::new(first)?;
        Id::new(second)?;
        let ledger = self.lock()?;
        Ok(Snapshot {
            first: ledger.balance(first).ok_or(LedgerError::UnknownAccount)?,
            second: ledger.balance(second).ok_or(LedgerError::UnknownAccount)?,
            postings: ledger.journal().len(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shanraq_core::Currency;
    use std::sync::Barrier;
    use std::thread;

    fn kzt(n: u64) -> Money {
        Money::from_minor(Currency::Kzt, n)
    }

    fn runtime(limit: usize) -> Runtime {
        Runtime::new(&[("a", kzt(100)), ("b", kzt(0))], limit).unwrap()
    }

    #[test]
    fn full_journal_retains_replays_and_conflicts() {
        let rt = runtime(1);
        rt.transfer("first", "a", "b", kzt(10)).unwrap();
        let before = rt.snapshot("a", "b").unwrap();
        assert_eq!(
            rt.transfer("other", "a", "b", kzt(10)),
            Err(LedgerError::JournalFull.into())
        );
        assert_eq!(
            rt.transfer("first", "a", "b", kzt(11)),
            Err(LedgerError::IdConflict.into())
        );
        assert!(rt.transfer("first", "a", "b", kzt(10)).unwrap().replayed);
        assert_eq!(before, rt.snapshot("a", "b").unwrap());
    }

    #[test]
    fn identifiers_are_bounded_before_posting() {
        let rt = runtime(1);
        assert_eq!(
            rt.transfer(&"X".repeat(MAX_ID_BYTES + 1), "a", "b", kzt(50)),
            Err(Error::InvalidId)
        );
        assert_eq!(
            rt.transfer(&"X".repeat(MAX_ID_BYTES), "a", "b", kzt(50))
                .unwrap()
                .sequence,
            1
        );
    }

    #[test]
    fn racing_retries_post_once_and_competing_debits_never_overdraw() {
        for retry in [true, false] {
            let rt = runtime(8);
            let start = Barrier::new(8);
            let results = thread::scope(|scope| {
                let handles: Vec<_> = (0..8)
                    .map(|i| {
                        let (rt, start) = (&rt, &start);
                        scope.spawn(move || {
                            let id = if retry { "same".into() } else { i.to_string() };
                            start.wait();
                            rt.transfer(&id, "a", "b", kzt(60))
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().unwrap())
                    .collect::<Vec<_>>()
            });
            assert_eq!(
                results
                    .iter()
                    .filter(|r| matches!(r,Ok(v) if !v.replayed))
                    .count(),
                1
            );
            if retry {
                assert!(results.iter().all(|r| matches!(r,Ok(v) if v.sequence==1)));
            } else {
                assert_eq!(
                    results
                        .iter()
                        .filter(|r| matches!(r, Err(Error::Ledger(LedgerError::InsufficientFunds))))
                        .count(),
                    7
                );
            }
            assert_eq!(
                rt.snapshot("a", "b").unwrap(),
                Snapshot {
                    first: kzt(40),
                    second: kzt(60),
                    postings: 1
                }
            );
        }
    }
}
