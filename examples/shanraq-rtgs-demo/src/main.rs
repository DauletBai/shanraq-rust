use shanraq_ledger::{Ledger, LedgerError, Outcome, Transfer};
use shanraq_money::{Currency, Money};

const A: &str = "BANK-A";
const B: &str = "BANK-B";

fn kzt(minor: u64) -> Money {
    Money::from_minor(Currency::Kzt, minor)
}

fn payment(id: &str, amount: Money) -> Transfer {
    Transfer {
        id: id.into(),
        from: A.into(),
        to: B.into(),
        amount,
    }
}

fn balances(ledger: &Ledger, label: &str, csv: bool) -> Result<Money, LedgerError> {
    let a = ledger.balance(A).ok_or(LedgerError::UnknownAccount)?;
    let b = ledger.balance(B).ok_or(LedgerError::UnknownAccount)?;
    let total = a.checked_add(b)?;
    if csv {
        // Only fixed scenario labels and Money values are emitted.
        println!("{label},{a},{b},{total},{}", ledger.journal().len());
    } else {
        println!("{label} | Bank A {a} | Bank B {b} | total {total}");
    }
    Ok(total)
}

fn main() -> Result<(), LedgerError> {
    let csv = std::env::args().nth(1).as_deref() == Some("--csv");
    if csv {
        println!("event,bank_a,bank_b,total,postings");
    } else {
        println!("Shanraq RTGS demo | synthetic participants | in memory");
    }
    let accounts = [(A, kzt(100_000)), (B, kzt(50_000))];
    let mut ledger = Ledger::rebuild(&accounts, &[])?;
    let opening = balances(&ledger, "Opening", csv)?;

    let first = payment("PAY-001", kzt(25_000));
    let second = payment("PAY-002", kzt(90_000));
    for (transfer, expected) in [
        (first.clone(), "Settled"),
        (first, "Replayed"),
        (second, "Rejected"),
    ] {
        let result = match ledger.settle(transfer.clone()) {
            Ok(Outcome::Settled(_)) => "Settled",
            Ok(Outcome::Replayed(_)) => "Replayed",
            Err(LedgerError::InsufficientFunds) => "Rejected",
            Err(error) => return Err(error),
        };
        assert_eq!(result, expected);
        let label = format!("{result} {} · {}", transfer.id, transfer.amount);
        let total = balances(&ledger, &label, csv)?;
        assert_eq!(total, opening);
        assert_eq!(ledger.journal().len(), 1);
        assert_eq!(ledger.balance(A), Some(kzt(75_000)));
        assert_eq!(ledger.balance(B), Some(kzt(75_000)));
    }

    let rebuilt = Ledger::rebuild(&accounts, ledger.journal())?;
    assert_eq!(ledger.balance(A), rebuilt.balance(A));
    assert_eq!(ledger.balance(B), rebuilt.balance(B));
    if !csv {
        println!("Journal | {} entry", ledger.journal().len());
        for entry in ledger.journal() {
            println!("{entry}");
        }
    }
    Ok(())
}
