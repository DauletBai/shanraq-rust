use shanraq_core::{Currency, Money};
use shanraq_ledger::{LedgerError, Transfer};
use shanraq_payments::Error as PaymentError;
use shanraq_rtgs::{Day, Error, Priority::*, Status::*};

fn usd(n: u64) -> Money {
    Money::from_minor(Currency::Usd, n)
}
fn tx(id: &str, a: &str, b: &str, n: u64) -> Transfer {
    Transfer {
        id: id.into(),
        from: a.into(),
        to: b.into(),
        amount: usd(n),
    }
}
fn day(limit: usize) -> Day {
    Day::new(&[("A", usd(10)), ("B", usd(20)), ("C", usd(100))], limit).unwrap()
}
fn ids(day: &Day) -> Vec<&str> {
    day.journal()
        .iter()
        .map(|e| e.transfer.id.as_str())
        .collect()
}

#[test]
fn priority_then_fifo_without_head_bypass() {
    let mut d = day(6);
    for (id, n, p) in [
        ("n1", 50, Normal),
        ("n2", 1, Normal),
        ("u1", 20, Urgent),
        ("u2", 5, Urgent),
    ] {
        assert_eq!(d.submit(tx(id, "A", "B", n), p), Ok(Queued));
    }
    assert_eq!(
        d.queue("A")
            .unwrap()
            .map(|(_, t)| t.id.as_str())
            .collect::<Vec<_>>(),
        ["u1", "u2", "n1", "n2"]
    );
    assert_eq!(
        d.submit(tx("fund", "C", "A", 15), Normal),
        Ok(Settled { sequence: 1 })
    );
    assert_eq!(ids(&d), ["fund", "u1", "u2"]);
    d.submit(tx("fund2", "C", "A", 51), Normal).unwrap();
    assert_eq!(ids(&d), ["fund", "u1", "u2", "fund2", "n1", "n2"]);
    assert_eq!(d.close().unwrap().accounts["A"].closing, usd(0));
}

#[test]
fn normal_backlog_does_not_block_other_senders_or_urgent_payments() {
    let mut d = day(5);
    d.submit(tx("blocked", "A", "B", 50), Normal).unwrap();
    d.submit(tx("later", "A", "B", 2), Normal).unwrap();
    d.submit(tx("other", "B", "C", 5), Normal).unwrap();
    d.submit(tx("urgent", "A", "B", 8), Urgent).unwrap();
    assert_eq!(ids(&d), ["other", "urgent"]);
    assert_eq!(d.cancel("blocked"), Ok(Cancelled));
    assert_eq!(d.cancel("blocked"), Ok(Cancelled));
    assert_eq!(ids(&d), ["other", "urgent", "later"]);
    assert_eq!(d.cancel("later"), Err(Error::InvalidTransition));
    assert_eq!(d.confirm("later"), Err(Error::InvalidTransition));
    assert_eq!(d.close().unwrap().cancelled, 1);
}

#[test]
fn cascades_are_gross_and_unfunded_cycles_never_net() {
    let mut d = day(3);
    d.submit(tx("ab", "A", "B", 30), Normal).unwrap();
    d.submit(tx("ba", "B", "A", 50), Normal).unwrap();
    assert!(d.journal().is_empty());
    d.submit(tx("ca", "C", "A", 20), Normal).unwrap();
    assert_eq!(ids(&d), ["ca", "ab", "ba"]);
    let r = d.close().unwrap();
    assert_eq!((r.accounts["A"].debits, r.accounts["A"].credits), (30, 70));
    assert_eq!(r.accounts["A"].closing, usd(50));
}

#[test]
fn holds_affect_liquidity_and_cannot_jump_the_queue() {
    let mut d = day(5);
    let hold = tx("h", "A", "B", 10);
    assert_eq!(d.reserve(hold.clone()), Ok(Held));
    assert_eq!(d.reserve(hold), Ok(Held));
    assert_eq!(d.submit(tx("ab", "A", "B", 10), Urgent), Ok(Queued));
    assert_eq!(
        d.reserve(tx("other", "A", "C", 1)),
        Err(Error::QueuePrecedence)
    );
    assert_eq!(d.balance("B").unwrap().incoming, usd(10));
    d.cancel("h").unwrap();
    assert_eq!(ids(&d), ["ab"]);
    d.reserve(tx("h2", "C", "A", 10)).unwrap();
    d.submit(tx("ac", "A", "C", 10), Normal).unwrap();
    for _ in 0..2 {
        assert_eq!(d.confirm("h2"), Ok(Settled { sequence: 2 }));
    }
    assert_eq!(ids(&d), ["ab", "h2", "ac"]);
    assert_eq!(d.close().unwrap().settled, 3);
}

#[test]
fn cutoff_expires_waiting_items_before_releasing_holds() {
    let mut d = day(3);
    d.reserve(tx("h", "A", "B", 10)).unwrap();
    let t = tx("q", "A", "C", 10);
    d.submit(t.clone(), Urgent).unwrap();
    let pre = d.reconcile(d.journal()).unwrap();
    assert_eq!((pre.held, pre.queued), (1, 1));
    let report = d.close().unwrap();
    assert!(report.closed && d.is_closed());
    assert_eq!(report.expired, 2);
    assert_eq!(report.accounts["A"].reserved, usd(0));
    assert_eq!(report.accounts["B"].incoming, usd(0));
    assert_eq!(d.balance("A").unwrap().available, usd(10));
    assert_eq!(d.queue("A").unwrap().count(), 0);
    assert!(d.journal().is_empty());
    assert_eq!(d.submit(t, Urgent), Ok(Expired));
    assert_eq!(d.confirm("h"), Err(Error::DayClosed));
    assert_eq!(d.cancel("q"), Err(Error::DayClosed));
    assert_eq!(
        d.submit(tx("new", "C", "A", 1), Normal),
        Err(Error::DayClosed)
    );
    assert_eq!(d.close(), Ok(report));
}

