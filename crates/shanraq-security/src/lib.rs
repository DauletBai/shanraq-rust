//! Access boundary for a private settlement backend. The transport supplies
//! credentials only. The server owns principals, scope and the audit signer.
pub mod audit;
use audit::{Action, Decision, Report, Trail};
use sha2::{Digest, Sha256};
use shanraq_core::{Id, Money};
use shanraq_ledger::{JournalEntry, LedgerError, Reference, References};
use shanraq_runtime::{Error as RuntimeError, Receipt, Runtime, Snapshot};
use std::fmt;
use subtle::ConstantTimeEq;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Configuration,
    Unauthenticated,
    Forbidden,
    Invalid,
    Operation(RuntimeError),
    Unavailable,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Configuration => "invalid access configuration",
            Self::Unauthenticated => "authentication required",
            Self::Forbidden => "permission denied",
            Self::Invalid => "invalid request",
            Self::Operation(e) => return e.fmt(f),
            Self::Unavailable => "service unavailable",
        })
    }
}
impl std::error::Error for Error {}

pub enum Role {
    Reader,
    Operator { from: String, to: String },
    Auditor,
}

pub struct Grant {
    actor: String,
    role: Role,
    digest: [u8; 32],
}

fn digest(token: &str) -> Option<[u8; 32]> {
    if token.len() != 64
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    Some(Sha256::digest(token.as_bytes()).into())
}

impl Grant {
    /// Provision independent, uniformly random 32-byte credentials encoded as lowercase hex.
    pub fn new(actor: &str, role: Role, token: &str) -> Result<Self, Error> {
        Id::new(actor).map_err(|_| Error::Configuration)?;
        Ok(Self {
            actor: actor.to_owned(),
            role,
            digest: digest(token).ok_or(Error::Configuration)?,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Instruction<'a> {
    pub id: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub amount: Money,
}

impl Instruction<'_> {
    fn fingerprint(&self) -> Option<[u8; 32]> {
        let mut hash = Sha256::new().chain_update(b"shanraq/instruction/v1\0");
        for s in [self.id, self.from, self.to] {
            Id::new(s).ok()?;
            hash.update(s.as_bytes());
            hash.update([0]);
        }
        Some(
            hash.chain_update(self.amount.currency().code())
                .chain_update(self.amount.minor_units().to_be_bytes())
                .finalize()
                .into(),
        )
    }
}

/// One independent request with its own credential and audit record.
#[derive(Clone, Copy)]
pub struct Submission<'a> {
    pub token: Option<&'a str>,
    pub instruction: Option<Instruction<'a>>,
    pub reference: Option<Reference>,
}

pub type PostingRequest<'a> = (Instruction<'a>, Option<Reference>);

/// Trusted settlement backend owned by the authorization boundary.
pub trait Settlement: Send {
    fn post(
        &mut self,
        t: &Instruction<'_>,
        reference: Option<Reference>,
    ) -> Result<Receipt, RuntimeError>;
    /// Return one result per instruction in order. Override only when durable
    /// grouping can preserve the same semantics as individual posts.
    fn post_group(&mut self, rows: &[PostingRequest<'_>]) -> Vec<Result<Receipt, RuntimeError>> {
        rows.iter().map(|(t, r)| self.post(t, *r)).collect()
    }
    fn snapshot(&mut self, first: &str, second: &str) -> Result<Snapshot, RuntimeError>;
    fn posting(&mut self, sequence: usize) -> Result<Option<JournalEntry>, RuntimeError>;
}

struct Memory {
    runtime: Runtime,
    references: References,
}
impl Settlement for Memory {
    fn post(
        &mut self,
        t: &Instruction<'_>,
        reference: Option<Reference>,
    ) -> Result<Receipt, RuntimeError> {
        if let Some(r) = reference {
            self.references.check(t.id, r)?;
        }
        let result = self.runtime.transfer(t.id, t.from, t.to, t.amount)?;
        if let Some(r) = reference {
            self.references.bind(t.id, r)?;
        }
        Ok(result)
    }
    fn snapshot(&mut self, a: &str, b: &str) -> Result<Snapshot, RuntimeError> {
        self.runtime.snapshot(a, b)
    }
    fn posting(&mut self, sequence: usize) -> Result<Option<JournalEntry>, RuntimeError> {
        self.runtime.posting(sequence)
    }
}

/// An exclusive borrow spans the access decision, operation and audit event.
/// Never expose an alternate handle to the inner runtime.
pub struct Service {
    grants: Vec<Grant>,
    runtime: Box<dyn Settlement>,
    trail: Trail,
}

impl Service {
    pub fn new(
        opening: &[(&str, Money)],
        max_postings: usize,
        grants: Vec<Grant>,
        audit_limit: usize,
    ) -> Result<Self, Error> {
        Self::with_backend(opening, grants, audit_limit, || {
            Ok(Memory {
                runtime: Runtime::new(opening, max_postings).map_err(Error::Operation)?,
                references: References::default(),
            })
        })
    }

