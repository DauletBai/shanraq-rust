//! Produce a signed checkpoint, release the writer and verify the file read-only.
use shanraq_core::{Currency::Usd, Id, Money};
use shanraq_journal::FileLedger;
use shanraq_ledger::Transfer;
use shanraq_security::audit::{Attestation, Signer};
use std::{env, error::Error, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(env::args_os().nth(1).ok_or("supply a new file path")?);
    let book = Id::new("synthetic-usd")?;
    let opening = [
        ("A", Money::from_minor(Usd, 10000)),
        ("B", Money::from_minor(Usd, 0)),
    ];
    let (key, proof) = {
        let mut db = FileLedger::create(&path, &opening, 8)?;
        db.settle(Transfer {
            id: "FEE-1".into(),
            from: "A".into(),
            to: "B".into(),
            amount: Money::from_minor(Usd, 125),
        })?;
        let signer = Signer::generate()?;
        let proof = signer.attest(book, db.checkpoint()?);
        (signer.public_key(), serde_json::to_vec(&proof)?)
    };
    // The verifier needs a separately trusted key and opening balances.
    let statement: Attestation = serde_json::from_slice(&proof)?;
    let actual = FileLedger::inspect(&path, &opening, 8)?;
    if !statement.matches(&key, book, actual) {
        return Err("checkpoint mismatch".into());
    }
    println!("Verified {} posting in {}", actual.entries, book.as_str());
    Ok(())
}
