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

#[test]
fn missed_slots_restart_and_change_of_majority() {
    let mut net = Cluster::new("suffix");
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    leader.submit(&mut net, pay("a", 5)).unwrap().unwrap();
    net.online = 3;
    leader.submit(&mut net, pay("b", 10)).unwrap().unwrap();
    assert!(leader.submit(&mut net, pay("a", 7)).unwrap().is_err());
    assert!(matches!(
        leader.catch_up(&mut net, 2),
        Err(Fault::Unavailable)
    ));
    net.restart();
    net.online = 7;
    assert_eq!(leader.catch_up(&mut net, 2).unwrap(), 2);
    assert_eq!(leader.catch_up(&mut net, 2).unwrap(), 0);
    assert!(leader.catch_up(&mut net, 3).is_err());
    assert_eq!(net.nodes[2].votes, net.nodes[0].votes);
    net.online = 5;
    leader.submit(&mut net, pay("c", 15)).unwrap().unwrap();
    net.restart();
    net.online = 6;
    let next = Coordinator::campaign(BOOK, 8, &mut net).unwrap();
    assert_eq!(next.decided(), 4);
    assert_eq!(next.day().journal(), leader.day().journal());
    assert_eq!(next.day().journal().len(), 3);
}

#[test]
fn resumed_repair_after_lost_accept_reply() {
    struct DropAck(Cluster);
    impl Transport for DropAck {
        fn exchange(&mut self, id: u8, r: &Request) -> Option<Reply> {
            let reply = self.0.exchange(id, r);
            if id == 2 && r[0] == ACCEPT {
                None
            } else {
                reply
            }
        }
    }
    let mut net = DropAck(Cluster::new("retry-repair"));
    net.0.online = 3;
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    for id in ["a", "b"] {
        leader.submit(&mut net, pay(id, 1)).unwrap().unwrap();
    }
    net.0.online = 7;
    assert!(matches!(
        leader.catch_up(&mut net, 2),
        Err(Fault::Unavailable)
    ));
    assert!(!leader.active[2]);
    assert_eq!(net.0.nodes[2].votes.len(), 1);
    net.0.restart();
    assert_eq!(leader.catch_up(&mut net.0, 2).unwrap(), 1);
    assert_eq!(net.0.nodes[2].votes, net.0.nodes[1].votes);
}

#[test]
fn divergent_minority_requires_higher_campaign() {
    let mut net = Cluster::new("divergent");
    let mut old = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    net.online = 4;
    assert!(matches!(
        old.submit(&mut net, pay("x", 3)),
        Err(Fault::UnknownOutcome)
    ));
    net.online = 3;
    let mut leader = Coordinator::campaign(BOOK, 8, &mut net).unwrap();
    net.online = 7;
    assert!(matches!(
        leader.catch_up(&mut net, 2),
        Err(Fault::Inconsistent)
    ));
    leader.submit(&mut net, pay("y", 4)).unwrap().unwrap();
    assert!(matches!(
        leader.catch_up(&mut net, 2),
        Err(Fault::Inconsistent)
    ));
    assert!(!leader.active[2]);
    let next = Coordinator::campaign(BOOK, 12, &mut net).unwrap();
    assert_eq!(leader.day().journal(), next.day().journal());
    assert!(matches!(leader.catch_up(&mut net, 2), Err(Fault::NoQuorum)));
    assert!(matches!(old.catch_up(&mut net, 2), Err(Fault::NoQuorum)));
}

#[test]
fn election_repair_loses_original_quorum_during_copy() {
    use std::time::{Duration, Instant};
    struct Cut(Cluster);
    impl Transport for Cut {
        fn exchange(&mut self, id: u8, r: &Request) -> Option<Reply> {
            let reply = self.0.exchange(id, r);
            if id == 2 && r[0] == ACCEPT {
                self.0.online = 5;
            }
            reply
        }
    }
    let mut net = Cut(Cluster::new("repair-fence"));
    let now = Instant::now();
    let mut election = Election::new(BOOK, 0, Duration::from_secs(1), now).unwrap();
    net.0.online = 3;
    assert!(
        election
            .tick(now + Duration::from_secs(2), &mut net)
            .unwrap()
    );
    election.submit(&mut net, pay("one", 1)).unwrap().unwrap();
    net.0.online = 7;
    assert!(matches!(
        election.catch_up(&mut net, 2),
        Err(Fault::NoQuorum)
    ));
    assert!(election.ballot().is_none());
}

