use super::*;
use shanraq_core::Currency;

fn kzt(value: u64) -> Money {
    Money::from_minor(Currency::Kzt, value)
}

fn payment(id: &str, from: &str, to: &str, value: u64) -> Transfer {
    Transfer {
        id: id.into(),
        from: from.into(),
        to: to.into(),
        amount: kzt(value),
    }
}

fn accounts() -> Ledger {
    let mut ledger = Ledger::default();
    ledger.open_account("A", kzt(100)).unwrap();
    ledger.open_account("B", kzt(50)).unwrap();
    ledger
}

#[test]
fn sequential_payments_conserve_value_and_replay_historical_entry() {
    let mut ledger = accounts();
    let first = payment("1", "A", "B", 100);
    assert!(matches!(
        ledger.settle(first.clone()),
        Ok(Outcome::Settled(_))
    ));
    let original = ledger.journal()[0].clone();
    assert_eq!((original.from_after, original.to_after), (kzt(0), kzt(150)));
    assert_eq!(
        original.to_string(),
        "#1 1 | debit A KZT 1.00 | credit B KZT 1.00 | closing A KZT 0.00, B KZT 1.50"
    );
    ledger.settle(payment("2", "B", "A", 40)).unwrap();
    assert_eq!(ledger.settle(first), Ok(Outcome::Replayed(&original)));
    assert_eq!(ledger.journal().len(), 2);
    assert_eq!(ledger.journal()[1].sequence, 2);
    assert_eq!(ledger.balance("A"), Some(kzt(40)));
    assert_eq!(ledger.balance("B"), Some(kzt(110)));
    for entry in ledger.journal() {
        assert_eq!(entry.from_after.checked_add(entry.to_after), Ok(kzt(150)));
    }
}

#[test]
fn failures_preserve_all_state_and_allow_retry_of_rejected_id() {
    use LedgerError::*;
    let mut ledger = accounts();
    ledger.open_account("MAX", kzt(u64::MAX)).unwrap();
    ledger
        .open_account("USD", Money::from_minor(Currency::Usd, 10))
        .unwrap();
    ledger.settle(payment("1", "A", "B", 1)).unwrap();
    let balances = ledger.balances.clone();
    let journal = ledger.journal.clone();
    let index = ledger.by_id.clone();
    assert_eq!(ledger.open_account("A", kzt(0)), Err(DuplicateAccount));
    assert_eq!(ledger.open_account("", kzt(0)), Err(InvalidId));
    for (transfer, error) in [
        (payment("1", "A", "B", 2), IdConflict),
        (payment("1", "B", "A", 1), IdConflict),
        (payment("2\n", "A", "B", 1), InvalidId),
        (payment("2", "A", "A", 1), SameAccount),
        (payment("2", "A", "B", 0), ZeroAmount),
        (payment("2", "A", "C", 1), UnknownAccount),
        (payment("2", "A", "B", 100), InsufficientFunds),
        (payment("2", "A", "MAX", 1), BalanceOverflow),
        (payment("2", "A", "USD", 1), CurrencyMismatch),
        (payment("2", "USD", "B", 1), CurrencyMismatch),
    ] {
        assert_eq!(ledger.settle(transfer), Err(error));
        assert_eq!(ledger.balances, balances);
        assert_eq!(ledger.journal, journal);
        assert_eq!(ledger.by_id, index);
    }
    assert!(matches!(
        ledger.settle(payment("2", "A", "B", 99)),
        Ok(Outcome::Settled(_))
    ));
}

