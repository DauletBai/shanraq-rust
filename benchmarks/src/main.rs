//! One checked, single-writer round. The parent collects independent process RSS.
use shanraq_core::{Currency, Money};
use shanraq_ledger::{Ledger, Outcome, Transfer};
use shanraq_recovery::{Book, Checkpoint, Files};
use shanraq_rtgs::{Day, Priority, Status};
use std::{env, error::Error, fs, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const fn usd(n: u64) -> Money {
    Money::from_minor(Currency::Usd, n)
}
const OPEN: [(&str, Money); 2] = [("A", usd(1_000_000)), ("B", usd(0))];
const HISTORY: usize = 128;
const BOOK: Book<'static> = Book {
    id: "bench-v1",
    opening: &OPEN,
    limit: HISTORY,
};

fn transfer(i: usize, from: &str, to: &str, n: u64) -> Transfer {
    Transfer {
        id: format!("T{i}"),
        from: from.into(),
        to: to.into(),
        amount: usd(n),
    }
}

fn check_day(day: &Day, n: usize, a: u64, b: u64) -> Result<()> {
    let report = day.reconcile(day.journal())?;
    assert_eq!((report.settled, report.held, report.queued), (n, 0, 0));
    assert_eq!(report.accounts["A"].closing, usd(a));
    assert_eq!(report.accounts["B"].closing, usd(b));
    Ok(())
}

fn seed(files: Files<'_>) -> Result<()> {
    let mut d = BOOK.create(files)?;
    for i in 0..HISTORY - 2 {
        assert_eq!(
            d.submit(transfer(i, "A", "B", 1), Priority::Normal)?,
            Status::Settled { sequence: i + 1 }
        );
    }
    assert_eq!(
        d.reserve(transfer(HISTORY - 2, "A", "B", 100))?,
        Status::Held
    );
    assert_eq!(
        d.submit(transfer(HISTORY - 1, "B", "A", 500), Priority::Urgent)?,
        Status::Queued
    );
    fs::write("anchor", d.checkpoint()?.digest)?;
    Ok(())
}

fn verify_recovery(d: &shanraq_recovery::MirroredDay, head: Checkpoint) -> Result<()> {
    let day = d.day()?;
    assert_eq!(d.checkpoint()?, head);
    assert_eq!(day.journal().len(), 126);
    assert_eq!(day.balance("A").unwrap().available, usd(999774));
    assert_eq!(day.balance("B").unwrap().booked, usd(126));
    assert_eq!(day.status("T126"), Some(Status::Held));
    assert_eq!(day.status("T127"), Some(Status::Queued));
    Ok(())
}

fn rank(sorted: &[u128], p: usize) -> u128 {
    sorted[(p * sorted.len()).div_ceil(100) - 1]
}

struct Round {
    warmup: usize,
    count: usize,
}

impl Round {
    fn run(&self, mut op: impl FnMut(usize) -> Result<()>) -> Result<Vec<u128>> {
        for i in 0..self.warmup {
            op(i)?;
        }
        let mut samples = Vec::with_capacity(self.count);
        let start = Instant::now();
        for i in self.warmup..self.warmup + self.count {
            let t = Instant::now();
            op(i)?;
            samples.push(t.elapsed().as_nanos());
        }
        let elapsed = start.elapsed().as_nanos();
        Ok(statistics(samples, elapsed))
    }
}

fn statistics(mut samples: Vec<u128>, elapsed: u128) -> Vec<u128> {
    let first = samples[0];
    samples.sort_unstable();
    vec![
        elapsed,
        first,
        rank(&samples, 50),
        rank(&samples, 95),
        rank(&samples, 99),
        *samples.last().unwrap(),
    ]
}

