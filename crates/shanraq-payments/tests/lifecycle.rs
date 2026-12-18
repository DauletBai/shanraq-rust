use shanraq_core::{Currency, Money};
use shanraq_ledger::{LedgerError, Transfer};
use shanraq_payments::{Balance, Engine, Error, Event, Status::*};

fn usd(n: u64) -> Money {
    Money::from_minor(Currency::Usd, n)
}
fn opening() -> [(&'static str, Money); 3] {
    [("A", usd(100)), ("B", usd(50)), ("C", usd(0))]
}
fn pay(id: &str, from: &str, to: &str, n: u64) -> Transfer {
    Transfer {
        id: id.into(),
        from: from.into(),
        to: to.into(),
        amount: usd(n),
    }
}

#[test]
fn retries_even_at_capacity_never_double_post() {
    let mut e = Engine::new(&opening(), 1).unwrap();
    let t = pay("1", "A", "B", 80);
    for _ in 0..2 {
        assert_eq!(e.reserve(t.clone()), Ok(Reserved));
    }
    assert_eq!(
        e.balance("A"),
        Some(Balance {
            booked: usd(100),
            reserved: usd(80),
            available: usd(20),
            incoming: usd(0)
        })
    );
    assert_eq!(e.balance("B").unwrap().incoming, usd(80));
    assert!(e.journal().is_empty());
    assert_eq!(e.reserve(pay("2", "A", "C", 1)), Err(Error::PaymentLimit));
    for _ in 0..2 {
        assert_eq!(e.settle("1"), Ok(Settled { sequence: 1 }));
    }
    assert_eq!(e.reserve(t), Ok(Settled { sequence: 1 }));
    assert_eq!(e.cancel("1"), Err(Error::AlreadySettled));
    assert_eq!(e.balance("A").unwrap().available, usd(20));
    assert_eq!(e.balance("B").unwrap().available, usd(130));
    assert_eq!(e.events().len(), 2);
    assert_eq!(e.journal().len(), 1);
    assert_eq!(e.journal()[0].legs()[0].amount, usd(80));
}

#[test]
fn cannot_spend_held_or_unsettled_funds() {
    let mut e = Engine::new(&opening(), 3).unwrap();
    let t = pay("1", "A", "B", 80);
    e.reserve(t.clone()).unwrap();
    for retry in [pay("2", "A", "C", 21), pay("3", "B", "C", 51)] {
        assert_eq!(
            e.reserve(retry.clone()),
            Err(Error::Ledger(LedgerError::InsufficientFunds))
        );
        assert_eq!(e.status(&retry.id), None);
    }
    assert_eq!(e.events().len(), 1);
    for _ in 0..2 {
        assert_eq!(e.cancel("1"), Ok(Cancelled));
    }
    assert_eq!(e.reserve(t), Ok(Cancelled));
    assert_eq!(e.settle("1"), Err(Error::AlreadyCancelled));
    assert_eq!(e.events().len(), 2);
    assert!(e.journal().is_empty());
    assert_eq!(e.balance("A").unwrap().available, usd(100));
    assert_eq!(e.balance("B").unwrap().incoming, usd(0));
    e.reserve(pay("2", "A", "C", 21)).unwrap();
    e.reserve(pay("3", "A", "C", 79)).unwrap();
    assert_eq!(e.balance("A").unwrap().available, usd(0));
}

#[test]
fn conflicting_terms_are_rejected_in_every_state() {
    for end in [Reserved, Cancelled, Settled { sequence: 1 }] {
        let mut e = Engine::new(&opening(), 1).unwrap();
        e.reserve(pay("1", "A", "B", 10)).unwrap();
        match end {
            Reserved => {}
            Cancelled => {
                e.cancel("1").unwrap();
            }
            Settled { .. } => {
                e.settle("1").unwrap();
            }
        }
        let events = e.events().to_vec();
        for other in [
            pay("1", "A", "B", 11),
            pay("1", "A", "C", 10),
            pay("1", "C", "B", 10),
            Transfer {
                amount: Money::from_minor(Currency::Kzt, 10),
                ..pay("1", "A", "B", 10)
            },
        ] {
            assert_eq!(e.reserve(other), Err(Error::Conflict));
        }
        assert_eq!(e.status("1"), Some(end));
        assert_eq!(e.events(), events);
    }
}

#[test]
fn invalid_commands_have_no_effect() {
    let mut e = Engine::new(&opening(), 1).unwrap();
    assert_eq!(e.cancel("missing"), Err(Error::UnknownPayment));
    assert_eq!(e.settle("missing"), Err(Error::UnknownPayment));
    for (t, why) in [
        (pay("", "A", "B", 1), LedgerError::InvalidId),
        (pay("1", "A", "D", 1), LedgerError::UnknownAccount),
        (pay("1", "B", "B", 1), LedgerError::SameAccount),
        (pay("1", "B", "C", 0), LedgerError::ZeroAmount),
        (
            Transfer {
                amount: Money::from_minor(Currency::Kzt, 1),
                ..pay("1", "A", "B", 1)
            },
            LedgerError::CurrencyMismatch,
        ),
    ] {
        assert_eq!(e.reserve(t), Err(Error::Ledger(why)));
    }
    assert!(e.events().is_empty());
    assert_eq!(e.reserve(pay("1", "A", "B", 100)), Ok(Reserved));
}

#[test]
fn pending_credits_reserve_headroom_until_cancel_or_settlement() {
    let mut e = Engine::new(
        &[("A", usd(100)), ("B", usd(u64::MAX - 10)), ("C", usd(10))],
        3,
    )
    .unwrap();
    e.reserve(pay("1", "A", "B", 9)).unwrap();
    let t = pay("2", "C", "B", 10);
    assert_eq!(
        e.reserve(t.clone()),
        Err(Error::Ledger(LedgerError::BalanceOverflow))
    );
    assert_eq!(e.balance("C").unwrap().available, usd(10));
    e.cancel("1").unwrap();
    e.reserve(t).unwrap();
    e.settle("2").unwrap();
    assert_eq!(e.balance("B").unwrap().booked, usd(u64::MAX));
}

#[test]
fn rebuild_checks_transitions_and_historical_balances() {
    let mut e = Engine::new(&opening(), 3).unwrap();
    e.reserve(pay("1", "A", "B", 60)).unwrap();
    e.reserve(pay("2", "B", "C", 10)).unwrap();
    e.reserve(pay("3", "A", "C", 40)).unwrap();
    e.settle("2").unwrap();
    e.cancel("3").unwrap();
    let mut copy = Engine::rebuild(&opening(), 3, e.events()).unwrap();
    assert_eq!(copy.status("1"), Some(Reserved));
    assert_eq!(copy.status("3"), Some(Cancelled));
    assert_eq!(copy.settle("2"), Ok(Settled { sequence: 1 }));
    assert_eq!(copy.settle("1"), Ok(Settled { sequence: 2 }));
    assert_eq!(copy.balance("B").unwrap().available, usd(100));
    let mut bad = e.events().to_vec();
    let invalid = |events: &[Event]| {
        assert!(matches!(
            Engine::rebuild(&opening(), 3, events),
            Err(Error::InvalidHistory)
        ))
    };
    invalid(&bad[2..]);
    bad.push(bad[4].clone());
    invalid(&bad);
    bad.pop();
    if let Event::Settled(entry) = &mut bad[3] {
        entry.to_after = usd(11);
    }
    invalid(&bad);
}

#[test]
fn every_decision_order_conserves_money_and_replays() {
    let transfers = [
        pay("1", "A", "B", 60),
        pay("2", "B", "A", 50),
        pay("3", "A", "C", 40),
    ];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        for mask in 0u32..8 {
            let mut e = Engine::new(&opening(), 3).unwrap();
            for t in &transfers {
                e.reserve(t.clone()).unwrap();
            }
            for i in order {
                let id = &transfers[i].id;
                if mask & (1 << i) != 0 {
                    e.settle(id).unwrap();
                } else {
                    e.cancel(id).unwrap();
                }
                let copy = Engine::rebuild(&opening(), 3, e.events()).unwrap();
                assert_eq!(copy.journal(), e.journal());
                let mut total = 0;
                for (name, _) in opening() {
                    let balance = e.balance(name).unwrap();
                    assert_eq!(copy.balance(name), Some(balance));
                    assert_eq!(
                        balance.available.checked_add(balance.reserved),
                        Ok(balance.booked)
                    );
                    total += balance.booked.minor_units();
                }
                assert_eq!(total, 150);
            }
            assert_eq!(e.journal().len(), mask.count_ones() as usize);
            for (name, _) in opening() {
                let b = e.balance(name).unwrap();
                assert_eq!((b.reserved, b.incoming), (usd(0), usd(0)));
            }
        }
    }
}
