use roxmltree::{Document, Node, ParsingOptions};
use shanraq_core::{Currency, Money};
use time::{Date, Time};

pub const MAX_XML: usize = 8192;
const NS: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.009.001.08";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub message: String,
    pub created: String,
    pub end_to_end: String,
    pub transaction: String,
    pub debtor: String,
    pub creditor: String,
    pub amount: Money,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    Size,
    Xml,
    Structure,
    Reference,
    Timestamp,
    Settlement,
    Amount,
    Institution,
}
impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Size => "XML exceeds profile limit",
            Self::Xml => "invalid or unsupported XML",
            Self::Structure => "unexpected pacs.009 structure",
            Self::Reference => "invalid reference",
            Self::Timestamp => "expected a UTC timestamp with second precision",
            Self::Settlement => "expected one CLRG instruction",
            Self::Amount => "invalid settlement amount or currency",
            Self::Institution => "invalid institution identifier",
        })
    }
}
impl std::error::Error for Invalid {}

// Match immediate children in schema order, never a descendant search.
// This rejects duplicate fields, foreign elements and hidden instructions.
fn fields<'a, 'i, const N: usize>(
    node: Node<'a, 'i>,
    names: [&str; N],
) -> Result<[Node<'a, 'i>; N], Invalid> {
    if node.attributes().len() != 0 {
        return Err(Invalid::Structure);
    }
    let mut children = node.children().filter(|n| {
        !(n.is_text()
            && n.text()
                .unwrap_or("")
                .trim_matches([' ', '\r', '\n', '\t'])
                .is_empty())
    });
    let mut result = [node; N];
    for (i, name) in names.iter().enumerate() {
        let child = children.next().ok_or(Invalid::Structure)?;
        if !child.has_tag_name((NS, *name)) {
            return Err(Invalid::Structure);
        }
        result[i] = child;
    }
    if children.next().is_some() {
        return Err(Invalid::Structure);
    }
    Ok(result)
}

fn value<'a>(node: Node<'a, '_>) -> Result<&'a str, Invalid> {
    if node.attributes().len() != 0 || node.children().count() != 1 {
        return Err(Invalid::Structure);
    }
    node.text().ok_or(Invalid::Structure)
}

fn reference(node: Node<'_, '_>) -> Result<String, Invalid> {
    let text = value(node)?;
    if !(1..=35).contains(&text.len())
        || !text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return Err(Invalid::Reference);
    }
    Ok(text.into())
}

pub(crate) fn bic(s: &str) -> bool {
    matches!(s.len(), 8 | 11)
        && s.is_ascii()
        && s[..6].bytes().all(|c| c.is_ascii_uppercase())
        && s[6..]
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}
fn bank(node: Node<'_, '_>) -> Result<String, Invalid> {
    let [id] = fields(node, ["FinInstnId"])?;
    let [code] = fields(id, ["BICFI"])?;
    let s = value(code)?;
    if !bic(s) {
        return Err(Invalid::Institution);
    }
    Ok(s.into())
}
fn timestamp(s: &str) -> Option<()> {
    if s.len() != 20
        || !s.is_ascii()
        || s.as_bytes()
            .iter()
            .zip(b"0000-00-00T00:00:00Z")
            .any(|(a, b)| {
                if *b == b'0' {
                    !a.is_ascii_digit()
                } else {
                    a != b
                }
            })
    {
        return None;
    }
    let year = s[..4].parse().ok()?;
    if year == 0 {
        return None;
    }
    Date::from_calendar_date(
        year,
        s[5..7].parse::<u8>().ok()?.try_into().ok()?,
        s[8..10].parse().ok()?,
    )
    .ok()?;
    Time::from_hms(
        s[11..13].parse().ok()?,
        s[14..16].parse().ok()?,
        s[17..19].parse().ok()?,
    )
    .ok()?;
    Some(())
}

fn amount(node: Node<'_, '_>) -> Result<Money, Invalid> {
    if node.attributes().len() != 1 || node.children().count() != 1 {
        return Err(Invalid::Structure);
    }
    let attr = node.attributes().next().ok_or(Invalid::Structure)?;
    if attr.name() != "Ccy" || attr.namespace().is_some() {
        return Err(Invalid::Structure);
    }
    let currency = match attr.value() {
        "KZT" => Currency::Kzt,
        "USD" => Currency::Usd,
        _ => return Err(Invalid::Amount),
    };
    let text = node.text().ok_or(Invalid::Amount)?;
    if text.bytes().filter(u8::is_ascii_digit).count() > 18 {
        return Err(Invalid::Amount);
    }
    let money = Money::from_decimal(currency, text).map_err(|_| Invalid::Amount)?;
    if money.minor_units() == 0 {
        return Err(Invalid::Amount);
    }
    Ok(money)
}

/// Parse the single-instruction Shanraq profile. No network or schema loading.
pub fn parse(bytes: &[u8]) -> Result<Payment, Invalid> {
    if bytes.len() > MAX_XML {
        return Err(Invalid::Size);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Invalid::Xml)?;
    let body = text
        .strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>")
        .unwrap_or(text);
    if body.contains("<!") || body.contains("<?") || body.contains('&') {
        return Err(Invalid::Xml);
    }
    let doc = Document::parse_with_options(
        body,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 128,
            ..Default::default()
        },
    )
    .map_err(|_| Invalid::Xml)?;
    let root = doc.root_element();
    if !root.has_tag_name((NS, "Document")) {
        return Err(Invalid::Structure);
    }
    let [transfer] = fields(root, ["FICdtTrf"])?;
    let [header, tx] = fields(transfer, ["GrpHdr", "CdtTrfTxInf"])?;
    let [message, created, count, settlement] =
        fields(header, ["MsgId", "CreDtTm", "NbOfTxs", "SttlmInf"])?;
    let [method] = fields(settlement, ["SttlmMtd"])?;
    if value(count)? != "1" || value(method)? != "CLRG" {
        return Err(Invalid::Settlement);
    }
    let created = value(created)?;
    timestamp(created).ok_or(Invalid::Timestamp)?;
    let [ids, money, debit, credit] = fields(tx, ["PmtId", "IntrBkSttlmAmt", "Dbtr", "Cdtr"])?;
    let [end, txid] = fields(ids, ["EndToEndId", "TxId"])?;
    Ok(Payment {
        message: reference(message)?,
        created: created.into(),
        end_to_end: reference(end)?,
        transaction: reference(txid)?,
        debtor: bank(debit)?,
        creditor: bank(credit)?,
        amount: amount(money)?,
    })
}
