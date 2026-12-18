use shanraq_core::{Currency, Id, Money};
use shanraq_journal::FileLedger;
use shanraq_ledger::Transfer;
use shanraq_security::{
    Error, Grant, Instruction, Role, Service,
    audit::{Attestation, Cursor, Decision, Report, Signer},
};
use std::{env, fs, process};

fn usd(n: u64) -> Money {
    Money::from_minor(Currency::Usd, n)
}
fn opening() -> [(&'static str, Money); 2] {
    [("A", usd(100)), ("B", usd(0))]
}
fn actor(name: &str, role: Role, ch: &str) -> Grant {
    Grant::new(name, role, &ch.repeat(64)).unwrap()
}
fn operator() -> Role {
    Role::Operator {
        from: "A".into(),
        to: "B".into(),
    }
}
fn service(limit: usize) -> Service {
    Service::new(
        &opening(),
        10,
        vec![
            actor("op", operator(), "a"),
            actor("read", Role::Reader, "b"),
            actor("audit", Role::Auditor, "c"),
        ],
        limit,
    )
    .unwrap()
}
fn issue(n: u64) -> Instruction<'static> {
    Instruction {
        id: "p",
        from: "A",
        to: "B",
        amount: usd(n),
    }
}
fn export(db: &mut Service) -> Report {
    db.export(Some(&"c".repeat(64))).unwrap()
}

#[test]
fn configuration_fails_closed() {
    for bad in ["short", &"A".repeat(64), &"0".repeat(65)] {
        assert!(matches!(
            Grant::new("a", Role::Reader, bad),
            Err(Error::Configuration)
        ));
    }
    for grants in [
        vec![],
        vec![actor("x", Role::Reader, "a"), actor("x", operator(), "b")],
        vec![actor("x", Role::Reader, "a"), actor("y", operator(), "a")],
        vec![actor(
            "x",
            Role::Operator {
                from: "A".into(),
                to: "X".into(),
            },
            "a",
        )],
    ] {
        assert!(matches!(
            Service::new(&opening(), 10, grants, 10),
            Err(Error::Configuration)
        ));
    }
    assert!(matches!(
        Service::new(&opening(), 10, vec![actor("x", Role::Reader, "b")], 0),
        Err(Error::Configuration)
    ));
}

#[test]
fn decisions_match_operations_and_posting_numbers() {
    let mut db = service(16);
    let op = "a".repeat(64);
    let read = "b".repeat(64);
    assert_eq!(
        db.transfer(None, Some(issue(10))),
        Err(Error::Unauthenticated)
    );
    assert_eq!(
        db.transfer(Some(&read), Some(issue(10))),
        Err(Error::Forbidden)
    );
    assert!(db.transfer(Some(&op), Some(issue(110))).is_err());
    assert_eq!(db.transfer(Some(&op), Some(issue(10))).unwrap().sequence, 1);
    assert!(db.transfer(Some(&op), Some(issue(10))).unwrap().replayed);
    assert!(db.transfer(Some(&op), Some(issue(9))).is_err());
    let reverse = Instruction {
        from: "B",
        to: "A",
        ..issue(10)
    };
    assert_eq!(db.transfer(Some(&op), Some(reverse)), Err(Error::Forbidden));
    let state = db.balances(Some(&read), "A", "B").unwrap();
    assert_eq!(
        (state.first, state.second, state.postings),
        (usd(90), usd(10), 1)
    );
    let report = export(&mut db);
    use Decision::*;
    assert_eq!(
        report.events.iter().map(|e| e.decision).collect::<Vec<_>>(),
        [
            Unauthenticated,
            Forbidden,
            Rejected,
            Settled,
            Replayed,
            Conflict,
            Forbidden,
            Read,
            Exported
        ]
    );
    let e = &report.events;
    assert_eq!(e[0].actor, None);
    assert_eq!(e[1].actor.as_deref(), Some("read"));
    assert_eq!(e[3].posting, Some(1));
    assert_eq!(e[4].posting, Some(1));
    assert!(e[3].instruction_digest.is_some());
    assert_eq!(e[3].instruction_digest, e[4].instruction_digest);
    assert_ne!(e[3].instruction_digest, e[5].instruction_digest);
    assert!(report.verify(&db.public_key(), Some(Cursor::default())));
}

