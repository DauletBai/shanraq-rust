<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="assets/brand/readme-pulse-still.svg">
    <img src="assets/brand/readme-pulse.svg" width="100%" alt="Red Shanraq logo with a heartbeat moving from left to right">
  </picture>
</p>
<h1 align="center">Shanraq Rust — Financial Infrastructure</h1>

<p align="center">
  <a href="https://github.com/DauletBai/shanraq-rust/actions/workflows/ci.yml"><img src="https://github.com/DauletBai/shanraq-rust/actions/workflows/ci.yml/badge.svg?branch=main" alt="Shanraq Rust CI on main"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-1.89%2B-dc302e" alt="Rust 1.89 or newer for the workspace"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/edition-2024-53545c" alt="Rust edition 2024"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-16845b" alt="MIT License"></a>
</p>

A small Rust foundation for exploring central bank settlement and commercial bank participation. The first local example models real-time gross settlement (RTGS) by processing each instruction individually and immediately against synthetic balances.

Explore the [Rust overview](https://shanraq.com/rust) and the [recorded settlement walkthrough](https://shanraq.com/examples/settlement). Use synthetic data only. This research prototype does not process live payments.

[Compare HTTP adapters](https://shanraq.com/rust/benchmarks#cross) on synthetic JSON requests and authenticated payments. The [local HTTP sandbox](examples/shanraq-http/README.md#select-a-transport) also offers an experimental HTTP/1.1 transport. Run the [six-way comparison](benchmarks/cross/README.md#native-transport) to keep the Hyper-backed Shanraq control in the same series. Use the [keep-alive comparison](benchmarks/cross/README.md#persistent-connections) with `--burst` to test socket reuse with up to 128 clients. See the [leaders by metric and direct Hyper history](benchmarks/results/xxxix/leaders.md). The [separate benchmark workspace](benchmarks/cross/README.md) uses Rust 1.99 with a pinned dependency graph for Shanraq, Hyper, Axum, Laravel Rust and Actix Web.

[Benchmark archive](benchmarks/results) · Inspect all six HTTP adapters, paired writer and response delivery comparisons and raw timings from stages XXIX–XXXIX. Compare [short payment bursts](benchmarks/results/xxxv/README.md), [full-book recovery](benchmarks/results/xxxvi/README.md), [adaptive group commit](benchmarks/results/xxxvii/README.md) and [large bursts and tail latency](benchmarks/results/xxxviii/README.md) separately from the adapter ranking.

## Run offline

Use Rust 1.89 or newer for the full workspace (edition 2024). The optional file journal uses standard file locking and SHA-256. The core, money, in-memory ledger, runtime and RTGS example still target Rust 1.86. The optional [HTTP sandbox](examples/shanraq-http/README.md) adds Hyper, Tokio, Serde and the security crate. Building ring for the signature examples requires a C toolchain. For a fresh checkout, run `cargo fetch --locked` once before full offline testing.

```sh
cargo run --offline -p shanraq-rtgs-demo
cargo run --offline -p shanraq-rtgs-demo -- --csv
cargo test --workspace --offline
cargo fmt --all --check
cargo clippy --workspace --all-targets --offline -- -D warnings
```

The optional `--csv` flag emits the four states used by the website walkthrough. Read a successful run in full before replacing a snapshot.

Each run starts with two fictional participants. Both payments go from Bank A to Bank B. Amounts below are in KZT.

| Event | Bank A | Bank B | Journal entries |
| --- | ---: | ---: | ---: |
| Opening | 1,000.00 | 500.00 | 0 |
| PAY-001 settles for 250.00 | 750.00 | 750.00 | 1 |
| PAY-001 replays unchanged | 750.00 | 750.00 | 1 |
| PAY-002 for 900.00 is rejected for insufficient funds | 750.00 | 750.00 | 1 |

The demo checks the closing balances, the single journal posting and the conserved total of KZT 1,500.00. It then recomputes both balances from the opening accounts and journal.

## Financial core

The goal is to make a balance reproducible from an opening state and an ordered journal. The financial rules run without a network, a clock or a database.

- **shanraq-money** and **shanraq-core** are `no_std` crates. The core re-exports monetary types, checks borrowed identifiers (1–64 visible ASCII bytes, case-sensitive) and computes both post-operation balances without mutation or heap allocation.
- **Amounts** use unsigned 64-bit minor units. USD and KZT each have two decimal places. `Money::from_decimal` accepts digits with an optional one- or two-digit fraction. It rejects signs, spaces, exponents and excess precision. No floating-point or implicit currency conversion is involved.
- **Rates** use `checked_ratio` with a nonzero denominator. The 128-bit intermediate preserves the product until the last division. Choose `Down`, `Up` or nearest with ties to even (`HalfEven`). A result outside the balance range returns an error.
- **shanraq-ledger** models participant deposit accounts on the operator's books. A debit decreases the sender's balance and an equal credit increases the receiver's. `JournalEntry::legs()` exposes the pair from one amount and currency. Both legs are checked before insertion. There are no overdrafts, multi-leg batches or foreign exchange operations.
- **Replay** uses the settled ID, sender, receiver, currency and amount. Identical retries return the original entry with historical balances, even at capacity. A changed instruction under a settled ID conflicts. Rejection reserves no ID.
- **Commit** runs a supplied persistence callback only for a new, validated entry, before publishing the balances, replay index or journal entry. An error leaves the in-memory state unchanged. Callers must resolve ambiguous storage errors before retrying.

## RTGS business day

The [shanraq-rtgs](crates/shanraq-rtgs) crate adds a bounded, single-writer business day over the payment engine. Run a three-bank example with fictional USD balances. It prints six CSV rows, including the closing reconciliation.

```sh
cargo run --locked --offline -p shanraq-rtgs --example business_day
cargo test --locked --offline -p shanraq-rtgs
```

Bank A opens with USD 100.00. A normal payment of USD 300.00 and an urgent payment of USD 150.00 wait for funds. After Bank C sends USD 200.00 to A, the urgent payment settles first. A further USD 150.00 from B funds the normal payment. At cutoff a final USD 50.00 instruction expires. Four separate postings leave A with USD 0.00, B with USD 650.00 and C with USD 350.00.

## Financial performance

Run `python3 benchmarks/run.py --rounds 9` on macOS or Linux to measure seven local workloads in fresh and warmed processes. The [benchmark guide](benchmarks/README.md) defines each operation, how to reproduce the measurements and what peak memory includes. The [published results](https://shanraq.com/rust/benchmarks) separate in-memory postings, synchronous writes and recovery.

### Durable RTGS group commit

The [recovery adapter](crates/shanraq-recovery/README.md#group-commit) accepts independent commands in groups of up to 128. Its single writer shares the two data syncs and the commit log sync. Each instruction keeps its own result. A failed call may leave a committed prefix. Reconcile against the witness before retrying.

Use `python3 benchmarks/run.py --groups --rounds 5` to compare ready bursts of 1, 8, 32 and 128 synthetic payments. Latency includes waiting for the full group acknowledgement. See [results and limits](https://shanraq.com/rust/benchmarks#group-commit).

## High availability and disaster recovery drill

The optional [shanraq-recovery](crates/shanraq-recovery) adapter mirrors local RTGS commands and maintains a separate commit log. It recovers queues, holds, retry identities and the cutoff. Run the drill with a fresh private directory.

```sh
cargo run --locked --offline -p shanraq-recovery --example failover -- "$(mktemp -d)"
```

A standby file replaces a lost primary through an explicit operator action. The example retries a USD 700 payment and restores a closed backup. Both checks must show a single posting. Keep the latest checkpoint independently and fence old writers before offline restoration.

## Payment reservations and settlement

Use `shanraq-payments` when the decision to settle comes after the instruction arrives. The engine owns one in-memory ledger and accepts one command at a time. Run this offline example to parse the synthetic pacs.009 fixture, reserve KZT 250.00 and replay the reservation in a second engine to compare two possible decisions.

```sh
cargo run --locked --offline -p shanraq-iso20022 --example lifecycle
cargo test --locked --offline -p shanraq-payments
```

| Decision | A booked | A reserved | A available | B booked | Postings |
| --- | ---: | ---: | ---: | ---: | ---: |
| Await decision | 1,000.00 | 250.00 | 750.00 | 500.00 | 0 |
| Settle | 750.00 | 0.00 | 750.00 | 750.00 | 1 |
| Cancel instead | 1,000.00 | 0.00 | 1,000.00 | 500.00 | 0 |

- `Engine::new(opening, limit)` fixes the accounts and bounds the number of accepted IDs. Each ID can produce at most two events and one posting. Cancelled IDs still occupy a slot. Decisions and retries remain available at the limit.
- `reserve(transfer)` checks available funds and space for pending credits in the receiving balance. Incoming money becomes spendable only after settlement. A rejected reservation leaves no hold or ID. An exact retry returns the current status. Changing the accounts, amount or currency under a known ID fails.
- `settle(id)` posts both legs once. `cancel(id)` releases the holds without a posting. The first successful decision is final. Repeating it returns the same result. The opposite decision fails.
- `Engine::rebuild(opening, limit, events)` recomputes pending holds, decisions and historical balances from a complete trusted event list. A posting journal alone omits pending and cancelled payments. The event list is volatile and has no authentication or rollback protection.

The example uses the transaction ID and both fictional bank identifiers from the fixture. It does not authorize callers, track XML message references or send status reports. The HTTP sandbox posts immediately through an authorized settlement service. Do not combine the two independent ledgers for the same accounts.

## File journal and recovery

Use a fresh path in a private local directory for the restart example. It computes a fee of 125 basis points on USD 100.00, posts USD 1.25 and verifies the same ID after reopening.

```sh
work=$(mktemp -d)
cargo run --locked --offline -p shanraq-journal --example restart -- "$work/fees.journal"
```

`FileLedger::create` exclusively creates a file. Cooperative writers use a file lock. A 32-byte header binds the format and sorted opening accounts. Each 235-byte record stores three fixed-width identifiers, currency, minor units and a SHA-256 checksum chained to the previous digest, sequence and closing balances. The writer calls `sync_all` before reporting success. An I/O error during commit blocks subsequent reads and writes on that handle. Close it and recover before retrying the same ID.

`FileLedger::open` takes the original opening accounts and a posting limit. It checks the header, replays each record in order, verifies the checksums and reconstructs the ID index. A partial record, invalid transition or mismatched digest stops recovery without rewriting the file. Preserve a damaged file and restore from a trusted copy. Recovery takes time and memory proportional to the number of retained entries.

For rollback detection, keep the result of `checkpoint()` independently in trusted storage. Supply it to `FileLedger::recover` to require the same journal prefix. Changes or loss after the last trusted checkpoint can go undetected. Checksums alone cannot authenticate a writer or detect loss of a whole suffix. File contents are unencrypted. Tests cover process exit, injected write errors, damaged records and competing opens on a local filesystem. They do not simulate a hardware power failure.

## Runtime and transport

`shanraq-runtime` fixes the opening accounts and journal capacity at startup. Clones share a single ledger. A short mutex protects one transfer or snapshot at a time. The caller gets a compact receipt instead of a journal copy. The lock never spans a network operation. After a panic that poisons the mutex, new operations fail closed.

Identifiers are limited to 64 bytes in the runtime. The posting limit bounds retained entries and their replay index. New instructions at capacity return `JournalFull`. Retries still resolve against the original posting. A capacity limit alone cannot bound total process memory.

Follow the [sandbox instructions](examples/shanraq-http/README.md) to start HTTP/1 with three distinct credentials. Each process has a fresh signing identity and audit history. The default session keeps payments in memory. The web walkthrough uses only recorded output.

## ISO 20022 messaging

The [messaging engine](crates/shanraq-iso20022/README.md) uses a single-instruction pacs.009.001.08 profile and returns pacs.002.001.10 statuses. The HTTP example shares the same posting limit, authorization and retry history across JSON and XML. Run the offline exchange with an unused output directory.

```sh
cargo run --offline --locked -p shanraq-iso20022 --example exchange -- ./sample-reports
```

## Leader snapshots

A standby can restore the settlement day from a [verified image](crates/shanraq-recovery/CONSENSUS.md#verified-leader-snapshots). Two voters must confirm the saved history in the new ballot. Only later slots need another vote. The full journal remains available for audit and full replay. Try the [snapshot drill](benchmarks/README.md#snapshot-recovery) with synthetic payments.

## Consensus I/O and recovery

When voters share a disk, try `Pipeline::fixed(32)?.paced()` to finish one round before sending the next. All three voters still process each round concurrently. Use `catch_up_batched` to sync up to 128 missing commands together on a returning voter. See [recovery guarantees and limits](crates/shanraq-recovery/CONSENSUS.md#shared-storage-and-grouped-repair) and [repeat the comparison](benchmarks/README.md#consensus-io).

## Pipelined consensus and adaptive batching

Use [submit_ready](crates/shanraq-recovery/CONSENSUS.md#pipelined-consensus) to overlap up to four ordered rounds across three voters. A reusable policy adapts the batch cap to ready demand. Fixed caps remain available for repeatable comparisons. The [pipeline benchmark](benchmarks/README.md#pipelined-consensus) measures steady and mixed bursts separately.

## Unified financial transaction engine

[shanraq-engine](crates/shanraq-engine) connects the authorized JSON and ISO 20022 service to a dedicated replicated RTGS day. Both formats use the same payment ID. An exact retry returns the original sequence and posting balances. A conflicting instruction cannot overwrite the entry. An unfunded instruction is rejected immediately and never enters the queue.

Replicated HTTP sessions use [group commit](examples/shanraq-http/README.md#group-commit) by default. The default queue holds 16 jobs. With keep-alive, grouped local journals can gather up to 64 jobs during a burst. An explicit 128-session option lets the local writer grow to 128 jobs. The writer estimates the next burst from both the group it just submitted and the jobs already waiting before it returns the receipts. A single payment after an idle period proceeds immediately. Other keep-alive backends drain up to 48 ready jobs. Two persistent workers handle two local journals and the writer handles the third. It checks account scope, duplicate IDs, XML references and cumulative funds before sending eligible payments to three local journals in parallel. Each receipt describes the balances immediately after its own posting. Reads fence the group. See the [paired payment measurements](benchmarks/results/xxxv/comparison.md) for throughput and tail latency on both transports.

The HTTP writer now verifies a common prefix across three locked journals at restart. It can also [save and restore a verified snapshot](examples/shanraq-http/README.md#fast-restart). [Compare recovery modes](benchmarks/README.md#http-restart) on identical copies of a synthetic book.

The observer reads committed entries by sequence from the same journal. Consumers track their own position per book. There is no external delivery worker. On loss of quorum, stop and recover before reading balances or retrying an uncertain payment. [Run the restart drill](examples/shanraq-http/README.md#replicated-session) or run `cargo test --locked --offline -p shanraq-engine` to exercise quorum loss and snapshot recovery.

The [HTTP benchmark and stress drill](benchmarks/README.md#unified-transaction-engine) compare 1, 4 and 16 clients against both backends. Run `python3 benchmarks/engine.py --smoke` to check the setup. New payments, cross-format retries and process recovery have separate timings.

### Distributed HTTP payments

The optional [private voter example](examples/shanraq-http/README.md#private-voters) connects the loopback payment API to three journal processes over mutually authenticated TLS. [Run the payment drill](benchmarks/README.md#distributed-http) to compare ready groups with individual commits under delay, lose a majority and recover the same book. The default test uses a single machine. The [quorum latency comparison](benchmarks/README.md#quorum-latency) measures client receipt time and full round completion separately when a third response lags.

## Parallel replication and ready batches

The mTLS adapter can send a round to three voters concurrently. With a ready queue, `submit_batch` shares one disk sync per voter across up to 128 commands. Each command keeps its own outcome. Review the [recovery contract](crates/shanraq-recovery/CONSENSUS.md#parallel-replication-and-ready-batches) before retrying interrupted writes. Run `python3 benchmarks/cluster.py --parallel --smoke` for a quick local check. The [benchmark guide](benchmarks/README.md#parallel-replication) separates parallel delivery from grouping.

## Three-voter replication

Run `python3 benchmarks/cluster.py --smoke` with the prerequisites below. The [cluster benchmark](benchmarks/README.md#three-voter-replication) compares fresh and reused mutual TLS connections over loopback. It isolates a voter for 16 payments, [copies the missing commands](crates/shanraq-recovery/CONSENSUS.md#returning-voters) and checks that the repaired voter can join a different majority. Only the original intact journals are eligible. The benchmark uses four local processes and synthetic balances.

## Automatic failover over mutual TLS

Run this from the repository root after `cargo fetch --locked`. Use macOS or Linux, Python 3.9+ with TLS 1.3, a C toolchain and OpenSSL 3 on PATH.

```sh
python3 crates/shanraq-recovery/examples/automatic.py
```

Three voting processes and two candidates use disposable credentials on loopback. The drill stops the leader and one voter. The standby wins a higher ballot, retries the original USD 20 payment and posts another USD 5. Losing the second voter stops writes. Reopening the three logs must recover exactly two postings and USD 75 per account. The script removes its temporary keys and journals on exit.

The optional `mtls` feature adds rustls only to the network adapter. Read the [election rules and limits](crates/shanraq-recovery/CONSENSUS.md#automatic-failover) before modifying the drill. This is a single-host exercise with synthetic data.

## Manual distributed RTGS drill

Run three local voting processes with a separate append-only file for each. The example uses only loopback TCP. Use a new private directory and fictional balances.

```sh
cargo run --offline --locked -p shanraq-recovery --example quorum -- "$(mktemp -d)"
```

The first payment moves USD 20 from A to B. With one voter stopped, the new coordinator recovers the payment and replays the same ID without a second debit. The next payment of USD 5 loses quorum. After restarting both stopped processes, the example reconciles exactly two postings and USD 75 in each account.

Read the [protocol and failure assumptions](crates/shanraq-recovery/CONSENSUS.md) before experimenting. The local group benchmarks measure a different storage path.

## Access and audit

The optional `shanraq-security` crate owns a private runtime. Provision one explicit role per actor and token. Readers query balances, operators submit instructions for a specified account pair, and auditors export signed reports. Roles come from startup configuration. Authorization precedes replay lookup. A matching ID cannot bypass the account restrictions.

The service records every decision on these operations, including denials and exact retries. The sequence is authoritative for ordering. Timestamps use the local wall clock. Instruction fingerprints cover the ID, accounts, currency and amount. They are for correlation and do not guarantee anonymity. A bounded window retains the most recent events and the digest of the discarded prefix. Export and retain reports outside the process if you need continuity. A burst of denied requests can exhaust a window. A gap requires investigation.

The file ledger is separate from this HTTP runtime. To test independent verification of a closed journal, run the following from the workspace root.

```sh
work=$(mktemp -d)
cargo run --offline --locked -p shanraq-security --example attest -- "$work/example.journal"
```

The example signs the book ID, posting count and final digest with Ed25519. It drops the writer and private key before calling `FileLedger::inspect` with a shared lock. The verifier compares the entire recomputed checkpoint with the signed one. The verifier must trust the opening accounts, pinned public key, book ID and latest statement independently. An older authentic statement plus its matching file can still pass if the verifier has lost the latest trusted state. The example provides no external custody, key rotation or durable audit archive.

## Consistency checks

`Ledger::rebuild` reconstructs a new ledger from a supplied opening snapshot and ordered entries. It checks each resulting balance and sequence number and reconstructs the index of settled IDs. Duplicate entries, internal gaps and inconsistent historical balances fail the rebuild. Retain a separate trusted checkpoint to detect a missing suffix. The check assumes trusted inputs and cannot authenticate a journal.

## Scope

This educational prototype handles no real payments and connects to no payment networks. The RTGS demo and default HTTP session keep state in memory. The optional replicated sandbox uses three local journals. The optional file journal persists postings. The separate RTGS recovery adapter mirrors commands on a single host. There is no production authentication, independent fault isolation in the sandbox, regulated audit service or bank integration. Use synthetic data only.

## License

The core, adapters, examples and documentation in this repository are available under the [MIT License](LICENSE). Future commercial modules and plugins will be distributed separately.
