//! Single-instruction ISO 20022 sandbox profile. Only synthetic local settlement.
mod parse;
mod status;
pub use parse::{Invalid, MAX_XML, Payment, parse};
use sha2::{Digest, Sha256};
use shanraq_core::Id;
use shanraq_ledger::{JournalEntry, LedgerError, Reference};
use shanraq_runtime::{Error as RuntimeError, Receipt, Snapshot};
use shanraq_security::{Error, Instruction, Service, Submission, audit};
pub use status::{Report, Status};
use std::collections::HashMap;

/// One private runtime for XML and JSON. Only accepted XML transfers reserve
/// message references. The number of reservations cannot exceed the posting limit.
pub struct Engine {
    service: Service,
    participants: HashMap<String, String>,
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
            reports: 0,
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.service.public_key()
    }
    pub fn balances(&mut self, token: Option<&str>, a: &str, b: &str) -> Result<Snapshot, Error> {
        self.service.balances(token, a, b)
    }
    pub fn posting(
        &mut self,
        token: Option<&str>,
        sequence: usize,
    ) -> Result<Option<JournalEntry>, Error> {
        self.service.posting(token, sequence)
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

    fn prepare<'a>(
        participants: &'a HashMap<String, String>,
        p: &'a Payment,
    ) -> Option<Instruction<'a>> {
        Some(Instruction {
            id: &p.transaction,
            from: participants.get(&p.debtor)?,
            to: participants.get(&p.creditor)?,
            amount: p.amount,
        })
    }

    /// Mixed-format input preserves request order and one result per caller.
    pub fn submit_group(
        &mut self,
        inputs: &[(Option<&str>, Input<'_>)],
    ) -> Vec<Result<Answer, Error>> {
        if let [(token, input)] = inputs {
            return vec![match input {
                Input::Xml(data) => self.submit(*token, data).map(Answer::Xml),
                Input::Json(t) => self.transfer(*token, *t).map(Answer::Json),
            }];
        }
        let xml: Vec<_> = inputs
            .iter()
            .map(|(_, input)| match input {
                Input::Xml(data) => parse(data).ok(),
                Input::Json(_) => None,
            })
            .collect();
        if self
            .reports
            .checked_add(xml.iter().flatten().count() as u64)
            .is_none()
        {
            return inputs.iter().map(|_| Err(Error::Unavailable)).collect();
        }
        let rows: Vec<_> = inputs
            .iter()
            .zip(&xml)
            .map(|((token, input), parsed)| Submission {
                token: *token,
                instruction: match input {
                    Input::Xml(_) => parsed
                        .as_ref()
                        .and_then(|p| Self::prepare(&self.participants, p)),
                    Input::Json(t) => *t,
                },
                reference: parsed.as_ref().map(reference),
            })
            .collect();
        let results = self.service.transfer_group(&rows);
        inputs
            .iter()
            .zip(xml)
            .zip(results)
            .map(|(((_, input), parsed), result)| match input {
                Input::Json(_) => result.map(Answer::Json),
                Input::Xml(_) => self.report(parsed, result).map(Answer::Xml),
            })
            .collect()
    }

    /// Return an XML status only for an authorized, addressable instruction.
    /// Storage and capacity failures remain retryable service errors.
    pub fn submit(&mut self, token: Option<&str>, xml: &[u8]) -> Result<Report, Error> {
        let parsed = parse(xml).ok();
        self.reports.checked_add(1).ok_or(Error::Unavailable)?;
        let result = if let Some(p) = &parsed {
            let t = Self::prepare(&self.participants, p);
            self.service.transfer_referenced(token, t, reference(p))
        } else {
            self.service.transfer(token, None)
        };
        self.report(parsed, result)
    }

    fn report(
        &mut self,
        parsed: Option<Payment>,
        result: Result<Receipt, Error>,
    ) -> Result<Report, Error> {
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
        self.reports += 1;
        Ok(Report::new(&p, self.reports, status))
    }
}

pub enum Input<'a> {
    Json(Option<Instruction<'a>>),
    Xml(&'a [u8]),
}
pub enum Answer {
    Json(Receipt),
    Xml(Report),
}

fn reference(p: &Payment) -> Reference {
    // Bind the parsed fields independently of XML prefixes and whitespace.
    let mut hash = Sha256::new().chain_update(b"shanraq/pacs.009/v1\0");
    for field in [
        &p.message,
        &p.created,
        &p.end_to_end,
        &p.debtor,
        &p.creditor,
    ] {
        hash.update(field.as_bytes());
        hash.update([0]);
    }
    Reference {
        message: Sha256::digest(p.message.as_bytes()).into(),
        envelope: hash.finalize().into(),
    }
}
