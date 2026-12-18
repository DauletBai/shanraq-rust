# Shanraq ISO 20022 messaging

This local prototype accepts a single financial institution credit transfer and returns a payment status report. Use synthetic data only. No bank network, message authentication, signing of XML, durable inbox or real clearing takes place.

## Run a complete exchange

From the Rust workspace root with cached dependencies, create a fresh output directory through the example.

```sh
cargo run --locked --offline -p shanraq-iso20022 --example exchange -- ./sample-reports
cargo test --locked --offline -p shanraq-iso20022
```

The [input fixture](fixtures/transfer.xml) moves KZT 250.00 between two simulated accounts. Both finish at KZT 750.00. The example writes four reports. A retry returns the original posting, a changed amount conflicts with its identifier and a second payment for KZT 900.00 exceeds the remaining balance.

## Accepted profile

- UTF-8 XML up to 8,192 bytes and a parser limit of 128 nodes. Omit the declaration or use the exact declaration in the fixture. DTDs, entities, processing instructions, CDATA and comments are outside this profile.
- Use the namespace `urn:iso:std:iso:20022:tech:xsd:pacs.009.001.08`. The fixture shows the exact required fields and order. Prefixes may vary. Extra elements and attributes are rejected. The currency attribute is unqualified.
- Send one transaction with settlement method `CLRG`. Use UTC seconds in `CreDtTm` and 1–35 letters or digits in ASCII, dots, underscores or hyphens in each reference.
- Supply both institutions by configured BICFI. The sandbox checks syntax and local mapping only. The operator grant fixes the account direction.
- Use positive KZT or USD amounts with up to 18 digits and at most two decimal places, within the unsigned 64-bit minor-unit range. Each account must use the requested currency. The HTTP example opens KZT accounts only.

## Posting and status

`Engine::submit` uses one service for authorization, posting and audit. XML `TxId` and JSON `id` share the same ledger key. The first accepted XML instruction binds the original `MsgId` and parsed fields to that key, even when it replays an existing JSON posting. A changed reference, timestamp, bank or amount cannot replace a successful XML payment. Rejected payments reserve no references. The default service keeps bindings in memory. The replicated backend records the message and envelope digests with the decision and restores them on restart. The number of accepted bindings is bounded by the journal capacity.

Read `TxSts` in the **pacs.002.001.10** response. Each report carries its own identifier and the original message, end-to-end and transaction references.

| Status | Meaning in this sandbox |
| --- | --- |
| ACSC | Local posting completed or replayed |
| RJCT with AM04 | Insufficient synthetic funds |
| RJCT with AM05 | Conflicting payment or message reference |
| RJCT with a proprietary reason | Another ledger rejection, such as a currency mismatch |

Authentication, permission, profile, routing and service failures return errors to the caller. They do not generate settlement confirmations. The audit covers decisions and the underlying transfer digest where available. It does not preserve or attest to the source XML. See the [HTTP walkthrough](../../examples/shanraq-http/README.md) for transport details.

## Verify the documents offline

Use the [ISO 20022 message archive](https://www.iso20022.org/catalogue-messages/iso-20022-messages-archive) to identify these exact revisions. The example was checked against [Moov's schema copies](https://github.com/moov-io/fedwire20022/tree/b7f6904f5ee3d178d8aa34323edeae295d1c8ea6/xsd/iso). Supply a directory containing trusted copies and install xmllint.

```sh
sh crates/shanraq-iso20022/check-schemas.sh /path/to/xsd
```

| File | SHA-256 used for the sample check |
| --- | --- |
| pacs.009.001.08.xsd | `2f695939eb9be156bf2f14a26fbeb0f3bead73037fb03fd219ad14ceb19905ec` |
| pacs.002.001.10.xsd | `d14da6304db5178b1afc7d8ed6cc6073e6e1a143fc79d9ba66d3246d4a654e90` |

The runtime enforces the smaller local profile without downloading or executing XSDs. Sample validation covers document structure only. Network rules, code lists, participant identity and operational readiness require independent verification.
