use shanraq_core::{Currency::Kzt, Money};
use shanraq_engine::{Grouped, Replicated};
use shanraq_ledger::{LedgerError, Reference};
use shanraq_recovery::{
    Book,
    consensus::{BatchTransport, Coordinator, Frames, Replies, Reply, Request, Transport, Voter},
};
use shanraq_runtime::Error;
use shanraq_security::{Instruction, Settlement};
use std::{fs, path::PathBuf};

const fn money(n: u64) -> Money {
    Money::from_minor(Kzt, n)
}
const BOOK: Book<'static> = Book {
    id: "engine-test",
    opening: &[("A", money(100)), ("B", money(0))],
    limit: 2,
};
fn payment(id: &str) -> Instruction<'_> {
    Instruction {
        id,
        from: "A",
        to: "B",
        amount: money(30),
    }
}
const REF: Reference = Reference {
    message: [1; 32],
    envelope: [2; 32],
};

struct Links {
    nodes: Vec<Voter>,
    lose_after: usize,
    groups: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}
impl Transport for Links {
    fn exchange(&mut self, id: u8, r: &Request) -> Option<Reply> {
        let reply = self.nodes[id as usize].handle(r).unwrap();
        if self.lose_after == 0 {
            return None;
        }
        self.lose_after -= 1;
        reply
    }
}
impl BatchTransport for Links {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        self.groups
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::array::from_fn(|i| {
            let result = self.nodes[i]
                .handle_batch(frames[i].as_ref()?, payload)
                .unwrap();
            if i >= self.lose_after { None } else { result }
        })
    }
}
struct Fixture(PathBuf);
impl Fixture {
    fn new(label: &str) -> Self {
        let p = std::env::temp_dir().join(format!("shanraq-eng-{label}-{}", std::process::id()));
        fs::create_dir(&p).unwrap();
        for i in 0..3 {
            Voter::create(BOOK, i, &p.join(i.to_string())).unwrap();
        }
        Self(p)
    }
    fn links(&self) -> Links {
        Links {
            nodes: (0..3)
                .map(|i| Voter::open(BOOK, i, &self.0.join(i.to_string())).unwrap())
                .collect(),
            lose_after: usize::MAX,
            groups: Default::default(),
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn lost_quorum_reply_stops_reads_then_recovers_binding_and_receipt() {
    let f = Fixture::new("loss");
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    // Let the three heartbeats and just one acceptance reply through.
    links.lose_after = 4;
    let mut service = Replicated::new(leader, links).unwrap();
    assert_eq!(
        service.post(&payment("a"), Some(REF)),
        Err(Error::Unavailable)
    );
    assert_eq!(service.snapshot("A", "B"), Err(Error::Unavailable));
    assert_eq!(service.posting(1), Err(Error::Unavailable));
    drop(service);
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 2, &mut links).unwrap();
    let mut service = Replicated::new(leader, links).unwrap();
    assert!(service.post(&payment("a"), Some(REF)).unwrap().replayed);
    assert_eq!(
        service.post(&payment("b"), Some(REF)),
        Err(LedgerError::IdConflict.into())
    );
    assert_eq!(service.snapshot("A", "B").unwrap().postings, 1);
}

#[test]
fn snapshot_then_replay_preserves_references_and_full_book_retries() {
    let f = Fixture::new("restore");
    let path = f.0.join("state");
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    let mut service = Replicated::new(leader, links).unwrap();
    let first = service.post(&payment("first"), None).unwrap();
    assert!(service.post(&payment("first"), Some(REF)).unwrap().replayed);
    let anchor = service.save(&path).unwrap();
    assert_eq!(anchor.slots, 2);
    let other = Reference {
        message: [3; 32],
        envelope: [4; 32],
    };
    service.post(&payment("second"), Some(other)).unwrap();
    drop(service);
    let mut links = f.links();
    let leader = Coordinator::campaign_from_snapshot(BOOK, 2, &mut links, &path, anchor).unwrap();
    let mut service = Replicated::new(leader, links).unwrap();
    assert_eq!(
        service.post(&payment("first"), Some(other)),
        Err(LedgerError::IdConflict.into())
    );
    assert_eq!(
        service.post(&payment("new"), Some(REF)),
        Err(LedgerError::IdConflict.into())
    );
    assert_eq!(
        service.post(&payment("new"), None),
        Err(LedgerError::JournalFull.into())
    );
    let replay = service.post(&payment("first"), Some(REF)).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.from_after, first.from_after);
    assert_eq!(service.snapshot("A", "B").unwrap().first, money(40));
    assert_eq!(service.posting(2).unwrap().unwrap().transfer.id, "second");
}

#[test]
fn one_group_preserves_intermediate_receipts_and_xml_binding_across_restart() {
    let f = Fixture::new("group-ok");
    let mut links = f.links();
    let groups = links.groups.clone();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    // The second payment spends funds credited within the same group.
    let back = Instruction {
        id: "back",
        from: "B",
        to: "A",
        amount: money(20),
    };
    let rows = [(payment("first"), Some(REF)), (back, None)];
    let replies = engine.post_group(&rows);
    assert_eq!(groups.load(std::sync::atomic::Ordering::Relaxed), 1);
    let (a, b) = (replies[0].unwrap(), replies[1].unwrap());
    assert_eq!(
        (a.sequence, a.from_after, a.to_after),
        (1, money(70), money(30))
    );
    assert_eq!(
        (b.sequence, b.from_after, b.to_after),
        (2, money(10), money(90))
    );
    assert!(!a.replayed && !b.replayed);
    drop(engine);
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 2, &mut links).unwrap();
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    let replay = engine.post_group(&rows);
    assert!(replay.iter().all(|r| r.unwrap().replayed));
    assert_eq!(replay[0].unwrap().from_after, a.from_after);
    assert_eq!(
        engine.post(&payment("other"), Some(REF)),
        Err(LedgerError::IdConflict.into())
    );
    assert_eq!(engine.snapshot("A", "B").unwrap().postings, 2);
}

