//! Access boundary for a private in-memory runtime. The transport supplies
//! credentials only. The server owns principals, scope and the audit signer.
pub mod audit;
use audit::{Action, Decision, Report, Trail};
use sha2::{Digest, Sha256};
use shanraq_core::{Id, Money};
use shanraq_ledger::LedgerError;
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

/// An exclusive borrow spans the access decision, operation and audit event.
/// Never expose an alternate handle to the inner runtime.
pub struct Service {
    grants: Vec<Grant>,
    runtime: Runtime,
    trail: Trail,
}

impl Service {
    pub fn new(
        opening: &[(&str, Money)],
        max_postings: usize,
        grants: Vec<Grant>,
        audit_limit: usize,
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
            runtime: Runtime::new(opening, max_postings).map_err(Error::Operation)?,
            trail: Trail::new(audit_limit)?,
        })
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.trail.public_key()
    }

    fn authorize(&mut self, token: Option<&str>, action: Action) -> Result<usize, Error> {
        let mut matched = None;
        if let Some(candidate) = token.and_then(digest) {
            for (i, grant) in self.grants.iter().enumerate() {
                if bool::from(candidate.ct_eq(&grant.digest)) {
                    matched = Some(i);
                }
            }
        }
        let Some(i) = matched else {
            self.trail
                .record(None, action, Decision::Unauthenticated, None, None);
            return Err(Error::Unauthenticated);
        };
        let grant = &self.grants[i];
        if !matches!(
            (&grant.role, action),
            (Role::Reader, Action::Balances)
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
            self.runtime.transfer(t.id, t.from, t.to, t.amount)
        } else {
            Err(RuntimeError::Ledger(LedgerError::IdConflict))
        };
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
