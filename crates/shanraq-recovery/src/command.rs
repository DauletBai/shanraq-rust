use super::*;
use shanraq_core::{Currency, MAX_ID_BYTES};
use shanraq_ledger::Reference;
use shanraq_rtgs::Priority::{Normal, Urgent};

// Version 1: opcode, three zero-padded IDs, ISO currency and BE minor units.
// A bounded read never allocates a length taken from disk.
const ID: usize = MAX_ID_BYTES;
const _: () = assert!(ID == 64);
const SHORT: usize = (3 * ID - 64) / 3;
const CCY: usize = 1 + 3 * ID;
pub(super) const SIZE: usize = CCY + 3 + 8;
pub(super) type Record = [u8; SIZE];

/// A single instruction. IDs on decisions refer to the current business day.
#[derive(Debug)]
pub enum Command<'a> {
    Submit(Transfer, Priority),
    Reserve(Transfer),
    /// Normal priority, three IDs up to 42 bytes each plus two digests.
    Referenced(Transfer, Reference),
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

// Validate a vote without materializing three owned strings. Padding must
// be entirely zero beyond the visible identifier, including the two unused
// bytes between short identifiers and the reference digests in opcode 7.
pub(super) fn canonical(record: &Record) -> bool {
    let valid = |field: &[u8]| {
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        field[end..].iter().all(|&b| b == 0)
            && std::str::from_utf8(&field[..end]).is_ok_and(|s| Id::new(s).is_ok())
    };
    match record[0] {
        code @ (1..=3 | 7) => {
            let width = if code == 7 { SHORT } else { ID };
            matches!(&record[CCY..CCY + 3], b"USD" | b"KZT")
                && (code != 7 || record[1 + 3 * SHORT..CCY - 64].iter().all(|&b| b == 0))
                && record[1..1 + 3 * width].chunks_exact(width).all(valid)
        }
        4 | 5 => valid(&record[1..1 + ID]) && record[1 + ID..].iter().all(|&b| b == 0),
        6 => record[1..].iter().all(|&b| b == 0),
        _ => false,
    }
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
            Self::Referenced(t, r) => {
                if [&t.id, &t.from, &t.to].iter().any(|s| s.len() > SHORT) {
                    return Err(Error::InvalidId);
                }
                put(1, &t.id)?;
                put(1 + SHORT, &t.from)?;
                put(1 + 2 * SHORT, &t.to)?;
                buf[CCY - 64..CCY - 32].copy_from_slice(&r.message);
                buf[CCY - 32..CCY].copy_from_slice(&r.envelope);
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
            Self::Referenced(..) => 7,
        };
        Ok(buf)
    }

    pub(super) fn decode(buf: &'a Record) -> Result<Self, Error> {
        let width = if buf[0] == 7 { SHORT } else { ID };
        let field = |i: usize| {
            std::str::from_utf8(&buf[1 + i * width..1 + (i + 1) * width])
                .map(|s| s.trim_end_matches('\0'))
                .map_err(|_| Error::InvalidData)
        };
        match buf[0] {
            code @ (1..=3 | 7) => {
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
                    7 => Self::Referenced(
                        t,
                        Reference {
                            message: buf[CCY - 64..CCY - 32].try_into().unwrap(),
                            envelope: buf[CCY - 32..CCY].try_into().unwrap(),
                        },
                    ),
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
        let binds =
            matches!(&self, Self::Referenced(t, _) if day.references().get(&t.id).is_none());
        let before = match &self {
            Self::Referenced(t, _) => day.status(&t.id),
            Self::Submit(t, _) | Self::Reserve(t) => day.status(&t.id),
            Self::Confirm(id) | Self::Cancel(id) => day.status(id),
            Self::Close => {
                let changed = !day.is_closed();
                return Ok((Outcome::Closed(day.close()?), changed.then_some(record)));
            }
        };
        let status = match self {
            Self::Referenced(t, r) => day.submit_referenced(t, r)?,
            Self::Submit(t, p) => day.submit(t, p)?,
            Self::Reserve(t) => day.reserve(t)?,
            Self::Confirm(id) => day.confirm(id)?,
            Self::Cancel(id) => day.cancel(id)?,
            Self::Close => unreachable!(),
        };
        Ok((
            Outcome::Payment(status),
            (binds || before != Some(status)).then_some(record),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_validation_matches_wire_round_trip() {
        let check = |record: &Record| {
            let legacy =
                matches!(Command::decode(record).and_then(|cmd|cmd.encode()),Ok(r) if r==*record);
            assert_eq!(canonical(record), legacy, "{record:?}");
        };
        for code in 1..=7 {
            let mut record = [0; SIZE];
            record[0] = code;
            if code != 6 {
                record[1] = b'A';
            }
            if matches!(code, 1..=3 | 7) {
                let width = if code == 7 { SHORT } else { ID };
                record[1 + width] = b'B';
                record[1 + 2 * width..1 + 3 * width].fill(b'C');
                record[CCY..CCY + 3].copy_from_slice(b"KZT");
                if code == 7 {
                    record[CCY - 64..CCY].fill(0xff);
                }
            }
            assert!(canonical(&record));
            for i in 0..SIZE {
                for byte in [0, 1, 7, b' ', b'!', b'~', 127, 255] {
                    let mut changed = record;
                    changed[i] = byte;
                    check(&changed);
                }
            }
        }
    }
}