#[test]
fn lost_batch_ack_never_returns_speculative_receipts() {
    let f = Fixture::new("group-loss");
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    links.lose_after = 1;
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    let rows = [(payment("first"), None), (payment("second"), Some(REF))];
    assert_eq!(engine.post_group(&rows), [Err(Error::Unavailable); 2]);
    assert_eq!(engine.posting(1), Err(Error::Unavailable));
    assert_eq!(engine.post_group(&rows), [Err(Error::Unavailable); 2]);
    drop(engine);
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 2, &mut links).unwrap();
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    assert!(engine.post_group(&rows).iter().all(|r| r.unwrap().replayed));
    assert_eq!(engine.snapshot("A", "B").unwrap().first, money(40));
}

#[test]
fn group_checks_cumulative_funding_replays_conflicts_and_capacity_in_order() {
    let f = Fixture::new("group-invalid");
    let mut links = f.links();
    let groups = links.groups.clone();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    let a = Instruction {
        amount: money(80),
        ..payment("a")
    };
    let b = payment("b");
    let result = engine.post_group(&[(a, None), (b, Some(REF))]);
    assert_eq!(result[0].unwrap().sequence, 1);
    assert_eq!(result[1], Err(LedgerError::InsufficientFunds.into()));
    let c = Instruction {
        amount: money(20),
        ..payment("c")
    };
    let result = engine.post_group(&[(a, Some(REF)), (c, Some(REF)), (c, None)]);
    assert!(result[0].unwrap().replayed);
    assert_eq!(result[1], Err(LedgerError::IdConflict.into()));
    assert_eq!(result[2].unwrap().sequence, 2);
    assert_eq!(groups.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert_eq!(engine.snapshot("A", "B").unwrap().first, money(0));
    drop(engine);
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 2, &mut links).unwrap();
    assert_eq!(leader.day().status("b"), None);
    assert_eq!(leader.day().journal().len(), 2);
}

#[test]
fn duplicate_groups_never_vote_twice_or_replace_an_xml_binding() {
    let f = Fixture::new("dup");
    let mut links = f.links();
    let groups = links.groups.clone();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    let replies = engine.post_group(&[(payment("a"), Some(REF)), (payment("b"), Some(REF))]);
    assert_eq!(replies[0].unwrap().sequence, 1);
    assert_eq!(replies[1], Err(LedgerError::IdConflict.into()));
    let replies = engine.post_group(&[(payment("b"), None), (payment("b"), None)]);
    assert!(!replies[0].unwrap().replayed);
    assert!(replies[1].unwrap().replayed);
    assert_eq!(groups.load(std::sync::atomic::Ordering::Relaxed), 0);
    let too_many = engine.post_group(&[(payment("c"), None), (payment("a"), Some(REF))]);
    assert_eq!(too_many[0], Err(LedgerError::JournalFull.into()));
    assert!(too_many[1].unwrap().replayed);
    assert_eq!(engine.snapshot("A", "B").unwrap().postings, 2);
}

#[test]
fn two_acknowledgements_are_sufficient_and_each_receipt_remains_addressable() {
    let f = Fixture::new("group-majority");
    let mut links = f.links();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    links.lose_after = 2;
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    let results = engine.post_group(&[(payment("a"), None), (payment("b"), Some(REF))]);
    assert_eq!(results[0].unwrap().from_after, money(70));
    assert_eq!(results[1].unwrap().from_after, money(40));
    assert_eq!(engine.posting(2).unwrap().unwrap().transfer.id, "b");
}

#[test]
fn unencodable_second_reference_does_not_vote_twice_for_first_payment() {
    let f = Fixture::new("encoding");
    let mut links = f.links();
    let groups = links.groups.clone();
    let leader = Coordinator::campaign(BOOK, 1, &mut links).unwrap();
    let mut engine = Grouped(Replicated::new(leader, links).unwrap());
    // This fits a plain transfer but exceeds the referenced command format.
    let long = "x".repeat(43);
    let results = engine.post_group(&[(payment("first"), None), (payment(&long), Some(REF))]);
    assert_eq!(results[0].unwrap().sequence, 1);
    assert_eq!(results[1], Err(Error::InvalidId));
    assert_eq!(groups.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert_eq!(
        engine.post(&payment("second"), Some(REF)).unwrap().sequence,
        2
    );
}