    /// Validate grants and prepare the audit signer before opening storage.
    pub fn with_backend<T: Settlement + 'static>(
        opening: &[(&str, Money)],
        grants: Vec<Grant>,
        audit_limit: usize,
        create: impl FnOnce() -> Result<T, Error>,
    ) -> Result<Self, Error> {
        if grants.is_empty() {
            return Err(Error::Configuration);
        }
        for (i, grant) in grants.iter().enumerate() {
            if grants[..i]
                .iter()
                .any(|g| g.actor == grant.actor || g.digest == grant.digest)
            {
                return Err(Error::Configuration);
            }
            if let Role::Operator { from, to } = &grant.role {
                let known = |id: &str| opening.iter().any(|(name, _)| *name == id);
                if from == to || !known(from) || !known(to) {
                    return Err(Error::Configuration);
                }
            }
        }
        Ok(Self {
            grants,
            trail: Trail::new(audit_limit)?,
            runtime: Box::new(create()?),
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.trail.public_key()
    }

    fn authenticate(&self, token: Option<&str>) -> Option<usize> {
        let mut matched = None;
        if let Some(candidate) = token.and_then(digest) {
            for (i, grant) in self.grants.iter().enumerate() {
                if bool::from(candidate.ct_eq(&grant.digest)) {
                    matched = Some(i);
                }
            }
        }
        matched
    }

    fn authorize(&mut self, token: Option<&str>, action: Action) -> Result<usize, Error> {
        let Some(i) = self.authenticate(token) else {
            self.trail
                .record(None, action, Decision::Unauthenticated, None, None);
            return Err(Error::Unauthenticated);
        };
        let grant = &self.grants[i];
        if !matches!(
            (&grant.role, action),
            (Role::Reader, Action::Balances | Action::Receipt)
                | (Role::Operator { .. }, Action::Transfer)
                | (Role::Auditor, Action::Export)
        ) {
            self.trail
                .record(Some(&grant.actor), action, Decision::Forbidden, None, None);
            return Err(Error::Forbidden);
        }
        Ok(i)
    }

    pub fn balances(&mut self, token: Option<&str>, a: &str, b: &str) -> Result<Snapshot, Error> {
        let i = self.authorize(token, Action::Balances)?;
        let result = self.runtime.snapshot(a, b);
        let decision = match result {
            Ok(_) => Decision::Read,
            Err(e) => failure(e),
        };
        self.trail.record(
            Some(&self.grants[i].actor),
            Action::Balances,
            decision,
            None,
            None,
        );
        result.map_err(Error::Operation)
    }

    /// A transport passes None for an undecodable transfer. Check permissions
    /// before disclosing validation errors or consulting the replay index.
    pub fn transfer(
        &mut self,
        token: Option<&str>,
        instruction: Option<Instruction<'_>>,
    ) -> Result<Receipt, Error> {
        self.transfer_checked(token, instruction, || true)
    }

    /// Enforce additional protocol reference constraints after role and account
    /// checks, before posting or replay. The predicate must be side-effect free.
    pub fn transfer_checked(
        &mut self,
        token: Option<&str>,
        instruction: Option<Instruction<'_>>,
        references_match: impl FnOnce() -> bool,
    ) -> Result<Receipt, Error> {
        self.execute(token, instruction, None, references_match)
    }

    pub fn transfer_referenced(
        &mut self,
        token: Option<&str>,
        instruction: Option<Instruction<'_>>,
        reference: Reference,
    ) -> Result<Receipt, Error> {
        self.execute(token, instruction, Some(reference), || true)
    }

    fn execute(
        &mut self,
        token: Option<&str>,
        instruction: Option<Instruction<'_>>,
        reference: Option<Reference>,
        references_match: impl FnOnce() -> bool,
    ) -> Result<Receipt, Error> {
        let i = self.authorize(token, Action::Transfer)?;
        let grant = &self.grants[i];
        let actor = Some(grant.actor.as_str());
        let Some(t) = instruction else {
            self.trail
                .record(actor, Action::Transfer, Decision::Invalid, None, None);
            return Err(Error::Invalid);
        };
        let fingerprint = t.fingerprint();
        if !matches!(&grant.role, Role::Operator { from, to } if from == t.from && to == t.to) {
            self.trail.record(
                actor,
                Action::Transfer,
                Decision::Forbidden,
                fingerprint,
                None,
            );
            return Err(Error::Forbidden);
        }
        let result = if references_match() {
            self.runtime.post(&t, reference)
        } else {
            Err(RuntimeError::Ledger(LedgerError::IdConflict))
        };
        self.finish(i, fingerprint, result)
    }

    /// Access checks run before the backend sees any instruction. If a row
    /// cannot be authorized, use the individual path for the entire slice
    /// so denied and accepted requests remain in original audit order.
    pub fn transfer_group(&mut self, requests: &[Submission<'_>]) -> Vec<Result<Receipt, Error>> {
        let mut actors = Vec::with_capacity(requests.len());
        let mut rows = Vec::with_capacity(requests.len());
        for request in requests {
            let (Some(i), Some(t)) = (self.authenticate(request.token), request.instruction) else {
                break;
            };
            if !matches!(&self.grants[i].role, Role::Operator {from,to} if from==t.from && to==t.to)
            {
                break;
            }
            actors.push(i);
            rows.push((t, request.reference));
        }
        if rows.len() != requests.len() || rows.len() < 2 {
            return requests
                .iter()
                .map(|r| self.execute(r.token, r.instruction, r.reference, || true))
                .collect();
        }
        let results = self.runtime.post_group(&rows);
        assert_eq!(rows.len(), results.len(), "backend result count");
        actors
            .into_iter()
            .zip(rows)
            .zip(results)
            .map(|((i, (t, _)), result)| self.finish(i, t.fingerprint(), result))
            .collect()
    }

    fn finish(
        &mut self,
        i: usize,
        fingerprint: Option<[u8; 32]>,
        result: Result<Receipt, RuntimeError>,
    ) -> Result<Receipt, Error> {
        let actor = Some(self.grants[i].actor.as_str());
        let (decision, posting) = match result {
            Ok(r) => (
                if r.replayed {
                    Decision::Replayed
                } else {
                    Decision::Settled
                },
                Some(r.sequence),
            ),
            Err(e) => (failure(e), None),
        };
        self.trail
            .record(actor, Action::Transfer, decision, fingerprint, posting);
        result.map_err(Error::Operation)
    }

    /// Read a historical posting by its one-based sequence under reader access.
    pub fn posting(
        &mut self,
        token: Option<&str>,
        sequence: usize,
    ) -> Result<Option<JournalEntry>, Error> {
        let i = self.authorize(token, Action::Receipt)?;
        let result = self.runtime.posting(sequence);
        let (decision, posting) = match &result {
            Ok(entry) => (Decision::Read, entry.as_ref().map(|e| e.sequence)),
            Err(e) => (failure(*e), None),
        };
        self.trail.record(
            Some(&self.grants[i].actor),
            Action::Receipt,
            decision,
            None,
            posting,
        );
        result.map_err(Error::Operation)
    }

    pub fn export(&mut self, token: Option<&str>) -> Result<Report, Error> {
        let i = self.authorize(token, Action::Export)?;
        self.trail.record(
            Some(&self.grants[i].actor),
            Action::Export,
            Decision::Exported,
            None,
            None,
        );
        Ok(self.trail.report())
    }
}

fn failure(error: RuntimeError) -> Decision {
    match error {
        RuntimeError::Ledger(LedgerError::IdConflict) => Decision::Conflict,
        RuntimeError::Unavailable | RuntimeError::Ledger(LedgerError::JournalFull) => {
            Decision::Unavailable
        }
        RuntimeError::InvalidId => Decision::Invalid,
        _ => Decision::Rejected,
    }
}
