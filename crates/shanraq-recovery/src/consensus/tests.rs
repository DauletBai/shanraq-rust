use super::*;
use shanraq_core::Currency::Usd;
use std::{env, fs, path::PathBuf, process};

const fn usd(n: u64) -> Money {
    Money::from_minor(Usd, n)
}
const BOOK: Book<'static> = Book {
    id: "voting-day",
    opening: &[("A", usd(100)), ("B", usd(100))],
    limit: 20,
};
fn pay(id: &str, n: u64) -> Command<'static> {
    Command::Submit(
        Transfer {
            id: id.into(),
            from: "A".into(),
            to: "B".into(),
            amount: usd(n),
        },
        Priority::Normal,
    )
}

struct Cluster {
    nodes: Vec<Voter>,
    dir: PathBuf,
    online: u8,
    replies: u8,
}
impl Cluster {
    fn new(label: &str) -> Self {
        let dir = env::temp_dir().join(format!("shanraq-votes-{}-{label}", process::id()));
        fs::create_dir(&dir).unwrap();
        let nodes = (0..3)
            .map(|i| Voter::create(BOOK, i, &dir.join(i.to_string())).unwrap())
            .collect();
        Self {
            nodes,
            dir,
            online: 7,
            replies: 7,
        }
    }
    fn restart(&mut self) {
        self.nodes.clear();
        for i in 0..3 {
            self.nodes
                .push(Voter::open(BOOK, i, &self.dir.join(i.to_string())).unwrap());
        }
    }
}
impl Drop for Cluster {
    fn drop(&mut self) {
        self.nodes.clear();
        let _ = fs::remove_dir_all(&self.dir);
    }
}
impl Transport for Cluster {
    fn exchange(&mut self, id: u8, req: &Request) -> Option<Reply> {
        if self.online & (1 << id) == 0 {
            return None;
        }
        let reply = self.nodes[id as usize].handle(req).unwrap();
        if self.replies & (1 << id) == 0 {
            return None;
        }
        reply
    }
}
#[test]
fn lost_acknowledgements_restart_and_rotating_majorities() {
    let mut net = Cluster::new("restart");
    net.online = 3;
    let mut first = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    net.replies = 1;
    assert!(matches!(
        first.submit(&mut net, pay("p", 60)),
        Err(Fault::UnknownOutcome)
    ));
    assert!(first.day().journal().is_empty());
    net.restart();
    net.online = 6;
    net.replies = 7;
    assert!(Coordinator::campaign(BOOK, 1, &mut net).is_err());
    let mut second = Coordinator::campaign(BOOK, 2, &mut net).unwrap();
    assert_eq!(second.day().journal().len(), 1);
    assert!(matches!(
        second.submit(&mut net, pay("p", 60)),
        Ok(Ok(Outcome::Payment(Status::Settled { sequence: 1 })))
    ));
    assert!(matches!(
        second.submit(&mut net, pay("p", 61)),
        Ok(Err(Error::Business(_)))
    ));
    assert_eq!(second.day().journal().len(), 1);
    net.online = 5;
    let third = Coordinator::campaign(BOOK, 3, &mut net).unwrap();
    assert_eq!(third.decided(), 3);
    assert_eq!(third.day().journal(), second.day().journal());
    assert_eq!(
        third
            .day()
            .reconcile(third.day().journal())
            .unwrap()
            .accounts["A"]
            .closing,
        usd(40)
    );
}

#[test]
fn stale_writer_and_conflicting_minority_tail() {
    let mut net = Cluster::new("split");
    let mut old = Coordinator::campaign(BOOK, 10, &mut net).unwrap();
    net.online = 6;
    let mut new = Coordinator::campaign(BOOK, 11, &mut net).unwrap();
    net.online = 7;
    assert!(matches!(
        old.submit(&mut net, pay("loser", 90)),
        Err(Fault::UnknownOutcome)
    ));
    assert_eq!(old.decided(), 0);
    new.submit(&mut net, pay("winner", 50)).unwrap().unwrap();
    net.online = 3;
    let final_day = Coordinator::campaign(BOOK, 12, &mut net).unwrap();
    assert_eq!(final_day.day().status("loser"), None);
    assert_eq!(
        final_day.day().status("winner"),
        Some(Status::Settled { sequence: 1 })
    );
    assert!(Coordinator::campaign(BOOK, 12, &mut net).is_err());
    net.online = 1;
    assert!(matches!(
        Coordinator::campaign(BOOK, 13, &mut net),
        Err(Fault::NoQuorum)
    ));
}

#[test]
fn replay_queue_hold_release_and_cutoff() {
    let mut net = Cluster::new("close");
    let mut leader = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    let Command::Submit(t, _) = pay("hold", 80) else {
        unreachable!()
    };
    for cmd in [
        Command::Reserve(t),
        pay("waiting", 40),
        Command::Cancel("hold"),
        pay("expire", 100),
        Command::Close,
    ] {
        leader.submit(&mut net, cmd).unwrap().unwrap();
    }
    net.restart();
    let day = Coordinator::campaign(BOOK, 2, &mut net).unwrap();
    let report = day.day().reconcile(day.day().journal()).unwrap();
    assert!(report.closed);
    assert_eq!(
        (report.cancelled, report.settled, report.expired),
        (1, 1, 1)
    );
    assert_eq!(report.accounts["A"].closing, usd(60));
}

