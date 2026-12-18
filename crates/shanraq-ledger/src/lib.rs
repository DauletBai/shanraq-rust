//! Single-writer, in-memory gross settlement for synthetic accounts.

use shanraq_core::{Id, InvalidId, Money, MoneyError, Posting, PostingError};
use std::collections::HashMap;
use std::fmt;

/// Opaque business-message identity and canonical envelope digest. The
/// transfer itself still binds the transaction ID, accounts and amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reference {
    pub message: [u8; 32],
    pub envelope: [u8; 32],
}

/// Both directions are unique within a settlement book. Only record after
/// admission. A transfer originally submitted without metadata can bind once.
#[derive(Default)]
pub struct References {
    messages: HashMap<[u8; 32], String>,
    payments: HashMap<String, Reference>,
}
impl References {
    pub fn get(&self, id: &str) -> Option<Reference> {
        self.payments.get(id).copied()
    }

    pub fn check(&self, id: &str, reference: Reference) -> Result<(), LedgerError> {
        if self
            .messages
            .get(&reference.message)
            .is_some_and(|owner| owner != id)
            || self.get(id).is_some_and(|prior| prior != reference)
        {
            return Err(LedgerError::IdConflict);
        }
        Ok(())
    }

    pub fn bind(&mut self, id: &str, reference: Reference) -> Result<(), LedgerError> {
        self.check(id, reference)?;
        if !self.payments.contains_key(id) {
            self.messages.insert(reference.message, id.into());
            self.payments.insert(id.into(), reference);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub id: String,
    pub from: String,
    pub to: String,
    pub amount: Money,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub sequence: usize,
    pub transfer: Transfer,
    pub from_after: Money,
    pub to_after: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Debit,
    Credit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leg<'a> {
    pub account: &'a str,
    pub side: Side,
    pub amount: Money,
    pub balance_after: Money,
}

impl JournalEntry {
    /// Participant deposits are liabilities of the settlement operator.
    /// Both legs share a single immutable amount and currency by construction.
    pub fn legs(&self) -> [Leg<'_>; 2] {
        let amount = self.transfer.amount;
        [
            Leg {
                account: &self.transfer.from,
                side: Side::Debit,
                amount,
                balance_after: self.from_after,
            },
            Leg {
                account: &self.transfer.to,
                side: Side::Credit,
                amount,
                balance_after: self.to_after,
            },
        ]
    }
}

impl fmt::Display for JournalEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = &self.transfer;
        write!(
            f,
            "#{} {} | debit {} {} | credit {} {} | closing {} {}, {} {}",
            self.sequence,
            t.id,
            t.from,
            t.amount,
            t.to,
            t.amount,
            t.from,
            self.from_after,
            t.to,
            self.to_after
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome<'a> {
    Settled(&'a JournalEntry),
    Replayed(&'a JournalEntry),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerError {
    InvalidId,
    DuplicateAccount,
    UnknownAccount,
    IdConflict,
    SameAccount,
    ZeroAmount,
    CurrencyMismatch,
    InsufficientFunds,
    BalanceOverflow,
    InvalidJournal,
    JournalFull,
}

impl fmt::Display for LedgerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidId => return InvalidId.fmt(f),
            Self::DuplicateAccount => "account already exists",
            Self::UnknownAccount => "unknown account",
            Self::IdConflict => "payment ID already settled with different details",
            Self::SameAccount => "accounts must be distinct",
            Self::ZeroAmount => "amount must be positive",
            Self::CurrencyMismatch => "currency mismatch",
            Self::InsufficientFunds => "insufficient funds",
            Self::JournalFull => "settlement journal is full",
            Self::InvalidJournal => "journal sequence or recorded balances do not match",
            Self::BalanceOverflow => "credit would overflow the account balance",
        })
    }
}

impl std::error::Error for LedgerError {}

impl From<MoneyError> for LedgerError {
    fn from(error: MoneyError) -> Self {
        match error {
            MoneyError::Underflow => Self::InsufficientFunds,
            MoneyError::Overflow => Self::BalanceOverflow,
            MoneyError::CurrencyMismatch => Self::CurrencyMismatch,
        }
    }
}

impl From<InvalidId> for LedgerError {
    fn from(_: InvalidId) -> Self {
        Self::InvalidId
    }
}