#[test]
fn lost_reply_needs_no_rewrite_and_a_higher_promise_is_preserved() {
    let mut net = Cluster::new("ack-prefix");
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    net.replies = 3;
    leader.submit(&mut net, pay("a", 7)).unwrap().unwrap();
    let digest = net.nodes[2].head;
    net.replies = 7;
    assert_eq!(leader.catch_up(&mut net, 2).unwrap(), 0);
    assert_eq!(net.nodes[2].head, digest);
    assert!(leader.active[2]);
    net.online = 3;
    leader.submit(&mut net, pay("b", 9)).unwrap().unwrap();
    net.online = 4;
    assert!(matches!(
        Coordinator::campaign(BOOK, 8, &mut net),
        Err(Fault::NoQuorum)
    ));
    net.online = 7;
    assert!(matches!(
        leader.catch_up(&mut net, 2),
        Err(Fault::Inconsistent)
    ));
    assert_eq!(net.nodes[2].ballot, 8);
    assert_eq!(net.nodes[2].votes.len(), 1);
    assert!(!leader.active[2]);
}

impl BatchTransport for Cluster {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        std::array::from_fn(|id| {
            if self.online & (1 << id) == 0 {
                return None;
            }
            let reply = self.nodes[id]
                .handle_batch(frames[id].as_ref()?, payload)
                .unwrap();
            if self.replies & (1 << id) == 0 {
                None
            } else {
                reply
            }
        })
    }
}

#[test]
fn batch_and_serial_have_identical_logs_and_ordered_outcomes() {
    let mut serial = Cluster::new("batch-control");
    let mut grouped = Cluster::new("batch-group");
    let mut a = Coordinator::campaign(BOOK, 4, &mut serial).unwrap();
    let mut b = Coordinator::campaign(BOOK, 4, &mut grouped).unwrap();
    let commands = || {
        [
            pay("a", 25),
            pay("b", 85),
            pay("a", 25),
            pay("a", 27),
            pay("c", 5),
            Command::Close,
        ]
    };
    let expected: Vec<_> = commands()
        .into_iter()
        .map(|c| a.submit(&mut serial, c).unwrap())
        .collect();
    let actual = b.submit_batch(&mut grouped, &commands()).unwrap();
    assert!(actual[3].is_err());
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
    for (x, y) in serial.nodes.iter().zip(&grouped.nodes) {
        assert_eq!(x.head, y.head);
        assert_eq!(x.votes, y.votes);
    }
    grouped.restart();
    let recovered = Coordinator::campaign(BOOK, 8, &mut grouped).unwrap();
    assert_eq!(recovered.decided(), 6);
    assert_eq!(a.day().journal(), recovered.day().journal());
}

#[test]
fn batch_size_and_canonical_payload_checked_before_mutation() {
    let mut net = Cluster::new("batch-input");
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    let oversized: Vec<_> = (0..=MAX_GROUP).map(|_| pay("x", 1)).collect();
    for invalid in [&[][..], &oversized[..], &[pay("ok", 1), pay("", 1)][..]] {
        assert!(leader.submit_batch(&mut net, invalid).is_err());
    }
    assert_eq!(leader.decided(), 0);
    let valid = pay("x", 1).encode().unwrap();
    let mut bad = valid;
    bad[0] = 255;
    let payload = [valid, bad].concat();
    let mut body = EMPTY;
    body[..8].copy_from_slice(&2u64.to_be_bytes());
    body[8..40].copy_from_slice(&Sha256::digest(&payload));
    let mut req = leader.frame(BATCH, 0, &body);
    let node = &mut net.nodes[0];
    let before = node.head;
    assert!(node.handle_batch(&req, &payload).unwrap().is_none());
    assert!(
        node.handle_batch(&req, &[valid, valid].concat())
            .unwrap()
            .is_none()
    );
    assert!(node.handle_batch(&req, &valid).unwrap().is_none());
    req[BODY..BODY + 8].fill(255);
    assert_eq!(payload_len(&req), None);
    assert_eq!(node.head, before);
    assert!(node.votes.is_empty());
    let outcomes = leader
        .submit_batch(&mut net, &oversized[..MAX_GROUP])
        .unwrap();
    assert_eq!(outcomes.len(), MAX_GROUP);
    assert_eq!(leader.day().journal().len(), 1);
}

#[test]
fn batch_loss_demotes_and_same_ids_recover_without_duplicates() {
    use std::time::{Duration, Instant};
    let mut net = Cluster::new("batch-unknown");
    let t = Instant::now();
    let mut leader = Election::new(BOOK, 0, Duration::from_secs(1), t).unwrap();
    assert!(leader.tick(t + Duration::from_secs(2), &mut net).unwrap());
    let commands = [pay("x", 3), pay("y", 8)];
    assert!(leader.submit_batch(&mut net, &[]).is_err());
    assert!(leader.ballot().is_some());
    net.replies = 1;
    assert!(matches!(
        leader.submit_batch(&mut net, &commands),
        Err(Fault::UnknownOutcome)
    ));
    assert!(leader.ballot().is_none());
    net.restart();
    net.replies = 7;
    let mut next = Coordinator::campaign(BOOK, 12, &mut net).unwrap();
    assert_eq!(next.day().journal().len(), 2);
    assert!(
        next.submit_batch(&mut net, &commands)
            .unwrap()
            .iter()
            .all(Result::is_ok)
    );
    assert_eq!(next.day().journal().len(), 2);
}