#[test]
fn rebuild_verifies_history_and_restores_duplicate_detection() {
    let opening = [("A", kzt(100)), ("B", kzt(50))];
    let mut source = accounts();
    let first = payment("first", "A", "B", 30);
    source.settle(first.clone()).unwrap();
    source.settle(payment("second", "B", "A", 10)).unwrap();
    let entries = source.journal();
    let mut rebuilt = Ledger::rebuild(&opening, entries).unwrap();
    assert_eq!(rebuilt.settle(first), Ok(Outcome::Replayed(&entries[0])));
    assert_eq!(rebuilt.balances, source.balances);
    assert_eq!(rebuilt.journal(), entries);
    for corrupted in [
        vec![entries[1].clone()],
        vec![entries[0].clone(), entries[0].clone()],
        vec![JournalEntry {
            from_after: kzt(0),
            ..entries[0].clone()
        }],
        vec![JournalEntry {
            sequence: 2,
            ..entries[0].clone()
        }],
    ] {
        assert_eq!(
            Ledger::rebuild(&opening, &corrupted).unwrap_err(),
            LedgerError::InvalidJournal
        );
    }
}

#[test]
fn every_small_transfer_preserves_value_or_leaves_the_ledger_unchanged() {
    for a in 0..=20 {
        for amount in 0..=21 {
            let opening = [("A", kzt(a)), ("B", kzt(20 - a))];
            let mut ledger = Ledger::rebuild(&opening, &[]).unwrap();
            let transfer = payment("test", "A", "B", amount);
            let result = ledger.settle(transfer.clone());
            if amount == 0 || amount > a {
                let error = if amount == 0 {
                    LedgerError::ZeroAmount
                } else {
                    LedgerError::InsufficientFunds
                };
                assert_eq!(result, Err(error));
                assert!(ledger.journal().is_empty());
                assert_eq!(ledger.balance("A"), Some(kzt(a)));
            } else {
                assert!(matches!(result, Ok(Outcome::Settled(_))));
                assert!(matches!(ledger.settle(transfer), Ok(Outcome::Replayed(_))));
                assert_eq!(ledger.journal().len(), 1);
                assert_eq!(ledger.balance("A"), Some(kzt(a - amount)));
            }
            let sum = ledger
                .balance("A")
                .unwrap()
                .checked_add(ledger.balance("B").unwrap());
            assert_eq!(sum, Ok(kzt(20)));
        }
    }
}

#[test]
fn failed_commit_is_invisible_and_replays_never_commit() {
    let mut ledger = accounts();
    let instruction = payment("p", "A", "B", 40);
    assert_eq!(
        ledger.settle_with(instruction.clone(), |_| Err(LedgerError::InvalidJournal)),
        Err(LedgerError::InvalidJournal)
    );
    assert_eq!(ledger.balance("A"), Some(kzt(100)));
    assert_eq!(ledger.balance("B"), Some(kzt(50)));
    assert!(ledger.journal().is_empty());
    ledger.settle(instruction.clone()).unwrap();
    let skip = |_: &JournalEntry| -> Result<(), LedgerError> { panic!("unexpected commit") };
    assert!(matches!(
        ledger.settle_with(instruction, skip),
        Ok(Outcome::Replayed(_))
    ));
    assert_eq!(
        ledger.settle_with(payment("x", "A", "B", 61), skip),
        Err(LedgerError::InsufficientFunds)
    );
    assert_eq!(ledger.journal().len(), 1);
}

#[test]
fn legs_reconcile_every_account_and_currency() {
    let mut ledger = accounts();
    let mut balances = [100, 50];
    for n in 0..1000 {
        let (i, j) = if n % 2 == 0 { (0, 1) } else { (1, 0) };
        let names = ["A", "B"];
        let value = (n / 2) % 100 + 1;
        ledger
            .settle(payment(&n.to_string(), names[i], names[j], value))
            .unwrap();
        let [debit, credit] = ledger.journal().last().unwrap().legs();
        assert_eq!((debit.side, credit.side), (Side::Debit, Side::Credit));
        assert_eq!((debit.account, credit.account), (names[i], names[j]));
        assert_eq!(debit.amount, credit.amount);
        balances[i] -= debit.amount.minor_units();
        balances[j] += credit.amount.minor_units();
        assert_eq!(debit.balance_after, kzt(balances[i]));
        assert_eq!(credit.balance_after, kzt(balances[j]));
        assert_eq!(balances[0] + balances[1], 150);
    }
}
