//! A local recovery drill. The caller supplies a fresh private directory.
use shanraq_core::{Currency, Money};
use shanraq_ledger::Transfer;
use shanraq_recovery::{Book, Files, MirroredDay};
use shanraq_rtgs::{Priority::Urgent, Status};
use std::{env, error::Error, fs, path::PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn record(event: &str, writer: &MirroredDay) -> Result<()> {
    let day = writer.day()?;
    let state = day.reconcile(day.journal())?;
    let a = state.accounts["A"].closing.minor_units();
    let b = state.accounts["B"].closing.minor_units();
    assert_eq!(a + b, 150_000);
    println!(
        "{event},USD {}.{:02},USD {}.{:02},{},{},{},{}",
        a / 100,
        a % 100,
        b / 100,
        b % 100,
        state.held,
        state.queued,
        state.settled,
        writer.checkpoint()?.commands
    );
    Ok(())
}

fn main() -> Result<()> {
    let dir = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("supply an existing private directory")?,
    );
    let usd = |n| Money::from_minor(Currency::Usd, n);
    let book = Book {
        id: "DR-001",
        opening: &[("A", usd(100_000)), ("B", usd(50_000))],
        limit: 2,
    };
    let old = Files {
        witness: &dir.join("witness"),
        primary: &dir.join("primary"),
        standby: &dir.join("standby"),
    };
    let mut writer = book.create(old)?;
    let payment = Transfer {
        id: "PAY-17".into(),
        from: "A".into(),
        to: "B".into(),
        amount: usd(70_000),
    };
    writer.reserve(Transfer {
        id: "HOLD-1".into(),
        amount: usd(40_000),
        ..payment.clone()
    })?;
    assert_eq!(writer.submit(payment.clone(), Urgent)?, Status::Queued);
    println!("event,bank_a,bank_b,held,queued,settled,commands");
    record("Before interruption", &writer)?;
    let anchor = writer.checkpoint()?;
    drop(writer);
    // Keep the original file for investigation. Only the standby is read.
    fs::rename(old.primary, dir.join("primary.offline"))?;
    let new = Files {
        witness: old.witness,
        primary: &dir.join("replacement"),
        standby: &dir.join("mirror"),
    };
    let mut writer = book.failover(new, old.standby, anchor)?;
    assert_eq!(writer.checkpoint()?, anchor);
    record("Standby verified", &writer)?;
    writer.cancel("HOLD-1")?;
    assert_eq!(
        writer.day()?.status("PAY-17"),
        Some(Status::Settled { sequence: 1 })
    );
    record("Hold released", &writer)?;
    assert_eq!(
        writer.submit(payment, Urgent)?,
        Status::Settled { sequence: 1 }
    );
    record("Retry recognized", &writer)?;
    let report = writer.close()?;
    let snapshot = dir.join("snapshot");
    let latest = writer.backup(&snapshot)?;
    drop(writer);
    let restored = Files {
        witness: &dir.join("offline.witness"),
        primary: &dir.join("offline.primary"),
        standby: &dir.join("offline.standby"),
    };
    let mut drill = book.restore_offline(restored, &snapshot, latest)?;
    assert!(drill.day()?.is_closed());
    assert_eq!(drill.close()?, report);
    assert_eq!(drill.checkpoint()?, latest);
    record("Closed day restored", &drill)
}