#[test]
fn partial_unacknowledged_batch_recovers_only_complete_slots() {
    let mut net = Cluster::new("batch-partial");
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    net.online = 1;
    let commands = [pay("x", 2), pay("y", 4), pay("z", 8)];
    assert!(matches!(
        leader.submit_batch(&mut net, &commands),
        Err(Fault::UnknownOutcome)
    ));
    assert!(leader.day().journal().is_empty());
    net.nodes.clear();
    // Simulate a crash after just the first ACCEPT reached storage.
    let file = net.dir.join("0");
    let boundary = 32 + 2 * (BODY + command::SIZE + 32) as u64;
    let original = fs::read(&file).unwrap();
    fs::write(&file, &original[..boundary as usize + 1]).unwrap();
    assert!(Voter::open(BOOK, 0, &file).is_err());
    fs::write(&file, &original[..boundary as usize]).unwrap();
    net.restart();
    net.online = 7;
    let mut next = Coordinator::campaign(BOOK, 8, &mut net).unwrap();
    assert_eq!(next.decided(), 1);
    assert!(
        next.submit_batch(&mut net, &commands)
            .unwrap()
            .iter()
            .all(Result::is_ok)
    );
    assert_eq!(next.day().journal().len(), 3);
}

#[test]
fn batch_repair_rotates_majority_and_fences_old_leader() {
    let mut net = Cluster::new("batch-catchup");
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    net.online = 3;
    leader
        .submit_batch(&mut net, &[pay("a", 2), pay("b", 3)])
        .unwrap();
    net.online = 7;
    assert_eq!(leader.catch_up(&mut net, 2).unwrap(), 2);
    net.online = 6;
    leader
        .submit_batch(&mut net, &[pay("c", 1), pay("d", 4)])
        .unwrap();
    let next = Coordinator::campaign(BOOK, 8, &mut net).unwrap();
    assert_eq!(next.day().journal(), leader.day().journal());
    assert!(matches!(
        leader.submit_batch(&mut net, &[pay("e", 1), pay("f", 4)]),
        Err(Fault::UnknownOutcome)
    ));
    assert_eq!(leader.decided(), 4);
}

struct Window {
    net: Cluster,
    masks: Vec<u8>,
    sent: usize,
    drained: usize,
    peak: usize,
}
impl Window {
    fn new(name: &str, masks: Vec<u8>) -> Self {
        Self {
            net: Cluster::new(name),
            masks,
            sent: 0,
            drained: 0,
            peak: 0,
        }
    }
}
impl Transport for Window {
    fn exchange(&mut self, id: u8, r: &Request) -> Option<Reply> {
        self.net.exchange(id, r)
    }
}
impl PipelineTransport for Window {
    type Ticket = (usize, Replies);
    fn enqueue(&mut self, frames: Frames, payload: &[u8]) -> Self::Ticket {
        let i = self.sent;
        self.sent += 1;
        self.peak = self.peak.max(self.sent - self.drained);
        self.net.replies = self.masks.get(i).copied().unwrap_or(7);
        let replies = if payload.is_empty() {
            self.net.broadcast(frames)
        } else {
            self.net.broadcast_batch(frames, payload)
        };
        self.net.replies = 7;
        (i, replies)
    }
    fn finish(&mut self, (i, replies): Self::Ticket) -> Replies {
        assert_eq!(i, self.drained);
        self.drained += 1;
        replies
    }
}

#[test]
fn pipeline_orders_business_results_and_bounds_outstanding_rounds() {
    let mut net = Window::new("window", vec![]);
    let mut control = Cluster::new("window-control");
    let mut a = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    let mut b = Coordinator::campaign(BOOK, 4, &mut control).unwrap();
    let commands = [
        pay("a", 15),
        pay("b", 95),
        pay("a", 15),
        pay("a", 1),
        pay("c", 3),
        pay("d", 5),
        pay("e", 1),
        pay("f", 2),
        Command::Close,
    ];
    let mut policy = Pipeline::fixed(2).unwrap();
    let got = a.submit_ready(&mut net, &mut policy, &commands).unwrap();
    let expected = b.submit_batch(&mut control, &commands).unwrap();
    assert_eq!(format!("{got:?}"), format!("{expected:?}"));
    assert_eq!((net.sent, net.drained, net.peak), (5, 5, 4));
    assert_eq!(a.decided(), 9);
    for (x, y) in net.net.nodes.iter().zip(&control.nodes) {
        assert_eq!(x.head, y.head);
    }
}

