//! Rebuild derived indices from one trusted row per admitted ID.
use super::*;

impl Day {
    /// Admission order preserves FIFO ties. None denotes a reservation.
    pub fn instructions(
        &self,
    ) -> impl ExactSizeIterator<Item = (&Transfer, Option<Priority>, Status)> {
        self.orders
            .iter()
            .map(|o| (&o.transfer, o.priority, o.status))
    }

    /// Restore a trusted image of this book into an empty day. The storage
    /// adapter must authenticate the image and opening state independently.
    /// Rebuild the ledger in posting order, not admission order. No queue
    /// dispatch or business transitions run while rebuilding indices.
    pub fn restore(
        mut self,
        closed: bool,
        rows: impl IntoIterator<Item = (Transfer, Option<Priority>, Status)>,
    ) -> Result<Self, Error> {
        if self.closed || !self.orders.is_empty() {
            return Err(Error::Reconciliation);
        }
        let mut postings = Vec::new();
        for (t, priority, status) in rows {
            let i = self.orders.len();
            if i >= self.limit
                || self.by_id.insert(t.id.clone(), i).is_some()
                || Id::new(&t.id).is_err()
                || t.from == t.to
                || t.amount.minor_units() == 0
                || [&t.from, &t.to].iter().any(|id| {
                    self.participants
                        .get(*id)
                        .is_none_or(|p| p.opening.currency() != t.amount.currency())
                })
            {
                return Err(Error::Reconciliation);
            }
            match status {
                Status::Settled { sequence } => postings.push((sequence, i)),
                Status::Held if !closed && priority.is_none() => {}
                Status::Queued if !closed => {
                    let p = priority.ok_or(Error::Reconciliation)?;
                    self.participants
                        .get_mut(&t.from)
                        .ok_or(Error::Reconciliation)?
                        .waiting
                        .insert((p, i));
                }
                Status::Expired if closed => {}
                Status::Cancelled => {}
                Status::CreditOverflow if priority.is_some() => {}
                _ => return Err(Error::Reconciliation),
            }
            self.orders.push(Order {
                transfer: t,
                priority,
                status,
            });
        }
        postings.sort_unstable();
        for (j, (sequence, i)) in postings.into_iter().enumerate() {
            if sequence != j + 1 {
                return Err(Error::Reconciliation);
            }
            let t = &self.orders[i].transfer;
            self.engine.reserve(t.clone())?;
            post(&mut self.engine, &t.id)?;
        }
        for order in &self.orders {
            if order.status == Status::Held {
                self.engine.reserve(order.transfer.clone())?;
            }
        }
        self.closed = closed;
        self.reconcile(self.journal())?;
        Ok(self)
    }
}
