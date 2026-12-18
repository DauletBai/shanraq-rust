//! Reopen a fresh local journal and retry a synthetic fee.
use shanraq_core::{Currency::Usd, Money, Rounding};
use shanraq_journal::FileLedger;
use shanraq_ledger::{Outcome, Transfer};
use std::{env, error::Error, num::NonZeroU64, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(env::args_os().nth(1).ok_or("supply a new file path")?);
    let balance = Money::from_decimal(Usd, "100.00")?;
    let opening = [
        ("participant", balance),
        ("fees", Money::from_minor(Usd, 0)),
    ];
    let fee = balance.checked_ratio(125, NonZeroU64::new(10_000).unwrap(), Rounding::HalfEven)?;
    let instruction = Transfer {
        id: "FEE-01".into(),
        from: "participant".into(),
        to: "fees".into(),
        amount: fee,
    };
    let mut db = FileLedger::create(&path, &opening, 10)?;
    let Outcome::Settled(entry) = db.settle(instruction.clone())? else {
        return Err("expected a new posting".into());
    };
    println!("{entry}");
    let anchor = db.checkpoint()?;
    drop(db);

    let mut db = FileLedger::recover(&path, &opening, 10, Some(anchor))?;
    let Outcome::Replayed(entry) = db.settle(instruction)? else {
        return Err("expected a retry".into());
    };
    assert_eq!(entry.from_after, Money::from_decimal(Usd, "98.75")?);
    assert_eq!(entry.to_after, fee);
    assert_eq!(db.checkpoint()?, anchor);
    println!(
        "Reopened and replayed FEE-01. Journal entries: {}",
        anchor.entries
    );
    Ok(())
}
