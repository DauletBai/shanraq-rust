use super::*;
use shanraq_core::{Currency, MAX_ID_BYTES};
use shanraq_rtgs::Priority::{Normal, Urgent};

// Version 1: opcode, three zero-padded IDs, ISO currency and BE minor units.
// A bounded read never allocates a length taken from disk.
const ID: usize = MAX_ID_BYTES;
const _: () = assert!(ID == 64);
const CCY: usize = 1 + 3 * ID;
pub(super) const SIZE: usize = CCY + 3 + 8;
pub(super) type Record = [u8; SIZE];

/// A single instruction. IDs on decisions refer to the current business day.
#[derive(Debug)]
pub enum Command<'a> {
    Submit(Transfer, Priority),
    Reserve(Transfer),
    Confirm(&'a str),
    Cancel(&'a str),
    Close,
}

/// State observed immediately after this instruction, before any later commands.
#[derive(Debug)]
pub enum Outcome {
    Payment(Status),
    Closed(Report),
}

impl<'a> Command<'a> {
    // Encode only validated identifiers. In particular a retry with an overlong
    // or ambiguous ID must not get truncated to a previously accepted one.
    pub(super) fn encode(&self) -> Result<Record, Error> {
        let mut buf = [0; SIZE];
        let mut put = |offset: usize, id: &str| -> Result<(), Error> {
            Id::new(id).map_err(|_| Error::InvalidId)?;
            buf[offset..offset + id.len()].copy_from_slice(id.as_bytes());
            Ok(())
        };
        match self {
            Self::Submit(t, _) | Self::Reserve(t) => {
                put(1, &t.id)?;
                put(1 + ID, &t.from)?;
                put(1 + 2 * ID, &t.to)?;
                buf[CCY..CCY + 3].copy_from_slice(t.amount.currency().code().as_bytes());
                buf[CCY + 3..].copy_from_slice(&t.amount.minor_units().to_be_bytes());
            }
            Self::Confirm(id) | Self::Cancel(id) => put(1, id)?,
            Self::Close => {}
        }
        buf[0] = match self {
            Self::Submit(_, Urgent) => 1,
            Self::Submit(_, Normal) => 2,
            Self::Reserve(_) => 3,
            Self::Confirm(_) => 4,
            Self::Cancel(_) => 5,
            Self::Close => 6,
        };
        Ok(buf)
    }

    pub(super) fn decode(buf: &'a Record) -> Result<Self, Error> {
        let field = |i: usize| {
            std::str::from_utf8(&buf[1 + i * ID..1 + (i + 1) * ID])
                .map(|s| s.trim_end_matches('\0'))
                .map_err(|_| Error::InvalidData)
        };
        match buf[0] {
            code @ 1..=3 => {
                let currency = match &buf[CCY..CCY + 3] {
                    b"USD" => Currency::Usd,
                    b"KZT" => Currency::Kzt,
                    _ => return Err(Error::InvalidData),
                };
                let amount = u64::from_be_bytes(buf[CCY + 3..].try_into().unwrap());
                let t = Transfer {
                    id: field(0)?.into(),
                    from: field(1)?.into(),
                    to: field(2)?.into(),
                    amount: Money::from_minor(currency, amount),
                };
                Ok(match code {
                    1 => Self::Submit(t, Urgent),
                    2 => Self::Submit(t, Normal),
                    _ => Self::Reserve(t),
                })
            }
            4 => Ok(Self::Confirm(field(0)?)),
            5 => Ok(Self::Cancel(field(0)?)),
            6 => Ok(Self::Close),
            _ => Err(Error::InvalidData),
        }
    }

    pub(super) fn apply(self, day: &mut Day) -> Result<(Outcome, Option<Record>), Error> {
        let record = self.encode()?;
        let before = match &self {
            Self::Submit(t, _) | Self::Reserve(t) => day.status(&t.id),
            Self::Confirm(id) | Self::Cancel(id) => day.status(id),
            Self::Close => {
                let changed = !day.is_closed();
                return Ok((Outcome::Closed(day.close()?), changed.then_some(record)));
            }
        };
        let status = match self {
            Self::Submit(t, p) => day.submit(t, p)?,
            Self::Reserve(t) => day.reserve(t)?,
            Self::Confirm(id) => day.confirm(id)?,
            Self::Cancel(id) => day.cancel(id)?,
            Self::Close => unreachable!(),
        };
        Ok((
            Outcome::Payment(status),
            (before != Some(status)).then_some(record),
        ))
    }
}