#[test]
fn pipeline_drains_after_mid_window_loss_and_recovers_inflight_suffix() {
    let mut net = Window::new("window-loss", vec![7, 1]);
    let now = Instant::now();
    let mut election = Election::new(BOOK, 0, Duration::from_secs(1), now).unwrap();
    assert!(
        election
            .tick(now + Duration::from_secs(2), &mut net)
            .unwrap()
    );
    let mut policy = Pipeline::fixed(2).unwrap();
    let commands: Vec<_> = (0..12).map(|i| pay(&format!("p{i}"), 1)).collect();
    assert!(matches!(
        election.submit_ready(&mut net, &mut policy, &commands),
        Err(Fault::UnknownOutcome)
    ));
    assert_eq!(election.ballot(), None);
    assert_eq!((net.sent, net.drained), (5, 5));
    net.net.restart();
    let mut successor = Coordinator::campaign(BOOK, 8, &mut net).unwrap();
    assert_eq!(successor.decided(), 10);
    let replay = successor
        .submit_ready(&mut net, &mut policy, &commands)
        .unwrap();
    assert!(replay.iter().all(Result::is_ok));
    assert_eq!(successor.day().journal().len(), 12);
    assert_eq!(successor.day().balance("A").unwrap().booked, usd(88));
}

#[test]
fn later_queued_response_cannot_restore_a_dropped_voter() {
    let mut net = Window::new("window-fence", vec![3, 6]);
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    let mut policy = Pipeline::fixed(1).unwrap();
    let cmds = [pay("one", 2), pay("two", 3), pay("three", 4)];
    assert!(matches!(
        leader.submit_ready(&mut net, &mut policy, &cmds),
        Err(Fault::UnknownOutcome)
    ));
    assert_eq!(leader.decided(), 1);
    assert_eq!(leader.day().journal().len(), 1);
    assert_eq!(net.drained, 3);
    assert!(matches!(
        leader.submit_ready(&mut net, &mut policy, &cmds),
        Err(Fault::NoQuorum)
    ));
    assert_eq!(net.sent, 3);
}

#[test]
fn adaptive_windows_validate_before_writing_and_follow_demand() {
    assert!(Pipeline::fixed(0).is_err() && Pipeline::fixed(MAX_GROUP + 1).is_err());
    let mut net = Window::new("window-demand", vec![]);
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    let mut policy = Pipeline::adaptive();
    let mut commands: Vec<_> = (0..=MAX_GROUP).map(|_| pay("retry", 1)).collect();
    for invalid in [&[][..], &commands[..]] {
        assert!(leader.submit_ready(&mut net, &mut policy, invalid).is_err());
    }
    commands.pop();
    commands[MAX_GROUP - 1] = pay("", 1);
    assert!(
        leader
            .submit_ready(&mut net, &mut policy, &commands)
            .is_err()
    );
    assert_eq!((net.sent, policy.width()), (0, 8));
    commands[MAX_GROUP - 1] = pay("retry", 1);
    for (ready, width, rounds) in [
        (128, 16, 8),
        (128, 32, 4),
        (128, 64, 2),
        (1, 8, 1),
        (13, 16, 1),
        (33, 32, 2),
    ] {
        let before = net.sent;
        let results = leader
            .submit_ready(&mut net, &mut policy, &commands[..ready])
            .unwrap();
        assert_eq!((policy.width(), net.sent - before), (width, rounds));
        assert_eq!(results.len(), ready);
        assert!(results.iter().all(Result::is_ok));
    }
    assert_eq!(leader.day().journal().len(), 1);
}

#[test]
fn paced_window_keeps_width_and_stops_issuing_after_loss() {
    let mut net = Window::new("paced", vec![7, 1]);
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    let mut policy = Pipeline::fixed(2).unwrap().paced();
    let commands: Vec<_> = (0..9).map(|n| pay(&format!("p{n}"), 1)).collect();
    assert!(matches!(
        leader.submit_ready(&mut net, &mut policy, &commands),
        Err(Fault::UnknownOutcome)
    ));
    assert_eq!((net.sent, net.drained, net.peak), (2, 2, 1));
    assert_eq!(leader.decided(), 2);
    net.net.restart();
    let mut next = Coordinator::campaign(BOOK, 8, &mut net).unwrap();
    assert_eq!(next.decided(), 4);
    let outcomes = next.submit_ready(&mut net, &mut policy, &commands).unwrap();
    assert!(outcomes.iter().all(Result::is_ok));
    assert_eq!(next.day().journal().len(), 9);
    assert_eq!((net.sent, net.drained, net.peak), (7, 7, 1));
}