impl From<PostingError> for LedgerError {
    fn from(error: PostingError) -> Self {
        match error {
            PostingError::ZeroAmount => Self::ZeroAmount,
            PostingError::Arithmetic(e) => e.into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Ledger {
    balances: HashMap<String, Money>,
    journal: Vec<JournalEntry>,
    by_id: HashMap<String, usize>,
    entry_limit: Option<usize>,
}

impl Ledger {
    /// Limit new postings without evicting the settled IDs needed by retries.
    pub fn with_entry_limit(limit: usize) -> Self {
        Self {
            entry_limit: Some(limit),
            ..Self::default()
        }
    }

    /// Set an opening balance outside the settlement journal.
    pub fn open_account(&mut self, id: &str, opening: Money) -> Result<(), LedgerError> {
        Id::new(id)?;
        if self.balances.contains_key(id) {
            return Err(LedgerError::DuplicateAccount);
        }
        self.balances.insert(id.to_owned(), opening);
        Ok(())
    }

    pub fn balance(&self, id: &str) -> Option<Money> {
        self.balances.get(id).copied()
    }

    pub fn journal(&self) -> &[JournalEntry] {
        &self.journal
    }

    /// Recompute a ledger from trusted opening balances and an ordered journal.
    /// Reject duplicate postings, gaps and inconsistent historical balances.
    /// Callers supply a complete snapshot. This cannot authenticate its origin
    /// or detect removal of a valid suffix without a separate checkpoint.
    pub fn rebuild(
        opening: &[(&str, Money)],
        entries: &[JournalEntry],
    ) -> Result<Self, LedgerError> {
        let mut ledger = Self::default();
        for &(id, amount) in opening {
            ledger.open_account(id, amount)?;
        }
        for expected in entries {
            match ledger.settle(expected.transfer.clone())? {
                Outcome::Settled(actual) if actual == expected => {}
                _ => return Err(LedgerError::InvalidJournal),
            }
        }
        Ok(ledger)
    }

    /// Errors leave balances, the journal and the payment ID index unchanged.
    /// A replay returns the original entry, including its historical balances.
    pub fn settle(&mut self, transfer: Transfer) -> Result<Outcome<'_>, LedgerError> {
        self.settle_with(transfer, |_| Ok(()))
    }

    /// Commit a validated entry before publishing either balance or the replay index.
    /// The callback runs once for a new posting and never on a replay or rejection.
    /// After an ambiguous storage error, recover the journal before accepting more work.
    pub fn settle_with<E: From<LedgerError>>(
        &mut self,
        transfer: Transfer,
        commit: impl FnOnce(&JournalEntry) -> Result<(), E>,
    ) -> Result<Outcome<'_>, E> {
        Id::new(&transfer.id).map_err(LedgerError::from)?;
        if let Some(&index) = self.by_id.get(&transfer.id) {
            let entry = &self.journal[index];
            if transfer != entry.transfer {
                return Err(LedgerError::IdConflict.into());
            }
            return Ok(Outcome::Replayed(entry));
        }

        Id::new(&transfer.from).map_err(LedgerError::from)?;
        Id::new(&transfer.to).map_err(LedgerError::from)?;
        if transfer.from == transfer.to {
            return Err(LedgerError::SameAccount.into());
        }
        if transfer.amount.minor_units() == 0 {
            return Err(LedgerError::ZeroAmount.into());
        }

        if self
            .entry_limit
            .is_some_and(|limit| self.journal.len() >= limit)
        {
            return Err(LedgerError::JournalFull.into());
        }

        let [Some(from), Some(to)] = self
            .balances
            .get_disjoint_mut([transfer.from.as_str(), transfer.to.as_str()])
        else {
            return Err(LedgerError::UnknownAccount.into());
        };
        // Validate both legs before applying either balance change.
        let (from_after, to_after) = Posting::check(*from, *to, transfer.amount)
            .map_err(LedgerError::from)?
            .balances();

        let index = self.journal.len();
        let entry = JournalEntry {
            sequence: index + 1,
            transfer,
            from_after,
            to_after,
        };
        commit(&entry)?;
        self.by_id.insert(entry.transfer.id.clone(), index);
        self.journal.push(entry);
        *from = from_after;
        *to = to_after;
        Ok(Outcome::Settled(&self.journal[index]))
    }
}

#[cfg(test)]
mod tests;
