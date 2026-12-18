//! Immediate settlement over a dedicated RTGS book. The decided journal
//! is also the pull-based receipt feed. No second ledger or delivery write.
use shanraq_core::{Id, Posting};
use shanraq_ledger::{JournalEntry, LedgerError, Reference, Transfer};
use shanraq_recovery::{
    Command, Outcome,
    consensus::{Coordinator, Fault, Snapshot as Image, Transport},
};
use shanraq_rtgs::{Day, Priority, Status};
use shanraq_runtime::{Error, Receipt, Snapshot};
use shanraq_security::{Instruction, Settlement};
use std::path::Path;

pub struct Replicated<T> {
    leader: Coordinator,
    links: T,
    stopped: bool,
}

impl<T: Transport> Replicated<T> {
    /// Only immediate, normal-priority instructions may share this book.
    pub fn new(leader: Coordinator, links: T) -> Result<Self, Fault> {
        let day = leader.day();
        if day.is_closed()
            || day.instructions().any(|(_, p, s)| {
                p != Some(Priority::Normal) || !matches!(s, Status::Settled { .. })
            })
        {
            return Err(Fault::Inconsistent);
        }
        day.reconcile(day.journal())
            .map_err(|_| Fault::Inconsistent)?;
        Ok(Self {
            leader,
            links,
            stopped: false,
        })
    }

    pub fn save(&mut self, path: &Path) -> Result<Image, Fault> {
        if self.stopped {
            return Err(Fault::NoQuorum);
        }
        self.leader.snapshot(&mut self.links, path)
    }

    fn checked(&mut self) -> Result<&Day, Error> {
        if self.stopped || self.leader.check_quorum(&mut self.links).is_err() {
            self.stopped = true;
            return Err(Error::Unavailable);
        }
        Ok(self.leader.day())
    }
}

fn receipt(day: &Day, sequence: usize, replayed: bool) -> Result<Receipt, Error> {
    let entry = sequence
        .checked_sub(1)
        .and_then(|i| day.journal().get(i))
        .ok_or(Error::Unavailable)?;
    Ok(Receipt {
        sequence,
        replayed,
        from_after: entry.from_after,
        to_after: entry.to_after,
    })
}

impl<T: Transport + Send> Settlement for Replicated<T> {
    fn post(
        &mut self,
        t: &Instruction<'_>,
        reference: Option<Reference>,
    ) -> Result<Receipt, Error> {
        for id in [t.id, t.from, t.to] {
            Id::new(id)?;
        }
        let day = self.checked()?;
        if let Some(r) = reference {
            day.references().check(t.id, r)?;
        }
        let transfer = Transfer {
            id: t.id.into(),
            from: t.from.into(),
            to: t.to.into(),
            amount: t.amount,
        };
        let replayed = match day.status(t.id) {
            Some(Status::Settled { sequence }) => {
                if day.journal()[sequence - 1].transfer != transfer {
                    return Err(LedgerError::IdConflict.into());
                }
                // The first XML replay of a JSON posting still needs a durable
                // vote to bind the envelope. Later retries do not grow the log.
                if reference.is_none() || day.references().get(t.id).is_some() {
                    return receipt(day, sequence, true);
                }
                true
            }
            Some(_) => return Err(Error::Unavailable),
            None => {
                // The public submission contract rejects unfunded transfers.
                // Never queue a payment after returning a rejection.
                if t.from == t.to {
                    return Err(LedgerError::SameAccount.into());
                }
                let source = day.balance(t.from).ok_or(LedgerError::UnknownAccount)?;
                let destination = day.balance(t.to).ok_or(LedgerError::UnknownAccount)?;
                Posting::check(source.available, destination.booked, t.amount)
                    .map_err(LedgerError::from)?;
                if day.journal().len() >= day.limit() {
                    return Err(LedgerError::JournalFull.into());
                }
                false
            }
        };
        let command = match reference {
            Some(r) => Command::Referenced(transfer, r),
            None => Command::Submit(transfer, Priority::Normal),
        };
        match self.leader.submit(&mut self.links, command) {
            Ok(Ok(Outcome::Payment(Status::Settled { sequence }))) => {
                receipt(self.leader.day(), sequence, replayed)
            }
            Ok(Err(shanraq_recovery::Error::InvalidId)) => Err(Error::InvalidId),
            _ => {
                // An absent majority reply does not imply a failed payment.
                // Refuse local reads and writes until a new campaign.
                self.stopped = true;
                Err(Error::Unavailable)
            }
        }
    }

