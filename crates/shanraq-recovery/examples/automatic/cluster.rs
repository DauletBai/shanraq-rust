//! Single-writer, closed-loop replication benchmark. Launch with benchmarks/cluster.py.
use super::*;
use shanraq_recovery::consensus::{Coordinator, Reply, Request, Transport};

pub(super) const BOOK: Book<'static> = Book {
    id: "cluster-benchmark",
    limit: 2048,
    ..super::BOOK
};

struct Links {
    net: Network,
    isolated: Option<u8>,
    replies: [usize; 3],
}
impl Transport for Links {
    fn exchange(&mut self, id: u8, req: &Request) -> Option<Reply> {
        if Some(id) == self.isolated {
            return None;
        }
        let reply = self
            .net
            .exchange(id, req)
            .expect("unexpected network failure");
        self.replies[usize::from(id)] += 1;
        Some(reply)
    }
}

fn payment(leader: &mut Coordinator, links: &mut Links, n: u64) -> Result<()> {
    let cmd = Command::Submit(
        Transfer {
            id: format!("payment-{n}"),
            from: "A".into(),
            to: "B".into(),
            amount: usd(1),
        },
        Priority::Normal,
    );
    let receipt = leader.submit(links, cmd)??;
    assert!(
        matches!(receipt,Outcome::Payment(Status::Settled{sequence}) if sequence == n as usize)
    );
    Ok(())
}

pub(super) fn run(net: Network, mode: &str, warmup: u64, count: u64) -> Result<()> {
    let net = match mode {
        "fresh" => net,
        "reuse" => net.with_reuse(),
        _ => return Err("unknown transport".into()),
    };
    assert!(count > 0 && count <= 1024 && warmup <= 512);
    let mut links = Links {
        net,
        isolated: None,
        replies: [0; 3],
    };
    let begin = Instant::now();
    let mut leader = Coordinator::campaign(BOOK, 4, &mut links)?;
    let campaign = begin.elapsed().as_nanos();
    for n in 1..=warmup {
        payment(&mut leader, &mut links, n)?;
    }
    links.replies = [0; 3];
    let mut samples = Vec::with_capacity(count as usize);
    let begin = Instant::now();
    let total = warmup + count;
    for n in warmup + 1..=total {
        let start = Instant::now();
        payment(&mut leader, &mut links, n)?;
        samples.push(start.elapsed().as_nanos());
    }
    let elapsed = begin.elapsed().as_nanos();
    assert_eq!(links.replies, [count as usize; 3]);

    // Simulate link loss only after the measured workload. The target must
    // regain its vote before a different link can be removed.
    links.isolated = Some(2);
    let gap = 16;
    for n in total + 1..=total + gap {
        payment(&mut leader, &mut links, n)?;
    }
    links.isolated = None;
    let start = Instant::now();
    assert_eq!(leader.catch_up(&mut links, 2)?, gap);
    let repair = start.elapsed().as_nanos();
    links.isolated = Some(0);
    let last = total + gap + 1;
    payment(&mut leader, &mut links, last)?;
    payment(&mut leader, &mut links, last)?;
    let day = leader.day();
    let report = day.reconcile(day.journal())?;
    assert_eq!(day.journal().len(), last as usize);
    assert_eq!(report.accounts["A"].closing, usd(10000 - last));
    assert_eq!(report.accounts["B"].closing, usd(5000 + last));
    println!("[{campaign},{elapsed},{repair},{samples:?}]");
    Ok(())
}
