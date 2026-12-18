//! One deterministic, single-writer business day for synthetic gross settlement.
//! Each posted transfer has its own debit and credit. There is no netting.
mod report;
mod snapshot;
pub use report::{Account, Report};
use shanraq_core::{Id, Money};
use shanraq_ledger::{JournalEntry, LedgerError, Reference, References, Transfer};
use shanraq_payments::{Balance, Engine, Error as PaymentError, Status as PaymentStatus};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fmt;

/// Declaration order is settlement order, then arrival within a sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Urgent,
    Normal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Queued,
    Held,
    Settled {
        sequence: usize,
    },
    Cancelled,
    Expired,
    /// The destination lost credit headroom while this instruction waited.
    CreditOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Payment(PaymentError),
    DayClosed,
    InvalidTransition,
    QueuePrecedence,
    Reconciliation,
}
impl From<PaymentError> for Error {
    fn from(e: PaymentError) -> Self {
        Self::Payment(e)
    }
}
impl From<LedgerError> for Error {
    fn from(e: LedgerError) -> Self {
        Self::Payment(e.into())
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Payment(e) => return e.fmt(f),
            Self::DayClosed => "settlement day closed",
            Self::InvalidTransition => "decision is not valid for this instruction",
            Self::QueuePrecedence => "a new hold cannot bypass queued instructions",
            Self::Reconciliation => "journal and business day do not reconcile",
        })
    }
}
impl std::error::Error for Error {}

struct Participant {
    opening: Money,
    waiting: BTreeSet<(Priority, usize)>,
}

struct Order {
    transfer: Transfer,
    // None means an explicit hold, requiring a subsequent decision.
    priority: Option<Priority>,
    status: Status,
}

pub struct Day {
    engine: Engine,
    references: References,
    participants: HashMap<String, Participant>,
    orders: Vec<Order>,
    by_id: HashMap<String, usize>,
    limit: usize,
    closed: bool,
}

impl Day {
    /// The limit covers all accepted IDs, including queued and terminal IDs.
    pub fn new(opening: &[(&str, Money)], limit: usize) -> Result<Self, Error> {
        let engine = Engine::new(opening, limit)?;
        let participants = opening
            .iter()
            .map(|&(id, opening)| {
                (
                    id.to_owned(),
                    Participant {
                        opening,
                        waiting: BTreeSet::new(),
                    },
                )
            })
            .collect();
        Ok(Self {
            engine,
            references: References::default(),
            participants,
            orders: Vec::new(),
            by_id: HashMap::new(),
            limit,
            closed: false,
        })
    }