struct RepairLink {
    net: Cluster,
    sizes: Vec<usize>,
    cut_quorum: bool,
    drop_ack: bool,
}
impl Transport for RepairLink {
    fn exchange(&mut self, id: u8, req: &Request) -> Option<Reply> {
        self.net.exchange(id, req)
    }
}
impl BatchTransport for RepairLink {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        assert!(frames[0].is_none() && frames[1].is_none() && frames[2].is_some());
        self.sizes.push(payload.len() / command::SIZE);
        let mut replies = self.net.broadcast_batch(frames, payload);
        if self.cut_quorum {
            self.net.online = 5;
        }
        if self.drop_ack {
            replies[2] = None;
        }
        replies
    }
}

#[test]
fn grouped_repair_resumes_from_disk_with_a_single_slot_tail() {
    let mut net = Cluster::new("repair-groups");
    let mut leader = Coordinator::campaign(BOOK, 4, &mut net).unwrap();
    net.online = 3;
    let repeated: Vec<_> = (0..MAX_GROUP).map(|_| pay("same", 2)).collect();
    leader.submit_batch(&mut net, &repeated).unwrap();
    assert!(leader.submit(&mut net, pay("same", 3)).unwrap().is_err());
    net.online = 7;
    let mut link = RepairLink {
        net,
        sizes: vec![],
        cut_quorum: false,
        drop_ack: true,
    };
    assert!(matches!(
        leader.catch_up_batched(&mut link, 2),
        Err(Fault::Unavailable)
    ));
    assert!(!leader.active[2]);
    assert_eq!(link.sizes, [MAX_GROUP]);
    link.net.restart();
    assert_eq!(leader.catch_up_batched(&mut link, 2).unwrap(), 1);
    assert_eq!(leader.catch_up_batched(&mut link, 2).unwrap(), 0);
    assert_eq!(link.sizes, [MAX_GROUP]);
    assert_eq!(link.net.nodes[0].votes, link.net.nodes[2].votes);
    assert_eq!(leader.day().journal().len(), 1);
    link.net.online = 6;
    leader.submit(&mut link, pay("new", 1)).unwrap().unwrap();
    assert_eq!(leader.day().balance("A").unwrap().booked, usd(97));
}

#[test]
fn grouped_repair_needs_original_majority_after_last_write() {
    let mut net = Cluster::new("group-fence");
    let now = Instant::now();
    let mut election = Election::new(BOOK, 0, Duration::from_secs(1), now).unwrap();
    assert!(
        election
            .tick(now + Duration::from_secs(2), &mut net)
            .unwrap()
    );
    net.online = 3;
    let commands: Vec<_> = (0..MAX_GROUP).map(|_| pay("once", 1)).collect();
    election.submit_batch(&mut net, &commands).unwrap();
    election.submit_batch(&mut net, &commands[..2]).unwrap();
    net.online = 7;
    let mut link = RepairLink {
        net,
        sizes: vec![],
        cut_quorum: true,
        drop_ack: false,
    };
    assert!(matches!(
        election.catch_up_batched(&mut link, 2),
        Err(Fault::NoQuorum)
    ));
    assert_eq!(link.sizes, [MAX_GROUP, 2]);
    assert_eq!(election.ballot(), None);
    link.net.restart();
    let next = Coordinator::campaign(BOOK, 8, &mut link).unwrap();
    assert_eq!(next.decided(), MAX_GROUP as u64 + 2);
    assert_eq!(next.day().journal().len(), 1);
}

