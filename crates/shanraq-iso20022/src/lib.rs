//! Single-instruction ISO 20022 sandbox profile. Only synthetic local settlement.
mod parse;
mod status;
pub use parse::{Invalid, MAX_XML, Payment, parse};
use shanraq_core::Id;
use shanraq_ledger::LedgerError;
use shanraq_runtime::{Error as RuntimeError, Receipt, Snapshot};
use shanraq_security::{Error, Instruction, Service, audit};
pub use status::{Report, Status};
use std::collections::HashMap;

/// One private runtime for XML and JSON. Only accepted XML transfers reserve
/// message references. The number of reservations cannot exceed the posting limit.
pub struct Engine {
    service: Service,
    participants: HashMap<String, String>,
    messages: HashMap<String, String>,
    transactions: HashMap<String, Payment>,
    reports: u64,
}
impl Engine {
    pub fn new(service: Service, participants: &[(&str, &str)]) -> Result<Self, Error> {
        let mut banks = HashMap::new();
        for &(code, account) in participants {
            if !parse::bic(code)
                || Id::new(account).is_err()
                || banks.insert(code.to_owned(), account.to_owned()).is_some()
            {
                return Err(Error::Configuration);
            }
        }
        if banks.is_empty() {
            return Err(Error::Configuration);
        }
        Ok(Self {
            service,
            participants: banks,
            messages: HashMap::new(),
            transactions: HashMap::new(),
            reports: 0,
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.service.public_key()
    }
    pub fn balances(&mut self, token: Option<&str>, a: &str, b: &str) -> Result<Snapshot, Error> {
        self.service.balances(token, a, b)
    }
    pub fn export(&mut self, token: Option<&str>) -> Result<audit::Report, Error> {
        self.service.export(token)
    }
    pub fn transfer(
        &mut self,
        token: Option<&str>,
        instruction: Option<Instruction<'_>>,
    ) -> Result<Receipt, Error> {
        self.service.transfer(token, instruction)
    }

    /// Return an XML status only for an authorized, addressable instruction.
    /// Storage and capacity failures remain retryable service errors.
    pub fn submit(&mut self, token: Option<&str>, xml: &[u8]) -> Result<Report, Error> {
        let parsed = parse(xml).ok();
        let instruction = parsed.as_ref().and_then(|p| {
            Some(Instruction {
                id: &p.transaction,
                from: self.participants.get(&p.debtor)?,
                to: self.participants.get(&p.creditor)?,
                amount: p.amount,
            })
        });
        let serial = self.reports.checked_add(1).ok_or(Error::Unavailable)?;
        let result = self.service.transfer_checked(token, instruction, || {
            let Some(p) = &parsed else {
                return false;
            };
            self.messages
                .get(&p.message)
                .is_none_or(|id| id == &p.transaction)
                && self
                    .transactions
                    .get(&p.transaction)
                    .is_none_or(|prior| prior == p)
        });
        let status = match result {
            Ok(receipt) => Status::Settled(receipt),
            Err(Error::Operation(RuntimeError::Ledger(reason)))
                if reason != LedgerError::JournalFull =>
            {
                Status::Rejected(reason)
            }
            Err(error) => return Err(error),
        };
        let p = parsed.ok_or(Error::Invalid)?;
        self.reports = serial;
        let report = Report::new(&p, serial, status);
        if matches!(status, Status::Settled(_)) && !self.transactions.contains_key(&p.transaction) {
            self.messages
                .insert(p.message.clone(), p.transaction.clone());
            self.transactions.insert(p.transaction.clone(), p);
        }
        Ok(report)
    }
}
