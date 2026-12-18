//! Base-10 input and explicit rounding for nonnegative two-decimal amounts.
use super::{Currency, Money, MoneyError};
use core::{fmt, num::NonZeroU64};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Down,
    Up,
    /// Round to the nearest minor unit, choosing the even one on a tie.
    HalfEven,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalError {
    Invalid,
    Overflow,
}

impl fmt::Display for DecimalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "expected unsigned decimal digits with up to two fractional digits",
            Self::Overflow => "amount exceeds the maximum balance",
        })
    }
}
impl core::error::Error for DecimalError {}

impl Money {
    /// Parse major units exactly. Reject signs, spaces, exponents and excess precision.
    pub fn from_decimal(currency: Currency, text: &str) -> Result<Self, DecimalError> {
        let (whole, fraction) = match text.split_once('.') {
            Some((whole, fraction)) if (1..=2).contains(&fraction.len()) => (whole, fraction),
            Some(_) => return Err(DecimalError::Invalid),
            None => (text, ""),
        };
        if whole.is_empty()
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err(DecimalError::Invalid);
        }
        let digits = whole
            .bytes()
            .chain(fraction.bytes())
            .chain([b'0'; 2].into_iter().skip(fraction.len()));
        let mut minor = 0u64;
        for digit in digits {
            minor = minor
                .checked_mul(10)
                .and_then(|n| n.checked_add(u64::from(digit - b'0')))
                .ok_or(DecimalError::Overflow)?;
        }
        Ok(Self::from_minor(currency, minor))
    }

    /// Compute amount * numerator / denominator and round once, in minor units.
    /// A nonzero denominator is required at the type boundary.
    pub fn checked_ratio(
        self,
        numerator: u64,
        denominator: NonZeroU64,
        rule: Rounding,
    ) -> Result<Self, MoneyError> {
        let product = u128::from(self.minor) * u128::from(numerator);
        let divisor = u128::from(denominator.get());
        let (q, r) = (product / divisor, product % divisor);
        let increment = match rule {
            Rounding::Down => false,
            Rounding::Up => r != 0,
            Rounding::HalfEven => r * 2 > divisor || (r * 2 == divisor && q % 2 == 1),
        };
        let minor = u64::try_from(q + u128::from(increment)).map_err(|_| MoneyError::Overflow)?;
        Ok(Self::from_minor(self.currency, minor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Rounding::*;
    use std::string::ToString;

    #[test]
    fn decimal_boundary_and_round_trip() {
        for currency in [Currency::Kzt, Currency::Usd] {
            for n in [0, 1, 9, 10, 99, 100, 12345, u64::MAX] {
                let value = Money::from_minor(currency, n);
                assert_eq!(
                    Money::from_decimal(currency, &value.to_string()[4..]),
                    Ok(value)
                );
            }
            for (text, n) in [("1", 100), ("1.1", 110), ("0.09", 9)] {
                assert_eq!(
                    Money::from_decimal(currency, text),
                    Ok(Money::from_minor(currency, n))
                );
            }
            for text in [
                "", ".", "1.", "1.001", "1,00", "-1", "+1", ".9", " 1", "1 ", "1e2", "1.2.", "١",
            ] {
                assert_eq!(
                    Money::from_decimal(currency, text),
                    Err(DecimalError::Invalid)
                );
            }
            assert_eq!(
                Money::from_decimal(currency, "184467440737095516.16"),
                Err(DecimalError::Overflow)
            );
        }
    }

    #[test]
    fn rates_do_not_overflow_intermediate_or_double_round() {
        let usd = |n| Money::from_minor(Currency::Usd, n);
        let ratio = |amount, num, den, rule| {
            usd(amount).checked_ratio(num, NonZeroU64::new(den).unwrap(), rule)
        };
        for (n, expected) in [(1, 0), (3, 2), (5, 2), (7, 4)] {
            assert_eq!(ratio(n, 1, 2, HalfEven), Ok(usd(expected)));
        }
        assert_eq!(ratio(10001, 125, 10000, Down), Ok(usd(125)));
        assert_eq!(ratio(10001, 125, 10000, Up), Ok(usd(126)));
        assert_eq!(ratio(10000, 125, 10000, Up), Ok(usd(125)));
        assert_eq!(ratio(10001, 125, 10000, HalfEven), Ok(usd(125)));
        assert_eq!(ratio(2, 1, 3, HalfEven), Ok(usd(1)));
        assert_eq!(
            ratio(u64::MAX, u64::MAX, u64::MAX, HalfEven),
            Ok(usd(u64::MAX))
        );
        assert_eq!(ratio(u64::MAX, 2, 1, Down), Err(MoneyError::Overflow));
    }
}