// Keep the payment count, file format, acknowledgement and verification
// identical at all caps. Include the full wait for a receipt, not sync time / cap.
fn group_round(files: Files<'_>, r: &Round, cap: usize) -> Result<Vec<u128>> {
    use shanraq_recovery::{Command, Outcome, Submission};
    use std::{sync::mpsc::sync_channel, time::Duration};
    let n = r.warmup + r.count;
    let book = Book { limit: n, ..BOOK };
    let mut d = book.create(files)?;
    let (sender, receiver) = sync_channel(cap);
    let mut samples = Vec::with_capacity(r.count);
    let mut pending = Vec::with_capacity(cap);
    let mut burst = |start: usize, end: usize, record: bool| -> Result<()> {
        for first in (start..end).step_by(cap) {
            for i in first..end.min(first + cap) {
                let t = Instant::now();
                let (msg, reply) =
                    Submission::new(Command::Submit(transfer(i, "A", "B", 1), Priority::Normal));
                sender.send(msg)?;
                pending.push((i, t, reply));
            }
            assert_eq!(
                d.commit_next(&receiver, cap, Duration::ZERO)?,
                pending.len()
            );
            for (i, t, reply) in pending.drain(..) {
                let Outcome::Payment(status) = reply.try_recv()?? else {
                    return Err("missing payment".into());
                };
                assert_eq!(status, Status::Settled { sequence: i + 1 });
                if record {
                    samples.push(t.elapsed().as_nanos());
                }
            }
        }
        Ok(())
    };
    burst(0, r.warmup, false)?;
    let start = Instant::now();
    burst(r.warmup, n, true)?;
    let elapsed = start.elapsed().as_nanos();
    assert_eq!(samples.len(), r.count);
    let mark = d.checkpoint()?;
    assert_eq!(mark.commands, n as u64);
    drop(d);
    let mut d = book.open(files, mark)?;
    check_day(d.day()?, n, 1_000_000 - n as u64, n as u64)?;
    for i in 0..n {
        assert_eq!(
            d.submit(transfer(i, "A", "B", 1), Priority::Normal)?,
            Status::Settled { sequence: i + 1 }
        );
    }
    assert_eq!(d.checkpoint()?, mark);
    Ok(statistics(samples, elapsed))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    let files = Files {
        witness: Path::new("witness"),
        primary: Path::new("primary"),
        standby: Path::new("standby"),
    };
    if args.len() == 2 && args[1] == "seed" {
        return seed(files);
    }
    if args.len() != 4 {
        return Err("expected workload, warmup and count".into());
    }
    let mode = args[1].as_str();
    let r = Round {
        warmup: args[2].parse()?,
        count: args[3].parse()?,
    };
    if r.count == 0 || r.warmup > 100_000 || r.count > 100_000 {
        return Err("invalid sample count".into());
    }
    let n = r.warmup + r.count;
    let a = 1_000_000 - n as u64;
    let b = n as u64;
    let stats = match mode {
        "ledger" => {
            let mut d = Ledger::with_entry_limit(n);
            for (id, v) in OPEN {
                d.open_account(id, v)?;
            }
            let stats = r.run(|i| {
                let Outcome::Settled(e) = d.settle(transfer(i, "A", "B", 1))? else {
                    return Err("unexpected replay".into());
                };
                assert_eq!(e.sequence, i + 1);
                Ok(())
            })?;
            assert_eq!(
                (d.journal().len(), d.balance("A"), d.balance("B")),
                (n, Some(usd(a)), Some(usd(b)))
            );
            for (i, entry) in d.journal().iter().enumerate() {
                assert_eq!(entry.from_after, usd(999999 - i as u64));
                assert_eq!(entry.to_after, usd(i as u64 + 1));
            }
            stats
        }
        "rtgs" => {
            let mut d = Day::new(&OPEN, n)?;
            let stats = r.run(|i| {
                assert_eq!(
                    d.submit(transfer(i, "A", "B", 1), Priority::Normal)?,
                    Status::Settled { sequence: i + 1 }
                );
                Ok(())
            })?;
            check_day(&d, n, a, b)?;
            stats
        }
        "queue" => {
            let mut d = Day::new(&OPEN, n * 2)?;
            let stats = r.run(|i| {
                assert_eq!(
                    d.submit(transfer(i * 2, "B", "A", 1), Priority::Urgent)?,
                    Status::Queued
                );
                assert_eq!(
                    d.submit(transfer(i * 2 + 1, "A", "B", 1), Priority::Normal)?,
                    Status::Settled {
                        sequence: i * 2 + 1
                    }
                );
                assert_eq!(d.journal().len(), i * 2 + 2);
                Ok(())
            })?;
            check_day(&d, 2 * n, 1_000_000, 0)?;
            stats
        }
        "retry" => {
            let mut d = Day::new(&OPEN, 1)?;
            d.submit(transfer(0, "A", "B", 1), Priority::Normal)?;
            let stats = r.run(|_| {
                assert_eq!(
                    d.submit(transfer(0, "A", "B", 1), Priority::Normal)?,
                    Status::Settled { sequence: 1 }
                );
                Ok(())
            })?;
            check_day(&d, 1, 999999, 1)?;
            stats
        }
        "group-1" | "group-8" | "group-32" | "group-128" => {
            group_round(files, &r, mode[6..].parse()?)?
        }
        "mirror" => {
            let book = Book { limit: n, ..BOOK };
            let mut d = book.create(files)?;
            let stats = r.run(|i| {
                assert_eq!(
                    d.submit(transfer(i, "A", "B", 1), Priority::Normal)?,
                    Status::Settled { sequence: i + 1 }
                );
                Ok(())
            })?;
            let head = d.checkpoint()?;
            assert_eq!(head.commands, n as u64);
            drop(d);
            let d = book.open(files, head)?;
            check_day(d.day()?, n, a, b)?;
            stats
        }
        "reopen" | "failover" => {
            if n > 500 {
                return Err("too many recovery attempts".into());
            }
            let head = Checkpoint {
                commands: HISTORY as u64,
                digest: fs::read("anchor")?
                    .try_into()
                    .map_err(|_| "invalid checkpoint")?,
            };
            r.run(|i| {
                let d = if mode == "reopen" {
                    BOOK.open(files, head)?
                } else {
                    let first = format!("new-{i}");
                    let second = format!("copy-{i}");
                    let next = Files {
                        witness: files.witness,
                        primary: Path::new(&first),
                        standby: Path::new(&second),
                    };
                    BOOK.failover(next, files.standby, head)?
                };
                verify_recovery(&d, head)
            })?
        }
        _ => return Err("unknown workload".into()),
    };
    // Emit only after the final state checks. A failed assertion invalidates the run.
    println!("{stats:?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_rank_includes_slow_tail() {
        let xs: Vec<_> = (1..=101).collect();
        assert_eq!([rank(&xs, 50), rank(&xs, 95), rank(&xs, 99)], [51, 96, 100]);
        assert_eq!(rank(&[12], 99), 12);
    }
    #[test]
    fn warmup_uses_disjoint_ids_and_is_not_counted() {
        let mut ids = vec![];
        Round {
            warmup: 3,
            count: 4,
        }
        .run(|i| {
            ids.push(i);
            Ok(())
        })
        .unwrap();
        assert_eq!(ids, (0..7).collect::<Vec<_>>());
    }
}
