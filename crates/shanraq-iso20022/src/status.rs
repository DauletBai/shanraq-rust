use crate::Payment;
use shanraq_ledger::LedgerError;
use shanraq_runtime::Receipt;
use std::time::{SystemTime, UNIX_EPOCH};
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Settled(Receipt),
    Rejected(LedgerError),
}

#[derive(Debug)]
pub struct Report {
    pub status: Status,
    pub xml: String,
}
impl Report {
    pub(crate) fn new(p: &Payment, serial: u64, status: Status) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let t = OffsetDateTime::from_unix_timestamp(now.as_secs() as i64)
            .unwrap_or(OffsetDateTime::UNIX_EPOCH);
        let created = format!(
            "{}T{:02}:{:02}:{:02}Z",
            t.date(),
            t.hour(),
            t.minute(),
            t.second()
        );
        let id = format!("S-{:x}-{serial:x}", now.as_millis());
        let (code, reason) = match status {
            Status::Settled(_) => ("ACSC", ""),
            Status::Rejected(e) => (
                "RJCT",
                match e {
                    LedgerError::InsufficientFunds => "<Cd>AM04</Cd>",
                    LedgerError::IdConflict => "<Cd>AM05</Cd>",
                    LedgerError::CurrencyMismatch => "<Prtry>CurrencyMismatch</Prtry>",
                    LedgerError::BalanceOverflow => "<Prtry>BalanceOverflow</Prtry>",
                    _ => "<Prtry>LedgerRejected</Prtry>",
                },
            ),
        };
        let reason = if reason.is_empty() {
            String::new()
        } else {
            format!("<StsRsnInf><Rsn>{reason}</Rsn></StsRsnInf>")
        };
        // All interpolated references passed the narrow ASCII allowlist in parse.
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:pacs.002.001.10">
  <FIToFIPmtStsRpt>
    <GrpHdr><MsgId>{id}</MsgId><CreDtTm>{created}</CreDtTm></GrpHdr>
    <OrgnlGrpInfAndSts>
      <OrgnlMsgId>{}</OrgnlMsgId>
      <OrgnlMsgNmId>pacs.009.001.08</OrgnlMsgNmId>
      <OrgnlCreDtTm>{}</OrgnlCreDtTm>
    </OrgnlGrpInfAndSts>
    <TxInfAndSts>
      <OrgnlEndToEndId>{}</OrgnlEndToEndId>
      <OrgnlTxId>{}</OrgnlTxId>
      <TxSts>{code}</TxSts>{reason}
    </TxInfAndSts>
  </FIToFIPmtStsRpt>
</Document>
"#,
            p.message, p.created, p.end_to_end, p.transaction
        );
        Self { status, xml }
    }
}
