//! Two-phase settlement of synthetic transfers. One writer owns the accounts,
//! reservations, immutable payment identities and posting journal together.
use shanraq_core::{Id, Money, Posting};
use shanraq_ledger::{JournalEntry, Ledger, LedgerError, Outcome, Transfer};
use std::{collections::HashMap, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Reserved,
    Settled { sequence: usize },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Reserved(Transfer),
    Settled(JournalEntry),
    Cancelled(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Ledger(LedgerError),
    PaymentLimit,
    UnknownPayment,
    Conflict,
    AlreadySettled,
    AlreadyCancelled,
    InvalidHistory,
}

impl From<LedgerError> for Error {
    fn from(value: LedgerError) -> Self {
        Self::Ledger(value)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Ledger(e) => return e.fmt(f),
            Self::PaymentLimit => "payment limit reached",
            Self::UnknownPayment => "unknown payment ID",
            Self::Conflict => "payment ID has different details",
            Self::AlreadySettled => "a settled payment cannot be cancelled",
            Self::AlreadyCancelled => "a cancelled payment cannot settle",
            Self::InvalidHistory => "inconsistent payment history",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Balance {
    pub booked: Money,
    pub reserved: Money,
    pub available: Money,
    /// Space reserved for future credits. These funds cannot be spent yet.
    pub incoming: Money,
}

struct Holds {
    outgoing: Money,
    incoming: Money,
}

struct Payment {
    // Index into the append-only history, avoiding a second owned transfer.
    reservation: usize,
    status: Status,
}

pub struct Engine {
    ledger: Ledger,
    holds: HashMap<String, Holds>,
    payments: HashMap<String, Payment>,
    limit: usize,
    events: Vec<Event>,
}

impl Engine {
    /// Each accepted ID uses one slot for the lifetime of the engine.
    /// A slot guarantees room for its final decision, even at capacity.
    pub fn new(opening: &[(&str, Money)], limit: usize) -> Result<Self, Error> {
        let mut ledger = Ledger::with_entry_limit(limit);
        let mut holds = HashMap::new();
        for &(name, amount) in opening {
            ledger.open_account(name, amount)?;
            let zero = Money::from_minor(amount.currency(), 0);
            holds.insert(
                name.to_owned(),
                Holds {
                    outgoing: zero,
                    incoming: zero,
                },
            );
        }
        Ok(Self {
            ledger,
            holds,
            payments: HashMap::new(),
            limit,
            events: Vec::new(),
        })
    }

    pub fn balance(&self, account: &str) -> Option<Balance> {
        let booked = self.ledger.balance(account)?;
        let holds = self.holds.get(account)?;
        Some(Balance {
            booked,
            reserved: holds.outgoing,
            available: booked
                .checked_sub(holds.outgoing)
                .expect("holds covered by booked balance"),
            incoming: holds.incoming,
        })
    }

    pub fn status(&self, id: &str) -> Option<Status> {
        self.payments.get(id).map(|p| p.status)
    }

    pub fn journal(&self) -> &[JournalEntry] {
        self.ledger.journal()
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// An identical retry returns the current status. A failed first attempt
    /// consumes neither capacity nor an ID. No ledger posting is made here.
    pub fn reserve(&mut self, t: Transfer) -> Result<Status, Error> {
        Id::new(&t.id).map_err(LedgerError::from)?;
        if let Some(prior) = self.payments.get(&t.id) {
            return if matches!(&self.events[prior.reservation], Event::Reserved(original) if original == &t)
            {
                Ok(prior.status)
            } else {
                Err(Error::Conflict)
            };
        }
        if self.payments.len() >= self.limit {
            return Err(Error::PaymentLimit);
        }
        Id::new(&t.from).map_err(LedgerError::from)?;
        Id::new(&t.to).map_err(LedgerError::from)?;
        if t.from == t.to {
            return Err(LedgerError::SameAccount.into());
        }
        let from = self.balance(&t.from).ok_or(LedgerError::UnknownAccount)?;
        let to = self.balance(&t.to).ok_or(LedgerError::UnknownAccount)?;
        // Reserve credit headroom as well as liquidity, so confirmations
        // cannot overflow the destination when processed out of order.
        let projected = to
            .booked
            .checked_add(to.incoming)
            .map_err(LedgerError::from)?;
        Posting::check(from.available, projected, t.amount).map_err(LedgerError::from)?;
        let outgoing = from
            .reserved
            .checked_add(t.amount)
            .map_err(LedgerError::from)?;
        let incoming = to
            .incoming
            .checked_add(t.amount)
            .map_err(LedgerError::from)?;
        let [Some(sender), Some(receiver)] = self.holds.get_disjoint_mut([&t.from, &t.to]) else {
            return Err(LedgerError::UnknownAccount.into());
        };
        sender.outgoing = outgoing;
        receiver.incoming = incoming;
        let reservation = self.events.len();
        self.payments.insert(
            t.id.clone(),
            Payment {
                reservation,
                status: Status::Reserved,
            },
        );
        self.events.push(Event::Reserved(t));
        Ok(Status::Reserved)
    }

    /// Confirm exactly one posting or return its original sequence on retry.
    pub fn settle(&mut self, id: &str) -> Result<Status, Error> {
        self.finish(id, Decision::Settle)
    }

    /// Release both holds. Cancellation is final and never reverses a posting.
    pub fn cancel(&mut self, id: &str) -> Result<Status, Error> {
        self.finish(id, Decision::Cancel)
    }

    fn finish(&mut self, id: &str, decision: Decision) -> Result<Status, Error> {
        let payment = self.payments.get_mut(id).ok_or(Error::UnknownPayment)?;
        match (payment.status, &decision) {
            (Status::Reserved, _) => {}
            (Status::Settled { .. }, Decision::Cancel) => return Err(Error::AlreadySettled),
            (Status::Cancelled, Decision::Settle) => return Err(Error::AlreadyCancelled),
            (status, _) => return Ok(status),
        }
        let Event::Reserved(t) = &self.events[payment.reservation] else {
            return Err(Error::InvalidHistory);
        };
        let [Some(sender), Some(receiver)] = self.holds.get_disjoint_mut([&t.from, &t.to]) else {
            return Err(Error::InvalidHistory);
        };
        let outgoing = sender
            .outgoing
            .checked_sub(t.amount)
            .map_err(LedgerError::from)?;
        let incoming = receiver
            .incoming
            .checked_sub(t.amount)
            .map_err(LedgerError::from)?;
        let (status, event) = match decision {
            Decision::Cancel => (Status::Cancelled, Event::Cancelled(id.to_owned())),
            Decision::Settle => {
                let Outcome::Settled(entry) = self.ledger.settle(t.clone())? else {
                    return Err(Error::InvalidHistory);
                };
                (
                    Status::Settled {
                        sequence: entry.sequence,
                    },
                    Event::Settled(entry.clone()),
                )
            }
        };
        sender.outgoing = outgoing;
        receiver.incoming = incoming;
        payment.status = status;
        self.events.push(event);
        Ok(status)
    }

    /// Recompute all holds and postings from a complete, trusted ordered log.
    /// Replay must emit exactly one matching event per input, including balances.
    /// This cannot detect a missing suffix or authenticate the source.
    pub fn rebuild(
        opening: &[(&str, Money)],
        limit: usize,
        events: &[Event],
    ) -> Result<Self, Error> {
        let mut engine = Self::new(opening, limit)?;
        for (index, event) in events.iter().enumerate() {
            let result = match event {
                Event::Reserved(t) => engine.reserve(t.clone()),
                Event::Settled(entry) => engine.settle(&entry.transfer.id),
                Event::Cancelled(id) => engine.cancel(id),
            };
            if result.is_err() || engine.events.get(index) != Some(event) {
                return Err(Error::InvalidHistory);
            }
        }
        Ok(engine)
    }
}

enum Decision {
    Settle,
    Cancel,
}
