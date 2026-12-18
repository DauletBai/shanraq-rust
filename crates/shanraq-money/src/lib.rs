//! Nonnegative, currency-tagged values for account balances and payment amounts.

#![no_std]
mod math;
use core::fmt;
pub use math::{DecimalError, Rounding};
#[cfg(test)]
extern crate std;

/// Both supported currencies have 100 minor units per major unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Currency {
    Kzt,
    Usd,
}

impl Currency {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Kzt => "KZT",
            Self::Usd => "USD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Money {
    currency: Currency,
    minor: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoneyError {
    CurrencyMismatch,
    Overflow,
    Underflow,
}

impl fmt::Display for MoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::CurrencyMismatch => "currency mismatch",
            Self::Overflow => "amount exceeds the maximum balance",
            Self::Underflow => "amount would be negative",
        })
    }
}

impl core::error::Error for MoneyError {}

impl Money {
    pub const fn from_minor(currency: Currency, minor: u64) -> Self {
        Self { currency, minor }
    }

    pub const fn currency(self) -> Currency {
        self.currency
    }

    pub const fn minor_units(self) -> u64 {
        self.minor
    }

    pub fn checked_add(self, other: Self) -> Result<Self, MoneyError> {
        self.ensure_currency(other)?;
        let minor = self
            .minor
            .checked_add(other.minor)
            .ok_or(MoneyError::Overflow)?;
        Ok(Self::from_minor(self.currency, minor))
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, MoneyError> {
        self.ensure_currency(other)?;
        let minor = self
            .minor
            .checked_sub(other.minor)
            .ok_or(MoneyError::Underflow)?;
        Ok(Self::from_minor(self.currency, minor))
    }

    fn ensure_currency(self, other: Self) -> Result<(), MoneyError> {
        if self.currency != other.currency {
            return Err(MoneyError::CurrencyMismatch);
        }
        Ok(())
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {}.{:02}",
            self.currency.code(),
            self.minor / 100,
            self.minor % 100
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    #[test]
    fn exact_minor_units_and_formatting() {
        let a = Money::from_minor(Currency::Kzt, 99);
        let b = Money::from_minor(Currency::Kzt, 2);
        let sum = a.checked_add(b).unwrap();
        assert_eq!(sum.minor_units(), 101);
        assert_eq!(sum.currency(), Currency::Kzt);
        assert_eq!(sum.to_string(), "KZT 1.01");
        assert_eq!(sum.checked_sub(b), Ok(a));
        assert_eq!(
            Money::from_minor(Currency::Usd, u64::MAX).to_string(),
            "USD 184467440737095516.15"
        );
    }

    #[test]
    fn arithmetic_rejects_invalid_results() {
        let max = Money::from_minor(Currency::Usd, u64::MAX);
        let one = Money::from_minor(Currency::Usd, 1);
        let other = Money::from_minor(Currency::Kzt, 1);
        assert_eq!(max.checked_add(one), Err(MoneyError::Overflow));
        assert_eq!(one.checked_sub(max), Err(MoneyError::Underflow));
        assert_eq!(one.checked_add(other), Err(MoneyError::CurrencyMismatch));
        assert_eq!(one.checked_sub(other), Err(MoneyError::CurrencyMismatch));
    }
}