    fn snapshot(&mut self, a: &str, b: &str) -> Result<Snapshot, Error> {
        Id::new(a)?;
        Id::new(b)?;
        let day = self.checked()?;
        Ok(Snapshot {
            first: day.balance(a).ok_or(LedgerError::UnknownAccount)?.booked,
            second: day.balance(b).ok_or(LedgerError::UnknownAccount)?.booked,
            postings: day.journal().len(),
        })
    }

    fn posting(&mut self, sequence: usize) -> Result<Option<JournalEntry>, Error> {
        let day = self.checked()?;
        Ok(sequence
            .checked_sub(1)
            .and_then(|i| day.journal().get(i))
            .cloned())
    }
}

/// Opt in only for transports with ordered durable batch acknowledgements.
/// A group shares synchronization, never a transaction ID or a receipt.
pub struct Grouped<T>(pub Replicated<T>);

impl<T: shanraq_recovery::consensus::BatchTransport + Send> Settlement for Grouped<T> {
    fn post(&mut self, t: &Instruction<'_>, r: Option<Reference>) -> Result<Receipt, Error> {
        self.0.post(t, r)
    }
    fn snapshot(&mut self, a: &str, b: &str) -> Result<Snapshot, Error> {
        self.0.snapshot(a, b)
    }
    fn posting(&mut self, sequence: usize) -> Result<Option<JournalEntry>, Error> {
        self.0.posting(sequence)
    }

    fn post_group(
        &mut self,
        rows: &[shanraq_security::PostingRequest<'_>],
    ) -> Vec<Result<Receipt, Error>> {
        let engine = &mut self.0;
        let unavailable = || vec![Err(Error::Unavailable); rows.len()];
        if engine.stopped {
            return unavailable();
        }
        let day = engine.leader.day();
        let first = day.journal().len() + 1;
        let Some(commands) = plan(day, rows) else {
            // Replays, rejections and references bound after a JSON posting
            // use the individual path, including its quorum check.
            return engine.post_group(rows);
        };
        // The batch itself checks the current ballot. A positive response
        // covers every encoded command. Never resubmit after a lost vote.
        match engine.leader.submit_batch(&mut engine.links,&commands) {
            Ok(outcomes) if outcomes.len()==rows.len() && outcomes.iter().enumerate().all(|(i,r)|
                matches!(r,Ok(Outcome::Payment(Status::Settled{sequence})) if *sequence==first+i)) => {
                (first..first+rows.len()).map(|n|receipt(engine.leader.day(),n,false)).collect()
            }
            // submit_batch validates every encoding before contacting a voter.
            Err(Fault::Storage(shanraq_recovery::Error::InvalidId))=>engine.post_group(rows),
            _=>{engine.stopped=true;unavailable()}
        }
    }
}

/// Simulate only touched balances, in order. This book admits no holds or
/// queued transfers. A batch must never turn an unfunded request into a hold.
fn plan(day: &Day, rows: &[shanraq_security::PostingRequest<'_>]) -> Option<Vec<Command<'static>>> {
    use std::collections::{HashMap, HashSet};
    if !(2..=shanraq_recovery::MAX_GROUP).contains(&rows.len())
        || rows.len() > day.limit().saturating_sub(day.journal().len())
    {
        return None;
    }
    let mut balances = HashMap::new();
    let mut ids = HashSet::with_capacity(rows.len());
    let mut messages = HashSet::new();
    let mut commands = Vec::with_capacity(rows.len());
    for (t, reference) in rows {
        for id in [t.id, t.from, t.to] {
            Id::new(id).ok()?;
        }
        if t.from == t.to || !ids.insert(t.id) || day.status(t.id).is_some() {
            return None;
        }
        let balance = |id: &str| {
            balances
                .get(id)
                .copied()
                .or_else(|| day.balance(id).map(|b| b.booked))
        };
        let (after_from, after_to) = Posting::check(balance(t.from)?, balance(t.to)?, t.amount)
            .ok()?
            .balances();
        balances.insert(t.from, after_from);
        balances.insert(t.to, after_to);
        let transfer = Transfer {
            id: t.id.into(),
            from: t.from.into(),
            to: t.to.into(),
            amount: t.amount,
        };
        commands.push(match reference {
            Some(r) => {
                day.references().check(t.id, *r).ok()?;
                if !messages.insert(r.message) {
                    return None;
                }
                Command::Referenced(transfer, *r)
            }
            None => Command::Submit(transfer, Priority::Normal),
        });
    }
    Some(commands)
}
