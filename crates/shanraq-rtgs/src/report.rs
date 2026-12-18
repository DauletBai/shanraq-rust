use super::{Day, Error, Status};
use shanraq_core::Money;
use shanraq_ledger::JournalEntry;
use std::collections::BTreeMap;

/// Gross turnover may exceed the maximum individual balance. Both totals
/// are minor units in the currency of this account's opening balance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub opening: Money,
    pub debits: u128,
    pub credits: u128,
    pub closing: Money,
    pub reserved: Money,
    pub incoming: Money,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub closed: bool,
    pub settled: usize,
    pub queued: usize,
    pub held: usize,
    pub cancelled: usize,
    pub expired: usize,
    pub credit_overflow: usize,
    pub accounts: BTreeMap<String, Account>,
}

impl Day {
    /// Check a complete posting list against the accepted instructions and
    /// current balances, independently recomputing both legs in sequence.
    /// The caller must trust the opening state and the in-memory order book.
    pub fn reconcile(&self, entries: &[JournalEntry]) -> Result<Report, Error> {
        let mut report = Report {
            closed: self.closed,
            ..Report::default()
        };
        for (name, participant) in &self.participants {
            let opening = participant.opening;
            let zero = Money::from_minor(opening.currency(), 0);
            report.accounts.insert(
                name.clone(),
                Account {
                    opening,
                    debits: 0,
                    credits: 0,
                    closing: opening,
                    reserved: zero,
                    incoming: zero,
                },
            );
        }
        for (index, order) in self.orders.iter().enumerate() {
            let t = &order.transfer;
            match order.status {
                Status::Settled { sequence } => {
                    if sequence == 0 || entries.get(sequence - 1).is_none_or(|e| e.transfer != *t) {
                        return Err(Error::Reconciliation);
                    }
                    report.settled += 1;
                }
                Status::Queued => {
                    let p = order.priority.ok_or(Error::Reconciliation)?;
                    if !self.participants[&t.from].waiting.contains(&(p, index)) {
                        return Err(Error::Reconciliation);
                    }
                    report.queued += 1;
                }
                Status::Held => {
                    let a = report
                        .accounts
                        .get_mut(&t.from)
                        .ok_or(Error::Reconciliation)?;
                    a.reserved = a
                        .reserved
                        .checked_add(t.amount)
                        .map_err(|_| Error::Reconciliation)?;
                    let b = report
                        .accounts
                        .get_mut(&t.to)
                        .ok_or(Error::Reconciliation)?;
                    b.incoming = b
                        .incoming
                        .checked_add(t.amount)
                        .map_err(|_| Error::Reconciliation)?;
                    report.held += 1;
                }
                Status::Cancelled => report.cancelled += 1,
                Status::Expired => report.expired += 1,
                Status::CreditOverflow => report.credit_overflow += 1,
            }
        }
        if report.settled != entries.len()
            || report.settled != self.journal().len()
            || report.queued
                != self
                    .participants
                    .values()
                    .map(|p| p.waiting.len())
                    .sum::<usize>()
            || (self.closed && (report.queued != 0 || report.held != 0))
        {
            return Err(Error::Reconciliation);
        }
        for (index, entry) in entries.iter().enumerate() {
            let t = &entry.transfer;
            if entry.sequence != index + 1 {
                return Err(Error::Reconciliation);
            }
            let a = report
                .accounts
                .get_mut(&t.from)
                .ok_or(Error::Reconciliation)?;
            a.closing = a
                .closing
                .checked_sub(t.amount)
                .map_err(|_| Error::Reconciliation)?;
            a.debits += u128::from(t.amount.minor_units());
            if a.closing != entry.from_after {
                return Err(Error::Reconciliation);
            }
            let b = report
                .accounts
                .get_mut(&t.to)
                .ok_or(Error::Reconciliation)?;
            b.closing = b
                .closing
                .checked_add(t.amount)
                .map_err(|_| Error::Reconciliation)?;
            b.credits += u128::from(t.amount.minor_units());
            if b.closing != entry.to_after {
                return Err(Error::Reconciliation);
            }
        }
        for (id, account) in &report.accounts {
            let live = self.balance(id).ok_or(Error::Reconciliation)?;
            if live.booked != account.closing
                || live.reserved != account.reserved
                || live.incoming != account.incoming
                || live.available.checked_add(account.reserved) != Ok(account.closing)
            {
                return Err(Error::Reconciliation);
            }
        }
        Ok(report)
    }
}
