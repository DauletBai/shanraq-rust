//! Record two alternative outcomes from the same synthetic reservation.
use shanraq_core::{Currency::Kzt, Money};
use shanraq_ledger::Transfer;
use shanraq_payments::{Engine, Status};
use std::error::Error;

fn record(engine: &Engine, id: &str) {
    let a = engine.balance("SNAAKZK0").unwrap();
    let b = engine.balance("SNBBKZK0").unwrap();
    let status = match engine.status(id).unwrap() {
        Status::Reserved => "Reserved",
        Status::Settled { .. } => "Settled",
        Status::Cancelled => "Cancelled",
    };
    assert_eq!(
        a.booked.checked_add(b.booked).unwrap(),
        Money::from_minor(Kzt, 150_000)
    );
    assert_eq!(a.available.checked_add(a.reserved).unwrap(), a.booked);
    assert_eq!(a.reserved, b.incoming);
    println!(
        "{status},{},{},{},{},{}",
        a.booked,
        a.reserved,
        a.available,
        b.booked,
        engine.journal().len()
    );
}

fn main() -> Result<(), Box<dyn Error>> {
    let p = shanraq_iso20022::parse(include_bytes!("../fixtures/transfer.xml"))?;
    let opening = [
        ("SNAAKZK0", Money::from_minor(Kzt, 100_000)),
        ("SNBBKZK0", Money::from_minor(Kzt, 50_000)),
    ];
    let mut engine = Engine::new(&opening, 1)?;
    let t = Transfer {
        id: p.transaction,
        from: p.debtor,
        to: p.creditor,
        amount: p.amount,
    };
    let id = &t.id;
    assert_eq!(engine.reserve(t.clone())?, Status::Reserved);
    assert_eq!(engine.reserve(t.clone())?, Status::Reserved);
    println!("status,booked_a,reserved_a,available_a,booked_b,postings");
    record(&engine, id);
    let mut alternate = Engine::rebuild(&opening, 1, engine.events())?;
    for _ in 0..2 {
        assert_eq!(engine.settle(id)?, Status::Settled { sequence: 1 });
        assert_eq!(alternate.cancel(id)?, Status::Cancelled);
    }
    record(&engine, id);
    record(&alternate, id);
    Ok(())
}
