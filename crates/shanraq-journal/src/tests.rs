use super::*;
use std::{env, fs, path::PathBuf, process};

const OPENING: [(&str, Money); 2] = [("A", usd(100)), ("B", usd(10))];
const fn usd(n: u64) -> Money {
    Money::from_minor(Currency::Usd, n)
}

struct Temp(PathBuf);
impl Temp {
    fn new(test: &str) -> Self {
        let dir = env::temp_dir().join(format!("shanraq-test-{}-{test}", process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir.join("journal"))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir(self.0.parent().unwrap());
    }
}
fn payment(id: &str, n: u64) -> Transfer {
    Transfer {
        id: id.to_string(),
        from: "A".into(),
        to: "B".into(),
        amount: usd(n),
    }
}

#[test]
fn restart_after_unacknowledged_commit() {
    const CHILD: &str = "SHANRAQ_TEST_WRITER";
    if let Some(path) = env::var_os(CHILD) {
        let mut ledger = FileLedger::create(Path::new(&path), &OPENING, 2).unwrap();
        ledger.settle(payment("one", 25)).unwrap();
        ledger.settle(payment("two", 10)).unwrap();
        // Simulate exit before a client receives its receipt. No destructors.
        process::exit(17);
    }
    let Temp(ref path) = Temp::new("restart");
    let status = process::Command::new(env::current_exe().unwrap())
        .args(["--exact", "tests::restart_after_unacknowledged_commit"])
        .env(CHILD, path)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(17));
    let before = fs::read(path).unwrap();
    let mut db = FileLedger::open(path, &[OPENING[1], OPENING[0]], 2).unwrap();
    let Ok(Outcome::Replayed(original)) = db.settle(payment("one", 25)) else {
        panic!("lost retry")
    };
    assert_eq!(original.sequence, 1);
    assert_eq!(original.from_after, usd(75));
    assert!(matches!(
        db.settle(payment("one", 26)),
        Err(Error::Ledger(LedgerError::IdConflict))
    ));
    assert!(matches!(
        db.settle(payment("new", 1)),
        Err(Error::Ledger(LedgerError::JournalFull))
    ));
    let ledger = db.ledger().unwrap();
    assert_eq!(ledger.balance("A"), Some(usd(65)));
    assert_eq!(ledger.balance("B"), Some(usd(45)));
    assert_eq!(ledger.journal().len(), 2);
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn single_writer_and_no_writes_on_rejection() {
    let Temp(ref path) = Temp::new("exclusive");
    let mut db = FileLedger::create(path, &OPENING, 5).unwrap();
    assert!(FileLedger::open(path, &OPENING, 5).is_err());
    assert!(FileLedger::create(path, &OPENING, 5).is_err());
    let before = fs::read(path).unwrap();
    assert!(matches!(
        db.settle(payment("p", 101)),
        Err(Error::Ledger(LedgerError::InsufficientFunds))
    ));
    assert_eq!(before, fs::read(path).unwrap());
    db.settle(payment("p", 50)).unwrap();
    drop(db);
    let mut db = FileLedger::open(path, &OPENING, 5).unwrap();
    db.settle(payment("q", 25)).unwrap();
    drop(db);
    let db = FileLedger::open(path, &OPENING, 5).unwrap();
    assert_eq!(db.ledger().unwrap().balance("A"), Some(usd(25)));
}

#[test]
fn corrupt_or_incomplete_data_never_repaired_silently() {
    let Temp(ref path) = Temp::new("corrupt");
    let mut db = FileLedger::create(path, &OPENING, 5).unwrap();
    db.settle(payment("one", 5)).unwrap();
    db.settle(payment("two", 6)).unwrap();
    drop(db);
    let data = fs::read(path).unwrap();
    assert!(matches!(
        FileLedger::open(path, &[("A", usd(101)), OPENING[1]], 5),
        Err(Error::InvalidData)
    ));
    let mut changed = data.clone();
    changed[32 + PAYLOAD - 1] ^= 1;
    let mut swapped = data.clone();
    swapped[32..32 + RECORD].copy_from_slice(&data[32 + RECORD..]);
    swapped[32 + RECORD..].copy_from_slice(&data[32..32 + RECORD]);
    for malformed in [
        &data[..0],
        &data[..31],
        &data[..data.len() - 1],
        &changed,
        &swapped,
    ] {
        fs::write(path, malformed).unwrap();
        assert!(matches!(
            FileLedger::open(path, &OPENING, 5),
            Err(Error::InvalidData)
        ));
        assert_eq!(fs::read(path).unwrap(), malformed);
    }
}

#[test]
fn write_failure_blocks_reads_and_writes_until_reopened() {
    let Temp(ref path) = Temp::new("io");
    let mut db = FileLedger::create(path, &OPENING, 5).unwrap();
    db.file = File::open(path).unwrap(); // Inject a read-only descriptor.
    assert!(matches!(db.settle(payment("p", 10)), Err(Error::Io(_))));
    assert!(matches!(db.ledger(), Err(Error::RecoveryRequired)));
    assert!(matches!(
        db.settle(payment("q", 10)),
        Err(Error::RecoveryRequired)
    ));
    drop(db);
    let db = FileLedger::open(path, &OPENING, 5).unwrap();
    assert_eq!(db.ledger().unwrap().balance("A"), Some(usd(100)));
    assert!(db.ledger().unwrap().journal().is_empty());
}

#[test]
fn trusted_checkpoint_detects_missing_or_changed_prefix() {
    let Temp(ref path) = Temp::new("checkpoint");
    let mut db = FileLedger::create(path, &OPENING, 5).unwrap();
    db.settle(payment("one", 10)).unwrap();
    let first = db.checkpoint().unwrap();
    db.settle(payment("two", 20)).unwrap();
    let second = db.checkpoint().unwrap();
    drop(db);
    let recover = |anchor| FileLedger::recover(path, &OPENING, 5, Some(anchor));
    assert_eq!(recover(first).unwrap().checkpoint().unwrap(), second);
    let mut wrong = first;
    wrong.digest[0] ^= 1;
    assert!(matches!(recover(wrong), Err(Error::InvalidData)));
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len((32 + RECORD) as u64)
        .unwrap();
    assert!(matches!(recover(second), Err(Error::InvalidData)));
    assert_eq!(recover(first).unwrap().checkpoint().unwrap(), first);
}
