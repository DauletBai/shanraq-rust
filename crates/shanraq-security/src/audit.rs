//! Signed windows over an ordered, bounded trail. Keys are pinned out of band.
use ring::{
    rand::SystemRandom,
    signature::{self, Ed25519KeyPair, KeyPair},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shanraq_core::Id;
use shanraq_journal::Checkpoint;
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

const WINDOW: &[u8] = b"shanraq/audit-window/v1\0";
const ENTRY: &[u8] = b"shanraq/audit-entry/v1\0";
const JOURNAL: &[u8] = b"shanraq/ledger-checkpoint/v1\0";

/// An ephemeral signing identity. Only the public verification key is exported.
pub struct Signer(Ed25519KeyPair);
impl Signer {
    pub fn generate() -> Result<Self, super::Error> {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| super::Error::Unavailable)?;
        Ed25519KeyPair::from_pkcs8(doc.as_ref())
            .map(Self)
            .map_err(|_| super::Error::Unavailable)
    }
    pub fn public_key(&self) -> [u8; 32] {
        self.0
            .public_key()
            .as_ref()
            .try_into()
            .expect("Ed25519 public key")
    }
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        self.0.sign(message).as_ref().to_vec()
    }

    /// The caller owns the signing authority and supplies a trusted book identifier.
    pub fn attest(&self, book: Id<'_>, checkpoint: Checkpoint) -> Attestation {
        Attestation {
            entries: checkpoint.entries,
            digest: checkpoint.digest,
            signature: self.sign(&statement(book, checkpoint)),
        }
    }
}

fn valid(key: &[u8; 32], message: &[u8], sig: &[u8]) -> bool {
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(message, sig)
        .is_ok()
}

fn statement(book: Id<'_>, c: Checkpoint) -> [u8; 32] {
    Sha256::new()
        .chain_update(JOURNAL)
        .chain_update(book.as_str())
        .chain_update(c.entries.to_be_bytes())
        .chain_update(c.digest)
        .finalize()
        .into()
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Attestation {
    entries: u64,
    digest: [u8; 32],
    signature: Vec<u8>,
}
impl Attestation {
    /// Match the *entire* independently replayed book, including its final length.
    pub fn matches(&self, key: &[u8; 32], book: Id<'_>, actual: Checkpoint) -> bool {
        self.entries == actual.entries
            && self.digest == actual.digest
            && valid(key, &statement(book, actual), &self.signature)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Balances,
    Receipt,
    Transfer,
    Export,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Unauthenticated,
    Forbidden,
    Invalid,
    Conflict,
    Rejected,
    Unavailable,
    Read,
    Settled,
    Replayed,
    Exported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub sequence: u64,
    pub unix_ms: u64,
    pub actor: Option<String>,
    pub action: Action,
    pub decision: Decision,
    pub instruction_digest: Option<[u8; 32]>,
    pub posting: Option<usize>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub sequence: u64,
    pub digest: [u8; 32],
}

impl Cursor {
    fn advance(self, event: &Event) -> Self {
        let digest = Sha256::new()
            .chain_update(ENTRY)
            .chain_update(self.digest)
            .chain_update(serde_json::to_vec(event).expect("fixed event fields"))
            .finalize()
            .into();
        Self {
            sequence: event.sequence,
            digest,
        }
    }
}
fn window(before: Cursor, head: Cursor) -> [u8; 32] {
    Sha256::new()
        .chain_update(WINDOW)
        .chain_update(before.sequence.to_be_bytes())
        .chain_update(before.digest)
        .chain_update(head.sequence.to_be_bytes())
        .chain_update(head.digest)
        .finalize()
        .into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub before: Cursor,
    pub events: Vec<Event>,
    pub head: Cursor,
    signature: Vec<u8>,
}

impl Report {
    /// Require the caller's last trusted cursor to prove continuity. A missing
    /// cursor verifies this window alone and cannot establish freshness.
    pub fn verify(&self, key: &[u8; 32], anchor: Option<Cursor>) -> bool {
        if !valid(key, &window(self.before, self.head), &self.signature) {
            return false;
        }
        let mut current = self.before;
        let mut linked = anchor.is_none() || anchor == Some(current);
        for event in &self.events {
            if current.sequence.checked_add(1) != Some(event.sequence) {
                return false;
            }
            current = current.advance(event);
            linked |= anchor == Some(current);
        }
        current == self.head && linked
    }
}

pub(crate) struct Trail {
    signer: Signer,
    before: Cursor,
    head: Cursor,
    // Keep each post-event digest so eviction does not re-serialize and
    // hash an old event. Report verification still rebuilds the entire chain.
    events: VecDeque<(Event, [u8; 32])>,
    limit: usize,
}
impl Trail {
    pub(crate) fn new(limit: usize) -> Result<Self, super::Error> {
        if !(1..=65536).contains(&limit) {
            return Err(super::Error::Configuration);
        }
        Ok(Self {
            signer: Signer::generate()?,
            before: Cursor::default(),
            head: Cursor::default(),
            events: VecDeque::with_capacity(limit),
            limit,
        })
    }
    pub(crate) fn public_key(&self) -> [u8; 32] {
        self.signer.public_key()
    }
    pub(crate) fn record(
        &mut self,
        actor: Option<&str>,
        action: Action,
        decision: Decision,
        instruction_digest: Option<[u8; 32]>,
        posting: Option<usize>,
    ) {
        if self.events.len() == self.limit {
            let (oldest, digest) = self.events.pop_front().expect("positive limit");
            self.before = Cursor {
                sequence: oldest.sequence,
                digest,
            };
        }
        let event = Event {
            sequence: self.head.sequence + 1,
            unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            actor: actor.map(str::to_owned),
            action,
            decision,
            instruction_digest,
            posting,
        };
        self.head = self.head.advance(&event);
        self.events.push_back((event, self.head.digest));
    }
    pub(crate) fn report(&self) -> Report {
        Report {
            before: self.before,
            head: self.head,
            events: self.events.iter().map(|(e, _)| e.clone()).collect(),
            signature: self.signer.sign(&window(self.before, self.head)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicted_digests_match_the_original_chain_across_wraps() {
        for size in [1, 3, 16] {
            let mut trail = Trail::new(size).unwrap();
            let mut cursors = vec![Cursor::default()];
            for i in 1..=64 {
                trail.record(
                    Some("operator"),
                    Action::Transfer,
                    Decision::Settled,
                    Some([i as u8; 32]),
                    Some(i),
                );
                let report = trail.report();
                let expected = cursors[i - 1].advance(report.events.last().unwrap());
                cursors.push(expected);
                assert_eq!(report.head, expected);
                assert_eq!(report.before, cursors[i.saturating_sub(size)]);
                assert!(report.verify(&trail.public_key(), Some(cursors[i - 1])));
            }
        }
    }
}
