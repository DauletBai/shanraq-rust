use shanraq_core::{
    Currency::{self, Kzt, Usd},
    Money,
};
use shanraq_iso20022::{Engine, Invalid, MAX_XML, Status, parse};
use shanraq_ledger::LedgerError;
use shanraq_security::{Error, Grant, Role, Service, audit::Decision};

const INPUT: &str = include_str!("../fixtures/transfer.xml");
const NS: &str = "urn:iso:std:iso:20022:tech:xsd:pacs.002.001.10";

fn engine(currency: Currency, limit: usize) -> Engine {
    let grants = vec![
        Grant::new(
            "op",
            Role::Operator {
                from: "A".into(),
                to: "B".into(),
            },
            &"a".repeat(64),
        )
        .unwrap(),
        Grant::new("read", Role::Reader, &"b".repeat(64)).unwrap(),
        Grant::new("audit", Role::Auditor, &"c".repeat(64)).unwrap(),
    ];
    let service = Service::new(
        &[
            ("A", Money::from_minor(currency, 100_000)),
            ("B", Money::from_minor(currency, 50_000)),
        ],
        limit,
        grants,
        64,
    )
    .unwrap();
    Engine::new(service, &[("SNAAKZK0", "A"), ("SNBBKZK0", "B")]).unwrap()
}

#[test]
fn namespace_and_exact_amount() {
    let payment = parse(INPUT.as_bytes()).unwrap();
    assert_eq!(payment.amount, Money::from_minor(Kzt, 25_000));
    let prefixed = INPUT
        .replace(
            "<GrpHdr>",
            r#"<p:GrpHdr xmlns:p="urn:iso:std:iso:20022:tech:xsd:pacs.009.001.08">"#,
        )
        .replace("</GrpHdr>", "</p:GrpHdr>");
    assert_eq!(parse(prefixed.as_bytes()), Ok(payment));
    for (value, minor) in [("0.01", 1), ("10.1", 1010), ("100", 10000)] {
        assert_eq!(
            parse(INPUT.replace("250.00", value).as_bytes())
                .unwrap()
                .amount
                .minor_units(),
            minor
        );
    }
}