#[test]
fn snapshot_restores_order_indices_holds_and_expiry() {
    let mut net = Cluster::new("snapshot-state");
    let mut leader = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    let Command::Submit(hold, _) = pay("hold", 60) else {
        unreachable!()
    };
    let Command::Submit(urgent, _) = pay("urgent", 30) else {
        unreachable!()
    };
    let results = leader
        .submit_batch(
            &mut net,
            &[
                Command::Reserve(hold),
                pay("waiting", 50),
                Command::Submit(urgent, Priority::Urgent),
                pay("later", 50),
                pay("later", 50),
                pay("later", 60),
                Command::Cancel("unknown"),
            ],
        )
        .unwrap();
    assert!(results[5].is_err() && results[6].is_err());
    let image = net.dir.join("open");
    let anchor = leader.snapshot(&mut net, &image).unwrap();
    assert_eq!(anchor.slots, 7);
    assert!(leader.snapshot(&mut net, &image).is_err());
    net.restart();
    let before = net.nodes[0].file.metadata().unwrap().len();
    let mut next = Coordinator::campaign_from_snapshot(BOOK, 2, &mut net, &image, anchor).unwrap();
    assert_eq!(next.day().journal(), leader.day().journal());
    assert_eq!(next.day().balance("A"), leader.day().balance("A"));
    assert_eq!(
        next.day()
            .queue("A")
            .unwrap()
            .map(|(_, t)| t.id.as_str())
            .collect::<Vec<_>>(),
        ["waiting", "later"]
    );
    assert_eq!(
        net.nodes[0].file.metadata().unwrap().len() - before,
        (BODY + command::SIZE + 32) as u64
    );
    next.submit(&mut net, Command::Cancel("hold"))
        .unwrap()
        .unwrap();
    assert_eq!(
        next.day().status("waiting"),
        Some(Status::Settled { sequence: 2 })
    );
    next.submit(&mut net, Command::Close).unwrap().unwrap();
    let closed = net.dir.join("closed");
    let after = next.snapshot(&mut net, &closed).unwrap();
    for (ballot, path, anchor) in [(3, &image, anchor), (4, &closed, after)] {
        let mut recovered =
            Coordinator::campaign_from_snapshot(BOOK, ballot, &mut net, path, anchor).unwrap();
        assert_eq!(recovered.decided(), 9 + ballot - 3);
        assert!(recovered.day().is_closed());
        assert_eq!(recovered.day().journal(), next.day().journal());
        assert_eq!(recovered.day().status("hold"), Some(Status::Cancelled));
        assert_eq!(recovered.day().status("later"), Some(Status::Expired));
        recovered
            .submit(&mut net, pay("waiting", 50))
            .unwrap()
            .unwrap();
        assert_eq!(recovered.day().journal().len(), 2);
    }
}

#[test]
fn snapshot_reproposes_only_uncertain_suffix_and_repairs_lagging_voter() {
    let mut net = Cluster::new("snapshot-tail");
    let mut old = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    net.online = 3;
    old.submit(&mut net, pay("a", 20)).unwrap().unwrap();
    let path = net.dir.join("anchor");
    let anchor = old.snapshot(&mut net, &path).unwrap();
    net.replies = 1;
    assert!(matches!(
        old.submit(&mut net, pay("b", 30)),
        Err(Fault::UnknownOutcome)
    ));
    net.restart();
    net.online = 7;
    net.replies = 7;
    let mut next = Coordinator::campaign_from_snapshot(BOOK, 2, &mut net, &path, anchor).unwrap();
    assert_eq!(next.active, [true, true, false]);
    assert_eq!(net.nodes[0].votes[0].0, 1);
    assert_eq!(net.nodes[0].votes[1].0, 2);
    assert_eq!(next.catch_up_batched(&mut net, 2).unwrap(), 2);
    net.online = 6;
    next.submit(&mut net, pay("b", 30)).unwrap().unwrap();
    let restored = Coordinator::campaign_from_snapshot(BOOK, 3, &mut net, &path, anchor).unwrap();
    assert_eq!(restored.decided(), 3);
    assert_eq!(restored.day().journal().len(), 2);
    assert_eq!(restored.day().balance("A").unwrap().booked, usd(50));
    assert_eq!(
        Coordinator::campaign(BOOK, 4, &mut net)
            .unwrap()
            .day()
            .journal(),
        restored.day().journal()
    );
}

#[test]
fn snapshot_rejects_bad_file_before_prepare_and_requires_matching_majority() {
    let mut net = Cluster::new("snapshot-invalid");
    let mut leader = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    leader.submit(&mut net, pay("a", 20)).unwrap().unwrap();
    let path = net.dir.join("image");
    let anchor = leader.snapshot(&mut net, &path).unwrap();
    let file = fs::read(&path).unwrap();
    let mut tampered = file.clone();
    tampered[48] ^= 1;
    for damaged in [
        &file[..file.len() - 1],
        &tampered,
        &[file.clone(), vec![0]].concat(),
    ] {
        fs::write(&path, damaged).unwrap();
        assert!(Coordinator::campaign_from_snapshot(BOOK, 2, &mut net, &path, anchor).is_err());
    }
    fs::write(&path, &file).unwrap();
    let different = Book {
        id: "other",
        ..BOOK
    };
    assert!(Coordinator::campaign_from_snapshot(different, 2, &mut net, &path, anchor).is_err());
    assert!(
        Coordinator::campaign_from_snapshot(
            BOOK,
            2,
            &mut net,
            &path,
            Snapshot { slots: 2, ..anchor }
        )
        .is_err()
    );
    assert!(net.nodes.iter().all(|v| v.ballot == 1));
    let mut other = Cluster::new("snapshot-fork");
    Coordinator::campaign(BOOK, 1, &mut other)
        .unwrap()
        .submit(&mut other, pay("x", 20))
        .unwrap()
        .unwrap();
    assert!(Coordinator::campaign_from_snapshot(BOOK, 2, &mut other, &path, anchor).is_err());
    assert!(other.nodes.iter().all(|v| v.votes[0].0 == 1));
    net.online = 1;
    assert!(matches!(
        Coordinator::campaign_from_snapshot(BOOK, 2, &mut net, &path, anchor),
        Err(Fault::NoQuorum)
    ));
}

