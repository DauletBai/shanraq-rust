//! Deterministic rules shared by the ledger and its adapters.
//! No allocation, clocks, storage, locks or network operations.
#![no_std]

use core::fmt;
pub use shanraq_money::{Currency, DecimalError, Money, MoneyError, Rounding};

pub const MAX_ID_BYTES: usize = 64;

/// A borrowed, case-sensitive identifier. No trimming or normalization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id<'a>(&'a str);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidId;

impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "expected 1 to {MAX_ID_BYTES} visible ASCII bytes")
    }
}

impl core::error::Error for InvalidId {}

impl<'a> Id<'a> {
    pub fn new(text: &'a str) -> Result<Self, InvalidId> {
        if text.is_empty()
            || text.len() > MAX_ID_BYTES
            || !text.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(InvalidId);
        }
        Ok(Self(text))
    }

    pub const fn as_str(self) -> &'a str {
        self.0
    }
}

/// A preview of both balances. Applying the result is the ledger's responsibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Posting {
    debit_after: Money,
    credit_after: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostingError {
    ZeroAmount,
    Arithmetic(MoneyError),
}

impl fmt::Display for PostingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroAmount => f.write_str("amount must be positive"),
            Self::Arithmetic(error) => error.fmt(f),
        }
    }
}
impl core::error::Error for PostingError {}

impl Posting {
    /// Check the debit and credit in minor units without changing either input.
    pub fn check(debit: Money, credit: Money, amount: Money) -> Result<Self, PostingError> {
        if amount.minor_units() == 0 {
            return Err(PostingError::ZeroAmount);
        }
        let debit_after = debit
            .checked_sub(amount)
            .map_err(PostingError::Arithmetic)?;
        let credit_after = credit
            .checked_add(amount)
            .map_err(PostingError::Arithmetic)?;
        Ok(Self {
            debit_after,
            credit_after,
        })
    }

    pub const fn balances(self) -> (Money, Money) {
        (self.debit_after, self.credit_after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers_are_borrowed_and_exact() {
        let text = "A-01";
        assert!(core::ptr::eq(Id::new(text).unwrap().as_str(), text));
        assert_ne!(Id::new(text), Id::new("a-01"));
        for invalid in ["", " a", "x y", "é", "a\n", "\u{7f}"] {
            assert_eq!(Id::new(invalid), Err(InvalidId));
        }
        for n in [MAX_ID_BYTES, MAX_ID_BYTES + 1] {
            let bytes = [b'X'; MAX_ID_BYTES + 1];
            assert_eq!(
                Id::new(core::str::from_utf8(&bytes[..n]).unwrap()).is_ok(),
                n == MAX_ID_BYTES
            );
        }
    }

    #[test]
    fn both_sides_checked_before_a_result_exists() {
        let usd = |n| Money::from_minor(Currency::Usd, n);
        let kzt = Money::from_minor(Currency::Kzt, 1);
        assert_eq!(
            Posting::check(usd(9), usd(5), usd(4)).unwrap().balances(),
            (usd(5), usd(9))
        );
        assert_eq!(
            Posting::check(usd(9), usd(5), usd(0)),
            Err(PostingError::ZeroAmount)
        );
        for (a, b, error) in [
            (usd(0), usd(1), MoneyError::Underflow),
            (usd(1), usd(u64::MAX), MoneyError::Overflow),
            (usd(1), kzt, MoneyError::CurrencyMismatch),
        ] {
            assert_eq!(
                Posting::check(a, b, usd(1)),
                Err(PostingError::Arithmetic(error))
            );
        }
    }
}
