# Three-voter settlement prototype

Use a fresh book ID for each cluster and business day. Provision voters 0, 1 and 2 once with the same opening balances, currency and ID limit. Each voter locks its own file and syncs its promises and accepted values before replying. Use Voter::open after a restart. Never substitute an empty file for a missing voter.

## Choosing commands

The design follows the majority and highest-accepted-value rules in [Paxos Made Simple](https://lamport.azurewebsites.net/pubs/paxos-simple.pdf). One prepare covers all slots. In manual mode the caller assigns strictly increasing, unique, nonzero ballot numbers across restarts. A campaign must collect at least two promises. Each promise reports the length of that voter's accepted history. By default, for each position up to the longest history the coordinator reads the votes, selects the highest accepted ballot and proposes that command again. It only proceeds after a majority stores the value. A lost voter stays excluded until explicit catch-up or a new campaign.

The coordinator applies decided commands in slot order. Every wire-encodable command, including a duplicate or a business rejection, takes one log position. The settlement engine applies the ordered command after quorum and determines its outcome. A log position is distinct from a posting sequence. Invalid identifiers fail before voting. Keep the command, original ID and business day stable when retrying. An unconfirmed command can still be chosen by a later ballot.

A higher ballot that obtains a majority prevents older ballots from deciding new slots. Any two majorities intersect. A coordinator that cannot establish the outcome stops. Discard it and campaign again with a higher ballot. A local day view represents a decided prefix and can be stale. Consult the newly recovered coordinator before reconciling.

## Verified leader snapshots

Create an immutable file at a new path on a private volume. Keep the returned `Snapshot { slots, digest }` separately in trusted storage. Hand the standby the exact file and the trusted anchor through an authenticated channel. File distribution and custody of the anchor are the operator's responsibility. A digest from the same untrusted source as the file does not authenticate it.

```rust,ignore
let anchor = leader.snapshot(&mut links, path)?;
// Once the image and anchor are safely available on a manual candidate:
let writer = Coordinator::campaign_from_snapshot(book, higher_ballot, &mut links, path, anchor)?;
```

For automatic elections, call `snapshot` on the serving Election and configure the standby with `standby.set_snapshot(Some((local_path, anchor)))`. Each attempt loads the image again. Maintain a previous verified generation until its replacement is published. A crash before the anchor is returned can leave an untrusted file. Ignore that file and use a fresh path. No command is issued during the synchronous save. A slow save can outlast an election timeout. A later ballot still fences the old leader.

1. The leader verifies its current command prefix on an active majority and reconciles the day. It writes a new file, syncs it and checks its contents against the generated SHA-256 digest. Existing files cannot be overwritten.
2. The candidate checks the book seed, version, exact length, row bound and external digest before prepare. It restores one row per admitted ID in arrival order, rebuilds postings in settlement sequence, restores open holds and queues, and reconciles balances. Duplicate and rejected proposals still count toward the saved slot and command digest.
3. A fresh prepare fences old ballots. Every participating voter must then return a request-bound PREFIX reply covering the saved slot with the expected digest. Require at least two matches. Exclude shorter or divergent histories. The new leader applies the original highest-ballot recovery rule through the longest matching tail. A lost acknowledgement in that tail can still become a settlement.
4. Insufficient matches mean no snapshot leader, even if two voters are reachable. Investigate before selecting a previous image or opting into full replay with a higher ballot (`standby.set_snapshot(None)` for elections). Repair only intact original journals under the usual returning-voter rules.

Format SHRQIMG1 uses an 89-byte header (magic, book seed, slot count, command-prefix hash, cutoff byte, row count) and 213-byte rows (canonical admission, status byte, posting sequence or zero). Integers are big-endian. SHA-256 covers the whole file. This is a local trusted-state optimization. A compromised writer, rollback or malicious replacement of both image and anchor is outside this model.

With three responsive voters and T later slots, the campaign sends 6 + 6T peer requests. Local work still scales with admitted IDs. Each voter caches one prefix hash state on demand and invalidates it on overlapping writes. Restarting a voter still reads its entire original journal. No vote is deleted or replaced by an image. See the [recovery drill](../../benchmarks/README.md#snapshot-recovery).

## Parallel replication and ready batches

Use `Network::into_parallel()` with the optional mTLS adapter. Each of three persistent workers owns one peer connection and a bounded request channel. The driver dispatches all active requests before collecting responses by voter ID. Every round drains all requested outcomes, including failures and timeouts. A slow third voter can still delay the round. A majority of distinct verified replies is sufficient. The sequential transport remains available. Single-peer probes and catch-up reads use the same authenticated lanes.

```rust,ignore
let mut links = network.into_parallel()?;
let mut leader = Coordinator::campaign(book, ballot, &mut links)?;
let outcomes = leader.submit_batch(&mut links, &commands)?;
```

Both the coordinator and an elected leader accept 1 through 128 ready commands. One uses the existing single-command frame. Larger batches use opcode 7 with a starting slot, a big-endian count and SHA-256 of the ordered encoded commands. The receiver bounds the body before reading it and checks the ballot owner, book, destination, next slot, digest and canonical command bytes. A response binds the full header. Upgrade all participants before using batches. Unsupported requests may leave the outcome unknown.

A voter appends the same chained ACCEPT records as sequential processing and calls sync_all once before acknowledgement. Replay, election and catch-up still work one slot at a time. Malformed input fails before a batch vote. A valid group can include a duplicate, a queued payment or a business rejection. Inspect each result in order.

A batch is not an atomic transfer across accounts. A crash can leave a complete prefix or a torn record. Never acknowledge a partial reply. On UnknownOutcome retire the leader, recover through a higher campaign and reconcile the original IDs before retrying. Preserve damaged journals for investigation. Simulated crashes do not establish power-loss durability.

## Returning voters

Reopen the original file with `Voter::open`. While a majority is still serving, call `Coordinator::catch_up(&mut transport, id)` or `Election::catch_up` on the leader. The call takes exclusive access and pauses submissions. It verifies the active majority, obtains a promise from the returning voter if needed and compares its ordered commands against an active voter's prefix. The digest includes the book seed and every encoded command, including duplicates and business rejections. Voter-specific ballots and journal chains can legitimately differ.

Only missing commands travel over the wire. Each acceptance uses the existing sync and acknowledgement path. The leader checks the complete prefix again and reconfirms the original majority before admitting the returning voter. Repair never applies payments to the settlement day. It returns the number of slots copied in this call. A retry after a lost reply may copy zero slots. A cold digest computation scans the prefix in memory. Network work scales with the missing suffix.

On `Unavailable`, retry maintenance when the link returns. No write is retried implicitly. A higher promise, divergent prefix or longer tail requires investigation and a fresh higher campaign. Do not truncate a journal. If the original majority is lost, stop this ballot and recover through a new campaign. Never initialize an empty replacement for a missing file. Rejoining assumes intact durable storage and trusted peers.

## Automatic failover

Use a dedicated book and fresh credentials per cluster. Keep manual and automatic campaigns separate. Start one `Election` per candidate ID (0, 1 or 2) and call `tick` regularly with a monotonic Instant. Use the same base timeout, comfortably longer than a network round. A serving coordinator checks for a majority with heartbeats. Each standby probes voters for durable promises and volatile activity counters. Observing fresh activity for the same ballot on two voters postpones campaigning. Probes and heartbeats do not append to the journals.

After a quiet interval of (ID + 1) times the base timeout, a candidate that sees two voters advances past the highest observed ballot. Its low two bits encode its identity. Successful prepares require a strict increase at two voters, so a restarted contender cannot reuse a previously successful ballot. Overflow stops the attempt. The winner recovers any commands outside the verified snapshot before reporting leadership. A campaign or replay may be interrupted and retried. Inspect any storage or consistency error before proceeding.

Timing controls progress only. Two processes may briefly believe they lead. Every command still requires two acceptances in its ballot. A failed heartbeat majority clears the local role. A write with missing acknowledgements clears it too and returns `UnknownOutcome`. Wait for recovery and retry the same ID and payload. Never treat the local role or balance as a lease or a linearizable read. Repeated partitions or a long replay can delay progress indefinitely.

## Mutual TLS

Run `python3 crates/shanraq-recovery/examples/automatic.py` from the repository root after fetching the locked dependencies. The launcher needs Python 3.9+ with TLS 1.3 and OpenSSL 3 on PATH. It creates a private temporary CA and one-day certificates, removes the signing key and runs local processes under one OS account. The script simulates identities, not machine isolation. Never copy its keys into a service.

The optional `mtls` transport uses rustls TLS 1.3, explicit CA roots, mandatory client certificates, exact leaf pinning in ID order and ALPN `shanraq-rtgs/1`. Each voter certificate needs the DNS name `voter-<id>.shanraq.test`. Assign distinct keys and leaves to each role. A voter checks the authenticated proposer against the ballot before passing a command to storage. Early data, TLS resumption and plaintext fallback are disabled. By default each request uses a fresh connection with a deadline for socket operations. Disk sync can outlast the deadline. Stop the voter on a storage error.

For the dedicated single-writer benchmark, pair `Network::with_reuse` with `Endpoint::serve_session`. Each connection carries at most 256 ordered exchanges. The first deadline includes the handshake. Later frames get individual deadlines. Check ballot ownership on every frame and discard a failed stream without replay. A serial listener stays occupied for the session, so keep the default one-frame mode for competing candidates. All nodes must understand the new prefix request before using catch-up.

The drill checks missing credentials, an unlisted client signed by the same CA and a proposal for another candidate's ballot. It then kills the leader and a voter, verifies retry and a new posting, removes a second voter and checks demotion. Cold restart replays both postings. The ring provider uses classical key exchange. There is no live certificate rotation, key isolation, site redundancy, protection against compromised participants or network performance claim.

## Boundaries

* Fixed membership, trusted non-Byzantine participants and an ordered, request-bound transport with timeouts. The manual quorum example uses plaintext loopback. Digests detect mismatch and corruption. Use the separate mutual TLS exercise for peer authentication.
* Logs assume durable sync and no rollback. Torn or damaged records fail closed. Keep the original files and stop if a majority is lost. A cleanly truncated suffix requires external evidence to detect. The prototype has no automatic repair or membership changes.
* The manual coordinator takes an operator-supplied ballot. Without a verified snapshot, recovery replays the entire history. Retain bounded test data. Logs grow with attempts and campaigns, and voters store accepted values in memory.
* Single-host process crashes and simulated link failures do not establish power-loss survival or independent-site availability. No live funds or public service. Group commit and the local witness are separate experiments.

Run `cargo test --locked --offline -p shanraq-recovery consensus` to exercise the protocol without network services.

## Pipelined consensus

Use a single writer. Pass 1 to 128 already available commands and retain the policy between calls.

```rust
use shanraq_recovery::consensus::Pipeline;

let mut links = network.into_parallel()?;
let mut policy = Pipeline::adaptive();
let results = leader.submit_ready(&mut links, &mut policy, &commands)?;
```

Both Coordinator and Election expose this operation. The mTLS Parallel transport runs three ordered workers. Up to four rounds can be outstanding. A fast voter may work on the next slot while a slower voter completes an earlier write. Each lane processes one exchange at a time. An entire call is synchronous and returns only after all its rounds drain. The coordinator waits for all requested replies or failures for each round. It verifies the original frame, ballot and majority in slot order. A voter excluded by an earlier round stays excluded until explicit catch-up, even if its later replies arrived early.

Every input must encode successfully before dispatch. Fixed policies use a cap of 1 through 128. Adaptive mode starts at 8. Each call rounds ready demand up to a power of two between 8 and 64, with growth limited to doubling the previous cap. A burst of 128 commands therefore uses caps of 16, 32 and then 64 on consecutive calls. A lone payment goes immediately and resets the cap to 8. This policy observes backlog only. It makes no latency guarantee.

Each batch uses the existing vote format, ordered journal and durability barrier. A business rejection occupies one result slot. Batches and windows are not atomic. After a protocol failure the leader stops issuing work, discards outstanding replies and yields authority. Later slots may already be durable even if an earlier acknowledgement was lost. Recover under a higher ballot and reconcile the entire window by original ID before retrying. Custom PipelineTransport implementations must preserve voter order and isolate replies per ticket.

## Shared storage and grouped repair

When journals share a device, one voter can start writing the next batch while another is syncing the previous one. Try `Pipeline::fixed(32)?.paced()` or `Pipeline::adaptive().paced()` to limit pending work to one round. All active voters still receive the round concurrently. The coordinator validates the whole input before the first request, waits for the current responses and applies the decisions before issuing another round. The default remains up to four rounds. Measure both on the intended storage. At a cap of 128, a full 128-command call already fits in a single round.

The voter reuses its encoding buffer across batches, clearing any rejected prefix before the next write. Reused TLS sessions retain scratch space for the request or payload up to the protocol limit. Every durable response still follows a successful journal sync. The frame format, deadlines and verification rules are unchanged.

For a transport implementing `BatchTransport`, use `leader.catch_up_batched(&mut links, id)?` on a Coordinator or Election. It follows the [same checks](#returning-voters) as single-slot repair. The source still answers one read per missing slot. The returning voter accepts at most 128 commands per group, including retries and business rejections. A final single slot uses an ordinary acceptance. A lost group acknowledgement leaves the voter excluded. Recheck the prefix on the next explicit repair, even if some records survived. A lost majority at the final fence demotes the elected writer.

## Referenced settlement

Command opcode 7 carries an immediate normal-priority transfer and its ISO message binding in one 204-byte record. Three zero-padded identifiers (42 bytes each) and two reserved zero bytes precede the two 32-byte digests, currency and big-endian minor units. Existing command layouts are unchanged. Upgrade every reader before writing referenced commands.

The first XML retry of a prior JSON posting records the binding without a second posting. Snapshot recovery and log replay both restore the binding. Receipt numbers follow the posting journal, so a binding-only decision never advances the receipt cursor.

## Local restart

`Coordinator::campaign_local` requires three distinct original voters in ID order with exclusive locks and a ballot above all three promises. It applies only a consecutive prefix of identical (ballot, command) votes to a private day. A new prepare syncs the voter files and a fresh majority verifies the ordered prefix digest. Recovery then follows the usual highest-vote rule from the first gap or disagreement. The caller gets no coordinator until this completes. This optimization assumes the same trusted crash model and does not change network elections. It skips redundant acceptance writes, not journal validation. No additional persistent checkpoint is needed.