#[test]
fn snapshot_automatic_election_and_stale_leader_fencing() {
    let mut net = Cluster::new("snapshot-election");
    let start = Instant::now();
    let delay = Duration::from_millis(10);
    let mut a = Election::new(BOOK, 0, delay, start).unwrap();
    let mut b = Election::new(BOOK, 1, delay, start).unwrap();
    assert!(a.tick(start + delay, &mut net).unwrap());
    a.submit(&mut net, pay("one", 7)).unwrap().unwrap();
    let path = net.dir.join("state");
    let anchor = a.snapshot(&mut net, &path).unwrap();
    b.set_snapshot(Some((&path, anchor)));
    a.submit(&mut net, pay("two", 5)).unwrap().unwrap();
    assert!(!b.tick(start + delay * 2, &mut net).unwrap());
    assert!(b.tick(start + delay * 4, &mut net).unwrap());
    assert_eq!(b.day().unwrap().journal().len(), 2);
    assert!(a.snapshot(&mut net, &path).is_err());
    assert!(a.ballot().is_none());
    assert_eq!(net.nodes[0].votes[0].0, 4);
    assert_eq!(net.nodes[0].votes[1].0, b.ballot().unwrap());
}

#[test]
fn snapshot_prefix_cache_tracks_overwrite_and_shorter_probes() {
    let mut net = Cluster::new("snapshot-overlap");
    let mut writer = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    writer.submit(&mut net, pay("base", 1)).unwrap().unwrap();
    let base = net.nodes[0].prefix(1);
    net.online = 1;
    assert!(matches!(
        writer.submit(&mut net, pay("minority", 1)),
        Err(Fault::UnknownOutcome)
    ));
    let fork = net.nodes[0].prefix(2);
    assert_eq!(net.nodes[0].prefix(1).1, base.1);
    net.online = 6;
    let mut other = Coordinator::campaign(BOOK, 2, &mut net).unwrap();
    other.submit(&mut net, pay("winner", 1)).unwrap().unwrap();
    net.online = 7;
    let mut final_writer = Coordinator::campaign(BOOK, 3, &mut net).unwrap();
    assert_ne!(net.nodes[0].prefix(2), fork);
    let path = net.dir.join("verified");
    let anchor = final_writer.snapshot(&mut net, &path).unwrap();
    let restored = Coordinator::campaign_from_snapshot(BOOK, 4, &mut net, &path, anchor).unwrap();
    assert_eq!(restored.day().status("minority"), None);
    assert_eq!(restored.day().journal(), other.day().journal());
}

#[test]
fn snapshot_zero_boundary_and_rotation_with_short_voter() {
    let mut net = Cluster::new("snapshot-short");
    let mut leader = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    let empty_path = net.dir.join("zero");
    let empty = leader.snapshot(&mut net, &empty_path).unwrap();
    net.online = 3;
    leader.submit(&mut net, pay("paid", 3)).unwrap().unwrap();
    let path = net.dir.join("one");
    let anchor = leader.snapshot(&mut net, &path).unwrap();
    net.online = 6;
    assert!(matches!(
        Coordinator::campaign_from_snapshot(BOOK, 2, &mut net, &path, anchor),
        Err(Fault::NoQuorum)
    ));
    let restored =
        Coordinator::campaign_from_snapshot(BOOK, 3, &mut net, &empty_path, empty).unwrap();
    assert_eq!(restored.day().journal(), leader.day().journal());
}

#[test]
fn snapshot_vote_loss_in_tail_stops_campaign_and_retains_history() {
    struct Cut(Cluster);
    impl Transport for Cut {
        fn exchange(&mut self, id: u8, req: &Request) -> Option<Reply> {
            let result = self.0.exchange(id, req);
            if req[0] == ACCEPT && id != 0 {
                None
            } else {
                result
            }
        }
    }
    let mut net = Cluster::new("snapshot-cut");
    let mut writer = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    let Command::Submit(hold, _) = pay("hold", 35) else {
        unreachable!()
    };
    writer
        .submit(&mut net, Command::Reserve(hold))
        .unwrap()
        .unwrap();
    let path = net.dir.join("verified");
    let anchor = writer.snapshot(&mut net, &path).unwrap();
    writer
        .submit(&mut net, Command::Confirm("hold"))
        .unwrap()
        .unwrap();
    let mut cut = Cut(net);
    assert!(matches!(
        Coordinator::campaign_from_snapshot(BOOK, 2, &mut cut, &path, anchor),
        Err(Fault::UnknownOutcome)
    ));
    cut.0.restart();
    let mut restored =
        Coordinator::campaign_from_snapshot(BOOK, 3, &mut cut.0, &path, anchor).unwrap();
    restored
        .submit(&mut cut.0, Command::Confirm("hold"))
        .unwrap()
        .unwrap();
    assert_eq!(restored.day().journal(), writer.day().journal());
}