#[test]
fn verify_without_the_service_and_detect_modified_history() {
    let mut db = service(16);
    let public = db.public_key();
    db.transfer(Some(&"a".repeat(64)), Some(issue(12))).unwrap();
    export(&mut db);
    let json = serde_json::to_vec(&export(&mut db)).unwrap();
    drop(db);
    let report: Report = serde_json::from_slice(&json).unwrap();
    assert!(report.verify(&public, None));
    assert!(!report.verify(&service(16).public_key(), None));
    for variant in 0..8 {
        let mut changed = report.clone();
        match variant {
            0 => changed.events.swap(0, 1),
            1 => {
                changed.events.remove(1);
            }
            2 => {
                changed.events.pop();
            }
            3 => changed.events[0].actor = Some("someone".into()),
            4 => changed.events[0].posting = None,
            5 => changed.before.digest[0] ^= 1,
            6 => changed.events[0].decision = Decision::Forbidden,
            _ => changed.head.sequence += 1,
        }
        assert!(!changed.verify(&public, None));
    }
}

#[test]
fn retention_makes_missing_intervals_explicit() {
    let mut db = service(2);
    let public = db.public_key();
    let first = export(&mut db);
    let second = export(&mut db);
    let third = export(&mut db);
    assert_eq!(third.before, first.head);
    assert!(third.verify(&public, Some(first.head)));
    assert!(third.verify(&public, Some(second.head)));
    assert!(!third.verify(&public, Some(Cursor::default())));
    let fourth = export(&mut db);
    assert!(!fourth.verify(&public, Some(first.head)));
    assert!(!second.verify(&public, Some(fourth.head)));
}

#[test]
fn independently_replay_signed_book_and_reject_another_valid_version() {
    let dir = env::temp_dir().join(format!("shanraq-signed-{}", process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("journal");
    let book = Id::new("example").unwrap();
    let (public, bytes, empty) = {
        let signer = Signer::generate().unwrap();
        let public = signer.public_key();
        let mut db = FileLedger::create(&path, &opening(), 10).unwrap();
        let empty = db.checkpoint().unwrap();
        db.settle(Transfer {
            id: "x".into(),
            from: "A".into(),
            to: "B".into(),
            amount: usd(20),
        })
        .unwrap();
        let bytes = serde_json::to_vec(&signer.attest(book, db.checkpoint().unwrap())).unwrap();
        (public, bytes, empty)
    };
    let before = fs::read(&path).unwrap();
    let c = FileLedger::inspect(&path, &opening(), 10).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    let proof: Attestation = serde_json::from_slice(&bytes).unwrap();
    assert!(proof.matches(&public, book, c));
    assert!(!proof.matches(&public, Id::new("other").unwrap(), c));
    assert!(!proof.matches(&public, book, empty));
    assert!(!proof.matches(&Signer::generate().unwrap().public_key(), book, c));
    let mut db = FileLedger::open(&path, &opening(), 10).unwrap();
    db.settle(Transfer {
        id: "y".into(),
        from: "A".into(),
        to: "B".into(),
        amount: usd(20),
    })
    .unwrap();
    drop(db);
    assert!(!proof.matches(
        &public,
        book,
        FileLedger::inspect(&path, &opening(), 10).unwrap()
    ));
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn mixed_group_keeps_permissions_audit_order_and_individual_receipts() {
    use shanraq_security::Submission;
    let mut db = service(20);
    let (op, read) = ("a".repeat(64), "b".repeat(64));
    let row = Submission {
        token: Some(&op),
        instruction: Some(issue(10)),
        reference: None,
    };
    let second = Submission {
        instruction: Some(Instruction {
            id: "q",
            ..issue(10)
        }),
        ..row
    };
    let denied = Submission {
        token: Some(&read),
        ..second
    };
    let unknown = Submission {
        token: None,
        ..second
    };
    let invalid = Submission {
        instruction: None,
        ..second
    };
    let results = db.transfer_group(&[row, denied, unknown, invalid, second]);
    assert_eq!(results[0].unwrap().sequence, 1);
    assert_eq!(results[1], Err(Error::Forbidden));
    assert_eq!(results[2], Err(Error::Unauthenticated));
    assert_eq!(results[3], Err(Error::Invalid));
    assert_eq!(results[4].unwrap().sequence, 2);
    assert!(
        db.transfer_group(&[second, row])
            .iter()
            .all(|r| r.unwrap().replayed)
    );
    let report = export(&mut db);
    use Decision::*;
    assert_eq!(
        report.events.iter().map(|e| e.decision).collect::<Vec<_>>(),
        [
            Settled,
            Forbidden,
            Unauthenticated,
            Invalid,
            Settled,
            Replayed,
            Replayed,
            Exported
        ]
    );
    assert_eq!(report.events[5].posting, Some(2));
    assert_eq!(report.events[6].posting, Some(1));
}
