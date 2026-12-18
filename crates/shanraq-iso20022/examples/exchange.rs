//! Emit reports for offline validation. No HTTP listener or external bank.
use shanraq_core::{Currency::Kzt, Money};
use shanraq_iso20022::Engine;
use shanraq_security::{Grant, Role, Service};
use std::{env, error::Error, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("supply a new output directory")?,
    );
    fs::create_dir(&dir)?;
    // Fixed local test credential, never used in the HTTP sandbox.
    let token = "a".repeat(64);
    let grant = Grant::new(
        "fixture",
        Role::Operator {
            from: "A".into(),
            to: "B".into(),
        },
        &token,
    )?;
    let service = Service::new(
        &[
            ("A", Money::from_minor(Kzt, 100_000)),
            ("B", Money::from_minor(Kzt, 50_000)),
        ],
        8,
        vec![grant],
        16,
    )?;
    let mut engine = Engine::new(service, &[("SNAAKZK0", "A"), ("SNBBKZK0", "B")])?;
    let xml = include_str!("../fixtures/transfer.xml");
    for (name, doc) in [
        ("settled", xml.to_owned()),
        ("retry", xml.to_owned()),
        ("conflict", xml.replace("250.00", "251.00")),
        (
            "insufficient",
            xml.replace("-001", "-002").replace("250.00", "900.00"),
        ),
    ] {
        let report = engine.submit(Some(&token), doc.as_bytes())?;
        println!("{name}: {:?}", report.status);
        fs::write(dir.join(format!("{name}.xml")), report.xml)?;
    }
    Ok(())
}