#[test]
fn local_campaign_skips_common_votes_and_recovers_uncertain_suffix() {
    let mut net = Cluster::new("local-prefix");
    let mut old = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    old.submit(&mut net, pay("a", 10)).unwrap().unwrap();
    // Three identical decisions, including a duplicate and a rejected command.
    old.submit(&mut net, pay("a", 10)).unwrap().unwrap();
    assert!(old.submit(&mut net, pay("a", 1)).unwrap().is_err());
    net.online = 1;
    assert!(matches!(
        old.submit(&mut net, pay("b", 15)),
        Err(Fault::UnknownOutcome)
    ));
    net.restart();
    let nodes: &mut [Voter; 3] = net.nodes.as_mut_slice().try_into().unwrap();
    let leader = Coordinator::campaign_local(BOOK, 2, nodes).unwrap();
    assert_eq!(leader.decided(), 4);
    assert_eq!(leader.day().journal().len(), 2);
    assert_eq!(leader.day().balance("A").unwrap().booked, usd(75));
    for node in nodes.iter() {
        assert_eq!(
            node.votes.iter().map(|v| v.0).collect::<Vec<_>>(),
            [1, 1, 1, 2]
        );
    }
    assert!(old.check_quorum(nodes).is_err());
    let next = Coordinator::campaign_local(BOOK, 3, nodes).unwrap();
    assert_eq!(next.day().journal(), leader.day().journal());
    let full = Coordinator::campaign(BOOK, 4, nodes).unwrap();
    assert_eq!(full.decided(), next.decided());
    assert_eq!(full.day().journal(), next.day().journal());
}

#[test]
fn local_campaign_requires_matching_book_voters_and_fresh_ballot() {
    let mut net = Cluster::new("local-checks");
    let nodes: &mut [Voter; 3] = net.nodes.as_mut_slice().try_into().unwrap();
    let mut leader = Coordinator::campaign_local(BOOK, 1, nodes).unwrap();
    leader.submit(nodes, pay("a", 20)).unwrap().unwrap();
    let other = Book {
        id: "other",
        ..BOOK
    };
    assert!(Coordinator::campaign_local(other, 2, nodes).is_err());
    assert!(Coordinator::campaign_local(BOOK, 1, nodes).is_err());
    nodes.swap(1, 2);
    assert!(Coordinator::campaign_local(BOOK, 2, nodes).is_err());
    nodes.swap(1, 2);
    assert!(nodes.iter().all(|v| v.ballot == 1));
    // A higher promised ballot with only one renewed vote is not a common prefix.
    let mut newer = leader;
    newer.ballot = 2;
    nodes[0]
        .handle(&newer.frame(PREPARE, 0, &EMPTY))
        .unwrap()
        .unwrap();
    let value = nodes[0].votes[0].1;
    nodes[0]
        .handle(&newer.frame(ACCEPT, 0, &value))
        .unwrap()
        .unwrap();
    let recovered = Coordinator::campaign_local(BOOK, 3, nodes).unwrap();
    assert_eq!(recovered.day().journal().len(), 1);
    assert!(nodes.iter().all(|v| v.votes[0].0 == 3));
}

#[test]
fn replay_crosses_read_buffer_and_rejects_torn_tail() {
    let mut net = Cluster::new("buffer-boundary");
    let mut leader = Coordinator::campaign(BOOK, 1, &mut net).unwrap();
    let commands: Vec<_> = (0..MAX_GROUP).map(|_| pay("duplicate", 1)).collect();
    for _ in 0..3 {
        leader.submit_batch(&mut net, &commands).unwrap();
    }
    net.restart();
    let recovered = Coordinator::campaign(BOOK, 2, &mut net).unwrap();
    assert_eq!(recovered.decided(), leader.decided());
    assert_eq!(recovered.day().journal().len(), 1);
    net.nodes.clear();
    let path = net.dir.join("0");
    let size = fs::metadata(&path).unwrap().len();
    assert!(size > 65536);
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(size - 1)
        .unwrap();
    assert!(Voter::open(BOOK, 0, &path).is_err());
}
