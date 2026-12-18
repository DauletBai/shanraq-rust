//! Single-writer, closed-loop replication benchmark. Launch with benchmarks/cluster.py.
use super::*;
use shanraq_recovery::consensus::{
    BatchTransport, Coordinator, Frames, Replies, Reply, Request, Transport,
};

pub(super) const BOOK: Book<'static> = Book {
    id: "cluster-benchmark",
    limit: 2048,
    ..super::BOOK
};

struct Links<T> {
    net: T,
    isolated: Option<u8>,
    replies: [usize; 3],
}
impl<T> Links<T> {
    fn track(&mut self, replies: Replies) -> Replies {
        for (n, reply) in self.replies.iter_mut().zip(&replies) {
            *n += usize::from(reply.is_some());
        }
        replies
    }
    fn filter(&self, mut frames: Frames) -> Frames {
        if let Some(id) = self.isolated {
            frames[id as usize] = None;
        }
        frames
    }
}
impl<T: BatchTransport> BatchTransport for Links<T> {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        let replies = self.net.broadcast_batch(self.filter(frames), payload);
        self.track(replies)
    }
}
impl<T: Transport> Transport for Links<T> {
    fn broadcast(&mut self, frames: Frames) -> Replies {
        let replies = self.net.broadcast(self.filter(frames));
        self.track(replies)
    }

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

fn instruction(n: u64) -> Command<'static> {
    Command::Submit(
        Transfer {
            id: format!("payment-{n}"),
            from: "A".into(),
            to: "B".into(),
            amount: usd(1),
        },
        Priority::Normal,
    )
}
fn payments(
    leader: &mut Coordinator,
    links: &mut Links<impl BatchTransport>,
    first: u64,
    width: u64,
) -> Result<()> {
    if width == 1 {
        let receipt = leader.submit(links, instruction(first))??;
        assert!(
            matches!(receipt,Outcome::Payment(Status::Settled{sequence}) if sequence==first as usize)
        );
    } else {
        let group: Vec<_> = (first..first + width).map(instruction).collect();
        let results = leader.submit_batch(links, &group)?;
        assert_eq!(results.len(), width as usize);
        for (i, receipt) in results.into_iter().enumerate() {
            assert!(
                matches!(receipt?,Outcome::Payment(Status::Settled{sequence}) if sequence==first as usize+i)
            );
        }
    }
    Ok(())
}

pub(super) fn run(net: Network, mode: &str, warmup: u64, count: u64) -> Result<()> {
    match mode {
        "fresh" => measure(net, warmup, count, 1),
        "reuse" => measure(net.with_reuse(), warmup, count, 1),
        "serial-32" => measure(net.with_reuse(), warmup, count, 32),
        "parallel-1" => measure(net.with_reuse().into_parallel()?, warmup, count, 1),
        "parallel-8" => measure(net.with_reuse().into_parallel()?, warmup, count, 8),
        "parallel-32" => measure(net.with_reuse().into_parallel()?, warmup, count, 32),
        _ => Err("unknown transport".into()),
    }
}

fn measure(net: impl BatchTransport, warmup: u64, count: u64, width: u64) -> Result<()> {
    assert_eq!(warmup % width + count % width, 0);
    assert!(count > 0 && count <= 1024 && warmup <= 512);
    let mut links = Links {
        net,
        isolated: None,
        replies: [0; 3],
    };
    let begin = Instant::now();
    let mut leader = Coordinator::campaign(BOOK, 4, &mut links)?;
    let campaign = begin.elapsed().as_nanos();
    for n in (1..=warmup).step_by(width as usize) {
        payments(&mut leader, &mut links, n, width)?;
    }
    links.replies = [0; 3];
    let mut samples = Vec::with_capacity(count as usize);
    let begin = Instant::now();
    let total = warmup + count;
    for n in (warmup + 1..=total).step_by(width as usize) {
        let start = Instant::now();
        payments(&mut leader, &mut links, n, width)?;
        samples.push(start.elapsed().as_nanos());
    }
    let elapsed = begin.elapsed().as_nanos();
    assert_eq!(links.replies, [(count / width) as usize; 3]);

    // Simulate link loss only after the measured workload. The target must
    // regain its vote before a different link can be removed.
    links.isolated = Some(2);
    let gap = 16;
    for n in total + 1..=total + gap {
        payments(&mut leader, &mut links, n, 1)?;
    }
    links.isolated = None;
    let start = Instant::now();
    assert_eq!(leader.catch_up(&mut links, 2)?, gap);
    let repair = start.elapsed().as_nanos();
    links.isolated = Some(0);
    let last = total + gap + 1;
    payments(&mut leader, &mut links, last, 1)?;
    payments(&mut leader, &mut links, last, 1)?;
    let day = leader.day();
    let report = day.reconcile(day.journal())?;
    assert_eq!(day.journal().len(), last as usize);
    assert_eq!(report.accounts["A"].closing, usd(10000 - last));
    assert_eq!(report.accounts["B"].closing, usd(5000 + last));
    println!("[{campaign},{elapsed},{repair},{samples:?}]");
    Ok(())
}
