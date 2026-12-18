use super::*;
use shanraq_core::Currency;
use shanraq_rtgs::{Priority::*, Status::*};
use std::{env, fs, io::Write, path::PathBuf, process};

const fn usd(n: u64) -> Money {
    Money::from_minor(Currency::Usd, n)
}
const BOOK: Book<'static> = Book {
    id: "day-001",
    opening: &[("A", usd(100)), ("B", usd(50)), ("C", usd(100))],
    limit: 10,
};
fn tx(id: &str, from: &str, to: &str, amount: u64) -> Transfer {
    Transfer {
        id: id.into(),
        from: from.into(),
        to: to.into(),
        amount: usd(amount),
    }
}

struct Temp(PathBuf);
impl Temp {
    fn new(label: &str) -> Self {
        let dir = env::temp_dir().join(format!("shanraq-ha-{}-{label}", process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn paths(&self, label: &str) -> [PathBuf; 3] {
        [
            self.0.join("witness"),
            self.0.join(format!("{label}.one")),
            self.0.join(format!("{label}.two")),
        ]
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn files([witness, primary, standby]: &[PathBuf; 3]) -> Files<'_> {
    Files {
        witness,
        primary,
        standby,
    }
}

#[test]
fn replay_rebuilds_priority_fifo_holds_decisions_and_cutoff() {
    let temp = Temp::new("state");
    let paths = temp.paths("start");
    let f = files(&paths);
    let mut d = BOOK.create(f).unwrap();
    d.reserve(tx("h", "A", "B", 60)).unwrap();
    d.submit(tx("n", "A", "C", 90), Normal).unwrap();
    d.submit(tx("u1", "A", "B", 65), Urgent).unwrap();
    d.submit(tx("u2", "A", "B", 10), Urgent).unwrap();
    d.reserve(tx("x", "B", "C", 25)).unwrap();
    d.cancel("x").unwrap();
    let mark = d.checkpoint().unwrap();
    drop(d);
    let mut d = Book {
        opening: &[BOOK.opening[2], BOOK.opening[0], BOOK.opening[1]],
        ..BOOK
    }
    .open(f, mark)
    .unwrap();
    let day = d.day().unwrap();
    assert_eq!(day.balance("A").unwrap().available, usd(40));
    assert_eq!(day.balance("B").unwrap().incoming, usd(60));
    assert_eq!(
        day.queue("A")
            .unwrap()
            .map(|(_, t)| t.id.as_str())
            .collect::<Vec<_>>(),
        ["u1", "u2", "n"]
    );
    assert_eq!(d.cancel("x").unwrap(), Cancelled);
    assert_eq!(d.reserve(tx("h", "A", "B", 60)).unwrap(), Held);
    assert_eq!(d.submit(tx("n", "A", "C", 90), Normal).unwrap(), Queued);
    assert!(d.submit(tx("n", "A", "C", 90), Urgent).is_err());
    assert!(d.reserve(tx("bad", "A", "B", 1)).is_err());
    assert!(d.submit(tx(&"X".repeat(65), "A", "C", 1), Normal).is_err());
    assert_eq!(d.checkpoint().unwrap(), mark);
    d.confirm("h").unwrap();
    d.submit(tx("credit", "C", "A", 40), Normal).unwrap();
    assert_eq!(d.day().unwrap().status("u1"), Some(Settled { sequence: 3 }));
    assert_eq!(d.day().unwrap().status("u2"), Some(Settled { sequence: 4 }));
    d.reserve(tx("unresolved", "B", "A", 20)).unwrap();
    let report = d.close().unwrap();
    assert_eq!(
        (report.settled, report.expired, report.cancelled),
        (4, 2, 1)
    );
    let head = d.checkpoint().unwrap();
    assert_eq!(head.commands, 10);
    drop(d);
    let mut d = BOOK.open(f, mark).unwrap();
    assert!(d.day().unwrap().is_closed());
    assert_eq!(d.confirm("h").unwrap(), Settled { sequence: 1 });
    assert_eq!(d.day().unwrap().status("n"), Some(Expired));
    assert!(d.submit(tx("late", "A", "B", 1), Normal).is_err());
    assert_eq!(d.close().unwrap(), report);
    assert_eq!(d.checkpoint().unwrap(), head);
}

#[test]
fn single_writer_and_failover_preserve_original_evidence() {
    let t = Temp::new("loss");
    let paths = t.paths("orig");
    let f = files(&paths);
    let next = t.paths("new");
    let mut d = BOOK.create(f).unwrap();
    d.submit(tx("a", "A", "B", 50), Normal).unwrap();
    let mark = d.checkpoint().unwrap();
    assert!(BOOK.create(f).is_err());
    assert!(BOOK.open(f, mark).is_err());
    assert!(BOOK.failover(files(&next), f.standby, mark).is_err());
    drop(d);
    let mut wrong = fs::read(f.primary).unwrap();
    wrong[34] ^= 1;
    fs::write(f.primary, &wrong).unwrap();
    assert!(BOOK.open(f, mark).is_err());
    assert!(BOOK.failover(files(&next), f.primary, mark).is_err());
    assert!(!next[1].exists());
    let mut d = BOOK.failover(files(&next), f.standby, mark).unwrap();
    assert_eq!(
        d.submit(tx("a", "A", "B", 50), Normal).unwrap(),
        Settled { sequence: 1 }
    );
    assert!(d.submit(tx("a", "A", "B", 51), Normal).is_err());
    assert_eq!(d.checkpoint().unwrap(), mark);
    d.submit(tx("b", "A", "B", 1), Normal).unwrap();
    drop(d);
    assert_eq!(fs::read(f.primary).unwrap(), wrong);
    assert!(
        BOOK.failover(files(&t.paths("old")), f.standby, mark)
            .is_err()
    );
    let d = BOOK.open(files(&next), mark).unwrap();
    assert_eq!(d.day().unwrap().balance("B").unwrap().booked, usd(101));
}

#[test]
fn injected_write_failure_stops_reads_and_writes_until_recovery() {
    let t = Temp::new("io");
    let paths = t.paths("orig");
    let f = files(&paths);
    let mut d = BOOK.create(f).unwrap();
    d.reserve(tx("a", "A", "B", 20)).unwrap();
    let mark = d.checkpoint().unwrap();
    d.standby = File::open(f.standby).unwrap(); // Inject a read-only descriptor.
    assert!(matches!(d.confirm("a"), Err(Error::Uncertain(_))));
    assert!(matches!(d.day(), Err(Error::RecoveryRequired)));
    assert!(d.checkpoint().is_err());
    assert!(d.close().is_err());
    assert!(d.backup(&t.0.join("bad")).is_err());
    drop(d);
    assert!(BOOK.open(f, mark).is_err());
    let mut d = BOOK
        .failover(files(&t.paths("new")), f.primary, mark)
        .unwrap();
    assert_eq!(d.day().unwrap().status("a"), Some(Held));
    assert_eq!(d.confirm("a").unwrap(), Settled { sequence: 1 });
}

#[test]
fn process_exit_after_commit_and_before_next_commit() {
    const CHILD: &str = "SHANRAQ_HA_TEST_CHILD";
    if let Some(root) = env::var_os(CHILD) {
        let temp = std::mem::ManuallyDrop::new(Temp(root.into()));
        let mut d = BOOK.create(files(&temp.paths("orig"))).unwrap();
        d.submit(tx("ok", "A", "B", 25), Normal).unwrap();
        let (_, Some(bytes)) = Command::Reserve(tx("maybe", "A", "B", 20))
            .apply(&mut d.day)
            .unwrap()
        else {
            panic!()
        };
        for replica in [&mut d.primary, &mut d.standby] {
            replica.write_all(&bytes).unwrap();
            replica.sync_all().unwrap();
        }
        process::exit(17); // No destructors or witness update for "maybe".
    }
    let t = Temp::new("exit");
    let status = process::Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::process_exit_after_commit_and_before_next_commit",
        ])
        .env(CHILD, &t.0)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(17));
    let paths = t.paths("orig");
    let initial = BOOK.initial().unwrap().1;
    assert!(BOOK.open(files(&paths), initial).is_err());
    let mut d = BOOK
        .failover(files(&t.paths("new")), &paths[2], initial)
        .unwrap();
    assert_eq!(d.day().unwrap().status("maybe"), None);
    assert_eq!(
        d.submit(tx("ok", "A", "B", 25), Normal).unwrap(),
        Settled { sequence: 1 }
    );
    assert_eq!(d.day().unwrap().journal().len(), 1);
    assert_eq!(d.reserve(tx("maybe", "A", "B", 20)).unwrap(), Held);
}

#[test]
fn offline_restore_requires_exact_backup_and_new_paths() {
    let t = Temp::new("restore");
    let backup = t.0.join("complete");
    let stale = t.0.join("old");
    let mut d = BOOK.create(files(&t.paths("orig"))).unwrap();
    d.backup(&stale).unwrap();
    d.submit(tx("large", "A", "B", 115), Urgent).unwrap();
    let mark = d.backup(&backup).unwrap();
    assert!(d.backup(&stale).is_err());
    drop(d);
    let mut restored = t.paths("restore");
    restored[0] = t.0.join("new-witness");
    let f = files(&restored);
    assert!(BOOK.restore_offline(f, &stale, mark).is_err());
    assert!(!f.witness.exists());
    let mut d = BOOK.restore_offline(f, &backup, mark).unwrap();
    assert_eq!(d.day().unwrap().status("large"), Some(Queued));
    d.submit(tx("credit", "B", "A", 15), Normal).unwrap();
    drop(d);
    assert!(BOOK.restore_offline(f, &backup, mark).is_err());
    let d = BOOK.open(f, mark).unwrap();
    assert_eq!(
        d.day().unwrap().status("large"),
        Some(Settled { sequence: 2 })
    );
}

#[test]
fn mismatched_opening_torn_witness_and_complete_rollback_fail_closed() {
    let t = Temp::new("bad");
    let paths = t.paths("orig");
    let f = files(&paths);
    let mut d = BOOK.create(f).unwrap();
    let before = d.checkpoint().unwrap();
    let empty = paths.each_ref().map(|p| fs::read(p).unwrap());
    d.submit(tx("a", "A", "B", 10), Normal).unwrap();
    let head = d.checkpoint().unwrap();
    drop(d);
    for bad in [
        Book {
            id: "other",
            ..BOOK
        },
        Book { limit: 11, ..BOOK },
        Book {
            opening: &[("A", usd(101)), ("B", usd(50)), ("C", usd(100))],
            ..BOOK
        },
    ] {
        assert!(bad.open(f, head).is_err());
    }
    let witness = fs::read(f.witness).unwrap();
    fs::write(f.witness, &witness[..witness.len() - 1]).unwrap();
    assert!(BOOK.open(f, before).is_err());
    assert!(
        BOOK.failover(files(&t.paths("new")), f.primary, before)
            .is_err()
    );
    for (p, b) in paths.iter().zip(empty) {
        fs::write(p, b).unwrap();
    }
    assert!(matches!(BOOK.open(f, head), Err(Error::CheckpointMismatch)));
}

#[test]
fn matching_corruption_on_both_replicas_is_detected_by_witness() {
    let t = Temp::new("corruption");
    let paths = t.paths("orig");
    let f = files(&paths);
    let mut d = BOOK.create(f).unwrap();
    d.submit(tx("p", "A", "B", 15), Normal).unwrap();
    let mark = d.checkpoint().unwrap();
    drop(d);
    let mut data = fs::read(f.primary).unwrap();
    // Still a valid command but a different amount.
    *data.last_mut().unwrap() ^= 1;
    for path in [f.primary, f.standby] {
        fs::write(path, &data).unwrap();
    }
    assert!(BOOK.open(f, mark).is_err());
    assert!(
        BOOK.failover(files(&t.paths("replacement")), f.standby, mark)
            .is_err()
    );
    let mut restored = t.paths("restore");
    restored[0] = t.0.join("offline");
    assert!(matches!(
        BOOK.restore_offline(files(&restored), f.primary, mark),
        Err(Error::CheckpointMismatch)
    ));
    assert!(!restored[0].exists());
}

#[test]
fn backup_does_not_disturb_writer_or_replay_after_capacity() {
    let t = Temp::new("capacity");
    let paths = t.paths("orig");
    let f = files(&paths);
    let kzt = |n| Money::from_minor(Currency::Kzt, n);
    let book = Book {
        id: "kzt",
        opening: &[("A", kzt(u64::MAX)), ("B", kzt(0))],
        limit: 1,
    };
    let mut d = book.create(f).unwrap();
    let id = "Z".repeat(64);
    let transfer = Transfer {
        amount: kzt(u64::MAX),
        ..tx(&id, "A", "B", 1)
    };
    d.reserve(transfer.clone()).unwrap();
    let backup = t.0.join("backup");
    let mark = d.backup(&backup).unwrap();
    assert!(d.backup(&backup).is_err());
    d.confirm(&id).unwrap();
    d.close().unwrap();
    drop(d);
    let mut d = book.open(f, mark).unwrap();
    assert_eq!(d.reserve(transfer).unwrap(), Settled { sequence: 1 });
    assert_eq!(d.checkpoint().unwrap().commands, 3);
    assert_eq!(d.day().unwrap().balance("B").unwrap().booked, kzt(u64::MAX));
}