#[test]
fn identity_locks_torn_log_and_corruption_fail_closed() {
    let mut net = Cluster::new("damage");
    let file = net.dir.join("0");
    assert!(Voter::open(BOOK, 0, &file).is_err());
    assert!(
        Coordinator::campaign(
            Book {
                id: "other",
                ..BOOK
            },
            1,
            &mut net
        )
        .is_err()
    );
    Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    net.nodes.clear();
    assert!(Voter::open(BOOK, 1, &file).is_err());
    assert!(Voter::open(Book { limit: 21, ..BOOK }, 0, &file).is_err());
    let mut data = fs::read(&file).unwrap();
    data[50] ^= 1;
    fs::write(&file, &data).unwrap();
    assert!(Voter::open(BOOK, 0, &file).is_err());
    fs::write(&file, &data[..data.len() - 1]).unwrap();
    assert!(Voter::open(BOOK, 0, &file).is_err());
}

#[test]
fn duplicate_replies_do_not_make_a_quorum() {
    struct Duplicate(Voter, Option<Reply>);
    impl Transport for Duplicate {
        fn exchange(&mut self, _: u8, req: &Request) -> Option<Reply> {
            if self.1.is_none() {
                self.1 = self.0.handle(req).unwrap()
            }
            self.1
        }
    }
    let mut net = Cluster::new("duplicate");
    let mut only = Duplicate(net.nodes.remove(0), None);
    assert!(matches!(
        Coordinator::campaign(BOOK, 1, &mut only),
        Err(Fault::NoQuorum)
    ));
}

#[test]
fn minority_may_survive_unknown_outcome_but_cannot_respond() {
    let mut net = Cluster::new("minority");
    let mut leader = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    net.online = 1;
    assert!(matches!(
        leader.submit(&mut net, pay("retry", 5)),
        Err(Fault::UnknownOutcome)
    ));
    net.online = 7;
    assert!(leader.submit(&mut net, pay("different", 10)).is_err());
    let mut successor = Coordinator::campaign(BOOK, 2, &mut net).unwrap();
    successor
        .submit(&mut net, pay("retry", 5))
        .unwrap()
        .unwrap();
    assert_eq!(successor.day().journal().len(), 1);
}

use std::time::{Duration, Instant};

#[test]
fn healthy_majority_prevents_preemption_then_stale_leader_is_fenced() {
    let mut net = Cluster::new("elect");
    let start = Instant::now();
    let at = |n| start + Duration::from_millis(n);
    let base = Duration::from_millis(10);
    let mut a = Election::new(BOOK, 0, base, start).unwrap();
    let mut b = Election::new(BOOK, 1, base, start).unwrap();
    assert!(!a.tick(at(9), &mut net).unwrap());
    assert!(a.tick(at(10), &mut net).unwrap());
    a.submit(&mut net, pay("p", 7)).unwrap().unwrap();
    let bytes = net.nodes[0].file.metadata().unwrap().len();
    for t in 11..61 {
        assert!(a.tick(at(t), &mut net).unwrap());
        assert!(!b.tick(at(t), &mut net).unwrap());
    }
    assert_eq!(net.nodes[0].file.metadata().unwrap().len(), bytes);
    net.online = 6;
    assert!(!b.tick(at(79), &mut net).unwrap());
    assert!(b.tick(at(80), &mut net).unwrap());
    assert!(b.ballot() > a.ballot());
    net.online = 7;
    assert!(matches!(
        a.submit(&mut net, pay("late", 6)),
        Err(Fault::UnknownOutcome)
    ));
    assert!(a.day().is_none());
    b.submit(&mut net, pay("p", 7)).unwrap().unwrap();
    b.submit(&mut net, pay("other", 8)).unwrap().unwrap();
    assert_eq!(b.day().unwrap().journal().len(), 2);
    assert_eq!(b.day().unwrap().balance("A").unwrap().booked, usd(85));
}

#[test]
fn demotion_and_automatic_recovery_after_an_ambiguous_write() {
    let mut net = Cluster::new("demote");
    let start = Instant::now();
    let base = Duration::from_millis(10);
    let mut c = Election::new(BOOK, 2, base, start).unwrap();
    assert!(c.tick(start + base * 3, &mut net).unwrap());
    let first = c.ballot();
    net.replies = 1;
    assert!(matches!(
        c.submit(&mut net, pay("lost", 10)),
        Err(Fault::UnknownOutcome)
    ));
    assert_eq!(c.ballot(), None);
    net.online = 1;
    assert!(!c.tick(start + base * 7, &mut net).unwrap());
    assert!(matches!(
        c.submit(&mut net, pay("blocked", 1)),
        Err(Fault::NoQuorum)
    ));
    net.restart();
    net.replies = 7;
    net.online = 6;
    assert!(!c.tick(start + base * 8, &mut net).unwrap());
    assert!(c.tick(start + base * 11, &mut net).unwrap());
    assert!(c.ballot() > first);
    c.submit(&mut net, pay("lost", 10)).unwrap().unwrap();
    assert_eq!(c.day().unwrap().journal().len(), 1);
    net.online = 2;
    assert!(!c.tick(start + base * 12, &mut net).unwrap());
    assert!(c.day().is_none());
}

#[test]
fn election_rejects_invalid_settings_and_ballot_exhaustion() {
    let now = Instant::now();
    let base = Duration::from_secs(1);
    assert!(Election::new(BOOK, 3, base, now).is_err());
    assert!(Election::new(BOOK, 0, Duration::ZERO, now).is_err());
    let mut net = Cluster::new("exhaust");
    Coordinator::campaign(BOOK, u64::MAX, &mut net).unwrap();
    let mut c = Election::new(BOOK, 0, base, now).unwrap();
    assert!(!c.tick(now, &mut net).unwrap());
    assert!(matches!(
        c.tick(now + base, &mut net),
        Err(Fault::Inconsistent)
    ));
    assert_eq!(c.ballot(), None);
}
