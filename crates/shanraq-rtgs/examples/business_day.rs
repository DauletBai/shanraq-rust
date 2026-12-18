//! Reproducible synthetic day used by the website. All amounts are whole USD.
use shanraq_core::{Currency::Usd, Money};
use shanraq_ledger::Transfer;
use shanraq_rtgs::{Day, Error, Priority::*, Status};

fn usd(whole: u64) -> Money {
    Money::from_minor(Usd, whole * 100)
}
fn transfer(id: &str, from: &str, to: &str, whole: u64) -> Transfer {
    Transfer {
        id: id.into(),
        from: from.into(),
        to: to.into(),
        amount: usd(whole),
    }
}

fn record(day: &Day, event: &str) -> Result<(), Error> {
    let r = day.reconcile(day.journal())?;
    let [a, b, c] = ["A", "B", "C"].map(|id| r.accounts[id].closing);
    assert_eq!(a.checked_add(b).unwrap().checked_add(c).unwrap(), usd(1000));
    println!(
        "{event},{a},{b},{c},{},{},{}",
        r.queued, r.settled, r.expired
    );
    Ok(())
}

fn main() -> Result<(), Error> {
    let mut day = Day::new(&[("A", usd(100)), ("B", usd(500)), ("C", usd(400))], 5)?;
    println!("event,bank_a,bank_b,bank_c,queued,settled,expired");
    record(&day, "Opening balances")?;
    day.submit(transfer("N1", "A", "B", 300), Normal)?;
    day.submit(transfer("U1", "A", "C", 150), Urgent)?;
    assert_eq!(day.queue("A").unwrap().next().unwrap().1.id, "U1");
    record(&day, "Two payments waiting")?;
    day.submit(transfer("C1", "C", "A", 200), Normal)?;
    assert_eq!(day.status("U1"), Some(Status::Settled { sequence: 2 }));
    assert_eq!(day.status("N1"), Some(Status::Queued));
    record(&day, "Urgent payment settles")?;
    day.submit(transfer("B1", "B", "A", 150), Normal)?;
    assert_eq!(day.status("N1"), Some(Status::Settled { sequence: 4 }));
    record(&day, "Normal payment settles")?;
    day.submit(transfer("N2", "A", "C", 50), Normal)?;
    record(&day, "One unfunded payment")?;
    let report = day.close()?;
    assert_eq!((report.settled, report.expired, report.queued), (4, 1, 0));
    assert_eq!(report.accounts["A"].debits, 45_000);
    assert_eq!(day.status("N2"), Some(Status::Expired));
    record(&day, "Day closed and reconciled")
}
