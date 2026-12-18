//! Local recovery drill. Use a fresh directory on a private volume.
//! Timers include file verification, building Day, prepare and tail votes.
use shanraq_core::{Currency::Usd, Money};
use shanraq_ledger::Transfer;
use shanraq_recovery::{
    Book, Command, MAX_GROUP,
    consensus::{BatchTransport, Coordinator, Frames, Replies, Reply, Request, Transport, Voter},
};
use shanraq_rtgs::Priority;
use std::{env, error::Error, fs, path::PathBuf, time::Instant};

struct Links {
    nodes: Vec<Voter>,
    exchanges: usize,
}
impl Transport for Links {
    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        self.exchanges += 1;
        self.nodes[id as usize].handle(request).expect("voter I/O")
    }
}
impl BatchTransport for Links {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        std::array::from_fn(|i| {
            self.nodes[i]
                .handle_batch(frames[i].as_ref()?, payload)
                .expect("batch I/O")
        })
    }
}
fn pay(n: usize) -> Command<'static> {
    Command::Submit(
        Transfer {
            id: format!("p{n}"),
            from: "A".into(),
            to: "B".into(),
            amount: Money::from_minor(Usd, 1),
        },
        Priority::Normal,
    )
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let dir = PathBuf::from(args.next().ok_or("expected a new directory path")?);
    let count: usize = args.next().ok_or("expected a prefix size")?.parse()?;
    let tail: usize = args.next().ok_or("expected a suffix size")?.parse()?;
    let repeats: u64 = args.next().unwrap_or_else(|| "3".into()).parse()?;
    let baseline = match args.next().as_deref() {
        None => false,
        Some("--baseline") => true,
        _ => return Err("expected --baseline".into()),
    };
    if !(1..=100_000).contains(&count)
        || tail > MAX_GROUP
        || !(1..=10).contains(&repeats)
        || args.next().is_some()
    {
        return Err("expected 1..100000 prefix, 0..128 tail, 1..10 repeats".into());
    }
    fs::create_dir(&dir)?;
    let total = count + tail;
    let opening = [
        ("A", Money::from_minor(Usd, total as u64)),
        ("B", Money::from_minor(Usd, 0)),
    ];
    let book = Book {
        id: "snapshot-drill",
        opening: &opening,
        limit: total,
    };
    let path = dir.join("day.snapshot");
    let log = |i: u8| dir.join(format!("{i}.journal"));
    let mut links = Links {
        nodes: (0..3)
            .map(|i| Voter::create(book, i, &log(i)))
            .collect::<Result<_, _>>()?,
        exchanges: 0,
    };
    let mut leader = Coordinator::campaign(book, 1, &mut links)?;
    for start in (0..count).step_by(MAX_GROUP) {
        let batch: Vec<_> = (start..(start + MAX_GROUP).min(count)).map(pay).collect();
        for result in leader.submit_batch(&mut links, &batch)? {
            result?;
        }
    }
    let started = Instant::now();
    let anchor = leader.snapshot(&mut links, &path)?;
    let save = started.elapsed().as_micros();
    if tail > 0 {
        for result in
            leader.submit_batch(&mut links, &(count..total).map(pay).collect::<Vec<_>>())?
        {
            result?;
        }
    }
    let expected = leader.day().reconcile(leader.day().journal())?;
    assert_eq!(expected.settled, total);
    drop(leader);
    println!("prefix,tail,mode,ballot,bytes,save_us,reopen_us,campaign_us,peer_exchanges,settled");
    for ballot in 2..=1 + repeats + u64::from(baseline) {
        let full = ballot > 1 + repeats;
        let reopen = if ballot == 2 {
            links.nodes.clear();
            let start = Instant::now();
            for i in 0..3 {
                links.nodes.push(Voter::open(book, i, &log(i))?);
            }
            start.elapsed().as_micros()
        } else {
            0
        };
        links.exchanges = 0;
        let started = Instant::now();
        let recovered = if full {
            Coordinator::campaign(book, ballot, &mut links)?
        } else {
            Coordinator::campaign_from_snapshot(book, ballot, &mut links, &path, anchor)?
        };
        let elapsed = started.elapsed().as_micros();
        assert_eq!(recovered.decided(), total as u64);
        assert_eq!(
            links.exchanges,
            if full { 3 + 6 * total } else { 6 + 6 * tail }
        );
        let day = recovered.day();
        assert_eq!(day.reconcile(day.journal())?, expected);
        for (i, e) in day.journal().iter().enumerate() {
            assert_eq!(e.transfer.id, format!("p{i}"));
        }
        let mode = if full {
            "full"
        } else if ballot == 2 {
            "reopened"
        } else {
            "live"
        };
        println!(
            "{count},{tail},{mode},{ballot},{},{save},{reopen},{elapsed},{},{}",
            fs::metadata(&path)?.len(),
            links.exchanges,
            day.journal().len()
        );
    }
    Ok(())
}