#[test]
fn strict_profile_rejects_ambiguous_or_unsafe_messages() {
    for (from, to) in [
        ("pacs.009.001.08", "pacs.009.001.09"),
        ("<Dbtr>", r#"<Dbtr xmlns="urn:other">"#),
        ("<MsgId>", "<MsgId>OTHER</MsgId><MsgId>"),
        ("<PmtId>", "<PmtId extra='1'>"),
        ("<CdtTrfTxInf>", "<CdtTrfTxInf/><CdtTrfTxInf>"),
        ("<GrpHdr>", "<GrpHdr>text"),
        ("<TxId>PAY-001</TxId>", ""),
        ("<NbOfTxs>1", "<NbOfTxs>2"),
        ("CLRG", "INDA"),
        (
            "<MsgId>MSG-001</MsgId>",
            "<CreDtTm>2026-12-18T04:00:00Z</CreDtTm>",
        ),
        ("SNAAKZK0", "sNAAKZK0"),
        ("MSG-001", "bad id"),
        ("PAY-001", "012345678901234567890123456789012345"),
        ("2026-12-18", "2026-02-29"),
        ("04:00:00Z", "24:00:00Z"),
        ("04:00:00Z", "04:00:00"),
        ("Ccy=", "xmlns:p='urn:other' p:Ccy="),
        ("KZT", "EUR"),
        ("MSG-001", "&#65;"),
        ("<Document", "<!DOCTYPE Document><Document"),
        ("<Document", "<?test x?><Document"),
        ("<GrpHdr>", "<GrpHdr><!--test-->"),
    ] {
        assert_ne!(INPUT.replace(from, to), INPUT);
        assert!(parse(INPUT.replace(from, to).as_bytes()).is_err(), "{to}");
    }
    for amount in [
        "0",
        "-1",
        "1.005",
        "01.",
        "1e2",
        "1,00",
        "1234567890123456789",
        "184467440737095517",
    ] {
        assert_eq!(
            parse(INPUT.replace("250.00", amount).as_bytes()),
            Err(Invalid::Amount),
            "{amount}"
        );
    }
    assert_eq!(parse(&[0xff]), Err(Invalid::Xml));
    assert_eq!(parse(&[b'x'; MAX_XML + 1]), Err(Invalid::Size));
    assert_eq!(
        parse(INPUT.replace("<GrpHdr>", &"<x/>".repeat(140)).as_bytes()),
        Err(Invalid::Xml)
    );
}

#[test]
fn status_binds_references_and_replays_only_the_original() {
    let mut db = engine(Kzt, 5);
    let op = "a".repeat(64);
    let first = db.submit(Some(&op), INPUT.as_bytes()).unwrap();
    let doc = roxmltree::Document::parse(&first.xml).unwrap();
    for (tag, text) in [
        ("OrgnlMsgId", "MSG-001"),
        ("OrgnlMsgNmId", "pacs.009.001.08"),
        ("OrgnlEndToEndId", "E2E-001"),
        ("OrgnlTxId", "PAY-001"),
        ("TxSts", "ACSC"),
    ] {
        assert_eq!(
            doc.descendants()
                .find(|n| n.has_tag_name((NS, tag)))
                .unwrap()
                .text(),
            Some(text)
        );
    }
    let Status::Settled(mut receipt) = first.status else {
        panic!()
    };
    assert_eq!(receipt.sequence, 1);
    assert!(!receipt.replayed);
    receipt.replayed = true;
    let retry = db.submit(Some(&op), INPUT.as_bytes()).unwrap();
    assert_ne!(first.xml, retry.xml);
    assert_eq!(retry.status, Status::Settled(receipt));
    for (from, to) in [
        ("MSG-001", "MSG-002"),
        ("PAY-001", "PAY-002"),
        ("E2E-001", "NEW"),
        ("250.00", "1.00"),
        ("2026", "2027"),
    ] {
        let report = db
            .submit(Some(&op), INPUT.replace(from, to).as_bytes())
            .unwrap();
        assert_eq!(report.status, Status::Rejected(LedgerError::IdConflict));
        assert!(report.xml.contains("<TxSts>RJCT</TxSts>") && report.xml.contains("<Cd>AM05</Cd>"));
    }
    let view = db.balances(Some(&"b".repeat(64)), "A", "B").unwrap();
    assert_eq!(
        (
            view.first.minor_units(),
            view.second.minor_units(),
            view.postings
        ),
        (75000, 75000, 1)
    );
}

#[test]
fn denied_and_invalid_instructions_are_audited_without_posting() {
    let mut db = engine(Kzt, 5);
    let op = "a".repeat(64);
    let reader = "b".repeat(64);
    let reversed = INPUT
        .replace("SNAA", "XXXX")
        .replace("SNBB", "SNAA")
        .replace("XXXX", "SNBB");
    for (token, xml, expected) in [
        (None, "bad", Error::Unauthenticated),
        (Some(reader.as_str()), INPUT, Error::Forbidden),
        (Some(&op), &reversed, Error::Forbidden),
        (Some(&op), "bad", Error::Invalid),
        (Some(&op), &INPUT.replace("SNAA", "SNCC"), Error::Invalid),
    ] {
        assert_eq!(db.submit(token, xml.as_bytes()).unwrap_err(), expected);
    }
    assert_eq!(db.balances(Some(&reader), "A", "B").unwrap().postings, 0);
    let audit = db.export(Some(&"c".repeat(64))).unwrap();
    assert!(audit.verify(&db.public_key(), None));
    use Decision::*;
    assert_eq!(
        audit.events.iter().map(|e| e.decision).collect::<Vec<_>>(),
        [
            Unauthenticated,
            Forbidden,
            Forbidden,
            Invalid,
            Invalid,
            Read,
            Exported
        ]
    );
}

#[test]
fn only_success_reserves_ids_and_capacity_does_not_prevent_replay() {
    let mut db = engine(Usd, 1);
    let op = "a".repeat(64);
    let usd = INPUT.replace("KZT", "USD");
    let reject = db.submit(Some(&op), INPUT.as_bytes()).unwrap();
    assert_eq!(
        reject.status,
        Status::Rejected(LedgerError::CurrencyMismatch)
    );
    let reject = db
        .submit(Some(&op), usd.replace("250.00", "1000.01").as_bytes())
        .unwrap();
    assert_eq!(
        reject.status,
        Status::Rejected(LedgerError::InsufficientFunds)
    );
    assert!(reject.xml.contains("<Cd>AM04</Cd>"));
    for replay in [false, true] {
        let Status::Settled(r) = db.submit(Some(&op), usd.as_bytes()).unwrap().status else {
            panic!()
        };
        assert_eq!(r.replayed, replay);
        assert_eq!(r.sequence, 1);
    }
    assert_eq!(
        db.submit(Some(&op), usd.replace("-001", "-002").as_bytes())
            .unwrap_err(),
        Error::Operation(shanraq_runtime::Error::Ledger(LedgerError::JournalFull))
    );
}

#[test]
fn grouped_formats_keep_reference_ownership_and_audit_order() {
    use shanraq_iso20022::{Answer, Input};
    use shanraq_security::Instruction;
    let mut s = engine(Kzt, 4);
    let op = "a".repeat(64);
    let token = Some(op.as_str());
    let posted = Instruction {
        id: "PAY-001",
        from: "A",
        to: "B",
        amount: Money::from_minor(Kzt, 25000),
    };
    let conflict = INPUT.replace("PAY-001", "PAY-002");
    let second = conflict.replace("MSG-001", "MSG-002");
    let answers = s.submit_group(&[
        (token, Input::Json(Some(posted))),
        (token, Input::Xml(INPUT.as_bytes())),
        (token, Input::Xml(conflict.as_bytes())),
        (token, Input::Xml(second.as_bytes())),
        (
            token,
            Input::Json(Some(Instruction {
                id: "PAY-002",
                ..posted
            })),
        ),
    ]);
    let mut replies = answers.into_iter().map(Result::unwrap);
    let Answer::Json(first) = replies.next().unwrap() else {
        panic!()
    };
    assert!(!first.replayed);
    let Answer::Xml(replay) = replies.next().unwrap() else {
        panic!()
    };
    assert!(
        matches!(replay.status, Status::Settled(r) if r.replayed && r.sequence==first.sequence)
    );
    let Answer::Xml(denied) = replies.next().unwrap() else {
        panic!()
    };
    assert_eq!(denied.status, Status::Rejected(LedgerError::IdConflict));
    let Answer::Xml(second) = replies.next().unwrap() else {
        panic!()
    };
    assert!(matches!(second.status,Status::Settled(r) if !r.replayed && r.sequence==2));
    let Answer::Json(retry) = replies.next().unwrap() else {
        panic!()
    };
    assert!(retry.replayed && retry.sequence == 2);
    let audit = s.export(Some(&"c".repeat(64))).unwrap();
    use Decision::*;
    assert_eq!(
        audit.events.iter().map(|e| e.decision).collect::<Vec<_>>(),
        [Settled, Replayed, Conflict, Settled, Replayed, Exported]
    );
}