    pub fn limit(&self) -> usize {
        self.limit
    }
    pub fn balance(&self, account: &str) -> Option<Balance> {
        self.engine.balance(account)
    }
    pub fn journal(&self) -> &[JournalEntry] {
        self.engine.journal()
    }
    pub fn status(&self, id: &str) -> Option<Status> {
        self.by_id.get(id).map(|&i| self.orders[i].status)
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Inspect one participant in actual dispatch order.
    pub fn queue(&self, sender: &str) -> Option<impl Iterator<Item = (Priority, &Transfer)>> {
        Some(
            self.participants
                .get(sender)?
                .waiting
                .iter()
                .map(|&(p, i)| (p, &self.orders[i].transfer)),
        )
    }

    /// Admit a new instruction and process all newly funded queue heads.
    /// Exact retries only read the current state, even after cutoff.
    pub fn submit(&mut self, transfer: Transfer, priority: Priority) -> Result<Status, Error> {
        self.admit(transfer, Some(priority))
    }

    pub fn references(&self) -> &References {
        &self.references
    }

    /// One state transition binds protocol metadata to a normal instruction.
    pub fn submit_referenced(
        &mut self,
        transfer: Transfer,
        reference: Reference,
    ) -> Result<Status, Error> {
        self.references.check(&transfer.id, reference)?;
        let id = transfer.id.clone();
        let status = self.submit(transfer, Priority::Normal)?;
        self.references.bind(&id, reference)?;
        Ok(status)
    }

    /// Set funds aside for a later explicit confirmation without queueing.
    pub fn reserve(&mut self, transfer: Transfer) -> Result<Status, Error> {
        self.admit(transfer, None)
    }

    fn admit(&mut self, t: Transfer, priority: Option<Priority>) -> Result<Status, Error> {
        Id::new(&t.id).map_err(LedgerError::from)?;
        if let Some(&i) = self.by_id.get(&t.id) {
            let original = &self.orders[i];
            return if original.transfer == t && original.priority == priority {
                Ok(original.status)
            } else {
                Err(PaymentError::Conflict.into())
            };
        }
        if self.closed {
            return Err(Error::DayClosed);
        }
        let i = self.orders.len();
        if i >= self.limit {
            return Err(PaymentError::PaymentLimit.into());
        }
        Id::new(&t.from).map_err(LedgerError::from)?;
        Id::new(&t.to).map_err(LedgerError::from)?;
        if t.from == t.to {
            return Err(LedgerError::SameAccount.into());
        }
        if t.amount.minor_units() == 0 {
            return Err(LedgerError::ZeroAmount.into());
        }
        let sender = self
            .participants
            .get_mut(&t.from)
            .ok_or(LedgerError::UnknownAccount)?;
        let receiver = self
            .engine
            .balance(&t.to)
            .ok_or(LedgerError::UnknownAccount)?;
        if sender.opening.currency() != t.amount.currency() {
            return Err(LedgerError::CurrencyMismatch.into());
        }
        // Validate the destination even if the sender cannot fund this yet.
        receiver
            .booked
            .checked_add(receiver.incoming)
            .and_then(|sum| sum.checked_add(t.amount))
            .map_err(LedgerError::from)?;
        let status = if let Some(p) = priority {
            sender.waiting.insert((p, i));
            Status::Queued
        } else {
            if !sender.waiting.is_empty() {
                return Err(Error::QueuePrecedence);
            }
            self.engine.reserve(t.clone())?;
            Status::Held
        };
        self.by_id.insert(t.id.clone(), i);
        self.orders.push(Order {
            transfer: t,
            priority,
            status,
        });
        if priority.is_some() {
            self.drain(self.orders[i].transfer.from.clone())?;
        }
        Ok(self.orders[i].status)
    }

    /// Confirm a hold. A settled receipt is stable on retry.
    pub fn confirm(&mut self, id: &str) -> Result<Status, Error> {
        let &i = self.by_id.get(id).ok_or(PaymentError::UnknownPayment)?;
        let order = &mut self.orders[i];
        if order.priority.is_some() {
            return Err(Error::InvalidTransition);
        }
        if matches!(order.status, Status::Settled { .. }) {
            return Ok(order.status);
        }
        if self.closed {
            return Err(Error::DayClosed);
        }
        if order.status != Status::Held {
            return Err(Error::InvalidTransition);
        }
        order.status = post(&mut self.engine, id)?;
        let target = order.transfer.to.clone();
        self.drain(target)?;
        Ok(self.orders[i].status)
    }

    /// Cancel a queued payment or release a hold. Re-evaluate the sender.
    pub fn cancel(&mut self, id: &str) -> Result<Status, Error> {
        let &i = self.by_id.get(id).ok_or(PaymentError::UnknownPayment)?;
        let order = &mut self.orders[i];
        if order.status == Status::Cancelled {
            return Ok(Status::Cancelled);
        }
        if self.closed {
            return Err(Error::DayClosed);
        }
        let sender = order.transfer.from.clone();
        match (order.status, order.priority) {
            (Status::Held, None) => {
                self.engine.cancel(id)?;
            }
            (Status::Queued, Some(p)) => {
                let account = self
                    .participants
                    .get_mut(&sender)
                    .ok_or(Error::Reconciliation)?;
                if !account.waiting.remove(&(p, i)) {
                    return Err(Error::Reconciliation);
                }
            }
            _ => return Err(Error::InvalidTransition),
        }
        order.status = Status::Cancelled;
        self.drain(sender)?;
        Ok(Status::Cancelled)
    }

    // Only the sender whose head changed or the recipient of a new credit
    // needs a wake-up. Iteration avoids recursion on long payment chains.
    fn drain(&mut self, sender: String) -> Result<(), Error> {
        let mut ready = VecDeque::from([sender]);
        while let Some(name) = ready.pop_front() {
            let queue = &mut self
                .participants
                .get_mut(&name)
                .ok_or(Error::Reconciliation)?
                .waiting;
            while let Some(&(_, i)) = queue.first() {
                let order = &mut self.orders[i];
                let t = &order.transfer;
                if self
                    .engine
                    .balance(&name)
                    .ok_or(Error::Reconciliation)?
                    .available
                    .minor_units()
                    < t.amount.minor_units()
                {
                    break;
                }
                order.status = match self.engine.reserve(t.clone()) {
                    Ok(PaymentStatus::Reserved) => {
                        let result = post(&mut self.engine, &t.id)?;
                        ready.push_back(t.to.clone());
                        result
                    }
                    Err(PaymentError::Ledger(LedgerError::BalanceOverflow)) => {
                        Status::CreditOverflow
                    }
                    _ => return Err(Error::Reconciliation),
                };
                queue.pop_first();
            }
        }
        Ok(())
    }

    /// Freeze the day. Expire the whole queue before releasing holds so
    /// no payment can slip through at cutoff. Repeated closes recheck the book.
    pub fn close(&mut self) -> Result<Report, Error> {
        if !self.closed {
            self.reconcile(self.journal())?;
            self.closed = true;
            for participant in self.participants.values_mut() {
                participant.waiting.clear();
            }
            for order in &mut self.orders {
                match order.status {
                    Status::Queued => order.status = Status::Expired,
                    Status::Held => {
                        self.engine.cancel(&order.transfer.id)?;
                        order.status = Status::Expired;
                    }
                    _ => {}
                }
            }
        }
        self.reconcile(self.journal())
    }
}

fn post(engine: &mut Engine, id: &str) -> Result<Status, Error> {
    match engine.settle(id)? {
        PaymentStatus::Settled { sequence } => Ok(Status::Settled { sequence }),
        _ => Err(Error::Reconciliation),
    }
}
