//! Verify a sandbox export with the separately pinned public key.
use shanraq_security::audit::{Cursor, Report};
use std::{env, error::Error, fs::File, io::Read};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let usage = "usage: verify REPORT.json PUBLIC_KEY_JSON [LAST_CURSOR_JSON]";
    let path = args.next().ok_or(usage)?;
    let key: [u8; 32] = serde_json::from_str(&args.next().ok_or(usage)?)?;
    let anchor: Cursor = match args.next() {
        Some(json) => serde_json::from_str(&json)?,
        None => Cursor::default(),
    };
    if args.next().is_some() {
        return Err(usage.into());
    }
    let mut bytes = Vec::new();
    const LIMIT: u64 = 1024 * 1024;
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err("oversized report".into());
    }
    let report: Report = serde_json::from_slice(&bytes)?;
    if !report.verify(&key, Some(anchor)) || report.head.sequence <= anchor.sequence {
        return Err("invalid signature, stale report or missing history".into());
    }
    println!("{}", serde_json::to_string(&report.head)?);
    Ok(())
}