#[test]
fn identity_covers_priority_mode_and_terms_even_at_capacity() {
    let mut d = day(2);
    let t = tx("p", "A", "B", 20);
    d.submit(t.clone(), Normal).unwrap();
    assert_eq!(d.submit(t.clone(), Normal), Ok(Queued));
    assert_eq!(d.queue("A").unwrap().count(), 1);
    d.submit(tx("x", "C", "A", 10), Normal).unwrap();
    assert_eq!(
        d.submit(tx("z", "A", "B", 1), Normal),
        Err(Error::Payment(PaymentError::PaymentLimit))
    );
    for attempt in [
        d.submit(t.clone(), Urgent),
        d.reserve(t.clone()),
        d.submit(tx("p", "A", "B", 21), Normal),
    ] {
        assert_eq!(attempt, Err(Error::Payment(PaymentError::Conflict)));
    }
    d.close().unwrap();
    assert_eq!(d.submit(t, Normal), Ok(Settled { sequence: 2 }));
    assert_eq!(d.journal().len(), 2);
}

#[test]
fn invalid_transfers_do_not_consume_slots_even_without_liquidity() {
    let mut d = Day::new(
        &[
            ("A", usd(0)),
            ("B", usd(100)),
            ("D", Money::from_minor(Currency::Kzt, 0)),
        ],
        1,
    )
    .unwrap();
    for (t, e) in [
        (tx("", "A", "B", 1), LedgerError::InvalidId),
        (tx("p", "A", "A", 1), LedgerError::SameAccount),
        (tx("p", "A", "C", 1), LedgerError::UnknownAccount),
        (tx("p", "A", "D", 1), LedgerError::CurrencyMismatch),
        (tx("p", "A", "B", 0), LedgerError::ZeroAmount),
    ] {
        assert_eq!(
            d.submit(t, Normal),
            Err(Error::Payment(PaymentError::Ledger(e)))
        );
    }
    assert_eq!(
        d.submit(tx("p", "B", "A", 1), Normal),
        Ok(Settled { sequence: 1 })
    );
}

#[test]
fn loss_of_credit_headroom_while_queued_never_debits_sender() {
    let mut d = Day::new(&[("A", usd(0)), ("B", usd(u64::MAX - 1)), ("C", usd(2))], 3).unwrap();
    d.submit(tx("ab", "A", "B", 1), Normal).unwrap();
    d.submit(tx("cb", "C", "B", 1), Normal).unwrap();
    d.submit(tx("ca", "C", "A", 1), Normal).unwrap();
    assert_eq!(d.status("ab"), Some(CreditOverflow));
    assert_eq!(d.balance("A").unwrap().booked, usd(1));
    assert_eq!(d.close().unwrap().credit_overflow, 1);
    assert_eq!(ids(&d), ["cb", "ca"]);
}

#[test]
fn reconciler_detects_tampering_omissions_and_order() {
    let mut d = day(2);
    d.submit(tx("a", "A", "B", 10), Normal).unwrap();
    d.submit(tx("b", "B", "C", 15), Normal).unwrap();
    let valid = d.close().unwrap();
    for i in 0..6 {
        let mut external = d.journal().to_vec();
        match i {
            0 => {
                external.pop();
            }
            1 => external.swap(0, 1),
            2 => external[0].from_after = usd(1),
            3 => external[1].to_after = usd(999),
            4 => external[0].transfer.id = "b".into(),
            _ => external[1].sequence = 1,
        }
        assert_eq!(d.reconcile(&external), Err(Error::Reconciliation));
    }
    assert_eq!(d.reconcile(d.journal()), Ok(valid));
}

#[test]
fn turnover_can_exceed_u64_and_currencies_never_mix() {
    let kzt = |n| Money::from_minor(Currency::Kzt, n);
    let mut d = Day::new(
        &[
            ("A", usd(u64::MAX)),
            ("B", usd(0)),
            ("C", kzt(4)),
            ("D", kzt(0)),
        ],
        5,
    )
    .unwrap();
    for id in ["a", "b"] {
        d.submit(tx(id, "A", "B", u64::MAX), Normal).unwrap();
        d.submit(tx(&format!("return-{id}"), "B", "A", u64::MAX), Normal)
            .unwrap();
    }
    d.submit(
        Transfer {
            amount: kzt(3),
            ..tx("k", "C", "D", 3)
        },
        Normal,
    )
    .unwrap();
    let r = d.close().unwrap();
    assert_eq!(r.accounts["A"].debits, u128::from(u64::MAX) * 2);
    assert_eq!(r.accounts["A"].closing, usd(u64::MAX));
    assert_eq!(r.accounts["D"].closing, kzt(3));
}

#[test]
fn long_credit_chain_uses_iterative_dispatch() {
    let names: Vec<_> = (0..=1000).map(|i| i.to_string()).collect();
    let opening: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), usd(u64::from(name == "0"))))
        .collect();
    let mut d = Day::new(&opening, 1000).unwrap();
    for pair in names.windows(2).rev() {
        d.submit(tx(&pair[0], &pair[0], &pair[1], 1), Normal)
            .unwrap();
    }
    let r = d.close().unwrap();
    assert_eq!(r.settled, 1000);
    assert_eq!(r.accounts["1000"].closing, usd(1));
}
