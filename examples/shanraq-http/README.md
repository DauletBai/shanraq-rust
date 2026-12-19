# Shanraq Rust local HTTP sandbox

The sandbox serves synthetic accounts on IPv4 loopback. Keep it on a trusted development machine without port forwarding. Only the health route is public. There is no TLS or payment network connection.

| Grant | Allowed request |
| --- | --- |
| Observer | `GET /v1/balances` and `GET /v1/receipts/{sequence}` for the two synthetic accounts |
| Operator A | `POST /v1/transfers` or `POST /v1/iso20022` from BANK-A to BANK-B, including exact retries |
| Auditor | `GET /v1/audit` to export a signed window of decisions |

## Start a local session

From the workspace root, build first. Use a separate, random 32-byte token for each role. Use Bash or Zsh. The binary requires 64 lowercase hex digits per token and refuses duplicate credentials. Treat the environment and process as sensitive. Do not commit tokens or enable shell tracing.

```sh
cargo build --offline --locked -p shanraq-http -p shanraq-security --bins --examples
work=$(mktemp -d)
operator=$(openssl rand -hex 32)
reader=$(openssl rand -hex 32)
auditor=$(openssl rand -hex 32)
SHANRAQ_OPERATOR_TOKEN="$operator" SHANRAQ_READER_TOKEN="$reader" \
SHANRAQ_AUDITOR_TOKEN="$auditor" \
  "${CARGO_TARGET_DIR:-target}/debug/shanraq-http" >"$work/url" 2>"$work/key" &
server=$!
for attempt in {1..100}; do
  if [ -s "$work/url" ] && [ -s "$work/key" ]; then break; fi
  kill -0 "$server" 2>/dev/null || break
  sleep 0.1
done
```

## Select a transport

New transport optimization targets Native. The Hyper adapter remains the compatibility default and regression control. It receives maintenance and correctness fixes. Set `SHANRAQ_HTTP_ENGINE=native` on the server command to try the experimental loopback transport. Use `hyper` or unset the variable to switch back. Unknown values fail startup. Both use the same routes, grants, writer, journals and four-second connection deadline. No automatic switching takes place.

The experimental path uses Tokio sockets, httparse and an application-owned response encoder. It accepts HTTP/1.1 origin-form requests, up to 32 headers in 8 KiB, with CRLF framing, one Host and at most one decimal Content-Length. It rejects transfer coding, upgrades, trailers and Expect. Only fixed-length bodies are accepted for posts. The service limits JSON to 1 KiB and XML to 8 KiB. An invalid transport frame never enters the payment writer. Oversized framed submissions pass through the normal permission and audit checks. Keep the sandbox on loopback.

Each active socket borrows a 16 KiB buffer that is cleared before reuse. The listener holds at most 16 such buffers by default, 64 (1 MiB) with keep-alive or 128 (2 MiB) with the higher session limit. The allocation tests cover borrowed header parsing, route selection, canonical sequence parsing and response head formatting. Owned HTTP requests, tasks, JSON output and the ledger still allocate.

Native takes the single data frame from each completed `Full<Bytes>` reply and passes its original storage to the socket alongside the encoded headers. The first vectored write borrows the header and the original body. If it stops within the header, the next write resumes at that byte. Once the header has been sent, the socket receives only the unconsumed body slice. A zero-byte write fails the response. Empty bodies and HEAD requests only send the headers. A connection reuses the formatted HTTP date while the clock stays in the same second. Response bodies and authorization decisions are never cached.

The zero-copy boundary starts after serialization and ends at the socket API. Tests check pointer identity and count allocations during payload extraction and partial writes into a test sink. The encoder formats Content-Length in a stack buffer and uses contiguous status lines for 200 and 201. It writes every response header afresh, including authentication challenges. Kernel I/O, request buffering and JSON serialization are outside this guarantee.

```sh
SHANRAQ_HTTP_ENGINE=native cargo test --locked --offline -p shanraq-http --all-features
cargo test --locked --offline -p shanraq-http --lib -- --nocapture
```

## Reuse a connection

To opt in, add `SHANRAQ_HTTP_KEEP_ALIVE=1` to the server command above. Set `SHANRAQ_HTTP_ENGINE=native` as well to exercise Shanraq’s own HTTP/1.1 connection loop. The default engine is Hyper. Both allow up to 64 sockets with this option. To return to one request per socket, unset both session variables.

With keep-alive enabled, set `SHANRAQ_HTTP_MAX_SESSIONS=128` to test larger bursts or `64` for the usual limit. Any other value, or setting this variable without keep-alive, fails at startup. Grouped local journals use a writer queue matching the socket limit. Other keep-alive modes retain a 48-job queue and can reject excess work. Compare [throughput and p99](../../benchmarks/results/xxxvii/comparison.md) before increasing the limit. The example still caps each session at four seconds and the book at 1,024 postings.

Try two public health requests in one curl process. Check the verbose output for reuse.

```sh
url=$(cat "$work/url")
curl -v --http1.1 "$url/healthz" "$url/healthz"
```

The same four-second absolute deadline covers the whole session, including idle time. Send each protected request with its own bearer token. Native processes complete frames in order, including bytes already read from the next request, and ends the session on a framing error or a Connection close token. Never assume that a disconnected write failed. Resolve an uncertain result using the original payment ID.

## Try each role

In the same shell, inspect the startup output and keep the public key from this trusted process. Never accept a verification key from the report itself. The helper passes the header over stdin to keep the token out of curl's argument list.

```sh
cat "$work/url" "$work/key"
BASE=$(cat "$work/url")
key=$(sed -n 's/^Audit public key: //p' "$work/key")
sandbox_request() {
  printf 'Authorization: Bearer %s\n' "$1" | curl -q --noproxy '*' -fsS -H @- "${@:2}"
}
curl -q --noproxy '*' -fsS "$BASE/healthz"
sandbox_request "$reader" "$BASE/v1/balances"
sandbox_request "$operator" "$BASE/v1/transfers" -H 'Content-Type: application/json' \
  --data '{"id":"PAY-001","from":"BANK-A","to":"BANK-B","currency":"KZT","amount_minor":25000}'
sandbox_request "$reader" "$BASE/v1/balances"
```

The opening balances are 100000 and 50000 in minor units. The first transfer moves KZT 250.00 and leaves 75000 on each side. Replay the same request to verify that the sequence stays at 1. The receipt retains the balances at the time of posting. Read the balances endpoint for current values.

After a lost response, retry with the exact same instruction and payment ID in the same process. A client timeout alone cannot establish whether a posting committed. In the default mode, restarting discards all IDs and balances.

## Replicated session

For a restart drill, use the startup block above with the following change to the binary invocation. Keep the three token assignments and use a new private directory for each synthetic day.

```sh
  "${CARGO_TARGET_DIR:-target}/debug/shanraq-http" --create "$work/voters" demo-day-01 >"$work/url" 2>"$work/key" &
```

Submit the sample transfer above. Read its original balances with the observer credential.

```sh
sandbox_request "$reader" "$BASE/v1/receipts/1"
kill -INT "$server"
wait "$server"
SHANRAQ_OPERATOR_TOKEN="$operator" SHANRAQ_READER_TOKEN="$reader" \
SHANRAQ_AUDITOR_TOKEN="$auditor" \
  "${CARGO_TARGET_DIR:-target}/debug/shanraq-http" --open "$work/voters" demo-day-01 >"$work/url" 2>"$work/key" &
server=$!
```

Wait for startup, refresh BASE and the public key from the new output files, then repeat the identical transfer. Expect HTTP 200, sequence 1 and `replayed: true`. The first receipt still describes the original posting. Start at sequence 1 and read consecutive receipts until HTTP 404. Track your own cursor per book.

One writer locks three voter journals on the same host. Reopening needs all three files, the original book ID and matching opening state. A fresh campaign verifies the common prefix of all three logs and re-proposes only the remaining slots. If the decision is uncertain, reopen the original book and retry the same ID. Never substitute a fresh book. Audit decisions and signing keys remain process-local.


## Fast restart

Use `--open DIR BOOK` for normal recovery. Each journal is still read and validated in full. The writer reconstructs a temporary snapshot up to the last consecutive vote with the same ballot and command on all three voters. An incomplete vote ends that prefix. A fresh promise majority must verify the prefix before the writer can serve. Use `--full-replay DIR BOOK` to explicitly re-propose every slot instead.

To save a portable state image, stop the server and run the following offline command in a private directory. It uses filesystem access, starts a fresh campaign and writes a new file. It never overwrites an existing image. The output contains the number of decided slots and the SHA-256 digest. Store both in a separate trusted location. Do not derive them from the image being checked.

```sh
bin="${CARGO_TARGET_DIR:-target}/debug/shanraq-http"
"$bin" --snapshot "$work/voters" demo-day-01 "$work/day.img"
```

Set `slots` and `digest` from the trusted output. Start with the three original voter journals and the usual credentials.

```sh
SHANRAQ_OPERATOR_TOKEN="$operator" SHANRAQ_READER_TOKEN="$reader" \
SHANRAQ_AUDITOR_TOKEN="$auditor" \
  "$bin" --restore "$work/voters" demo-day-01 "$work/day.img" "$slots" "$digest"
```

A valid older image needs a new vote for each later slot. Slots include XML bindings and can outnumber postings. A wrong anchor, unreadable image or missing majority stops recovery. Investigate before choosing another mode. Neither snapshots nor local agreement protect against rollback of all journals. Keep independent backups.

## Scheduling and latency diagnostics

Native advances through complete requests already in the socket buffer. It moves a partial header to the front only when it needs another read. After eight consecutive responses with unread input, the task yields to the runtime so other connections can run. The four-second absolute deadline still applies to the entire session.

For synthetic local diagnostics only, build the binary with `--features latency-profile`. After Ctrl+C and connection drain, it prints one JSON line on stdout with up to 1,024 samples per stage. The normal build omits the instrumentation. The [journal study](../../benchmarks/results/xli/README.md) separates frame preparation, appending, durable sync and the final wait for worker replies. See the [diagnostic runner](../../benchmarks/cross/README.md#native-latency-profile) for the measurement boundaries.

## Group commit

Replicated sessions group adjacent ready payments by default. In the default build an isolated request after idle proceeds immediately. To exercise the individual-write control, insert `--serial` before `--create` or `--open`. Both modes use the same book identity, journal format, role checks, audit policy and quorum size.

Only grouped local journals with keep-alive wait briefly for adjacent payments. After committing a group of at least four jobs, the writer samples the queue before returning any replies. It adds the waiting job count to the submitted group size, capped at the queue limit. For example, a group of 82 with 46 jobs already waiting suggests a target of 128 when enabled. A cancelled caller removed before submission does not count toward the submitted size. The queue can include a read or a disconnected client, so the estimate is only a hint.

With the standard policy, the next group can use that estimate for 2 ms after the previous flush. Without recent demand, an isolated payment starts immediately. With at least four ready jobs and no usable estimate, the target rounds up to 8, 16, 32, 64 or optionally 128. The writer can take more ready jobs up to capacity. If it needs to wait, collection has a single deadline from the start of the group. The window is 2 ms for targets up to 64 and 4 ms for larger targets. Only the opt-in 128-session configuration can use the longer window. This helps avoid splitting a large burst across two disk flushes but can add delay when demand falls. See the [paired journal study](../../benchmarks/results/xxxviii/README.md). New arrivals never extend it. Timer resolution and scheduling can add delay. A read ends collection even below target. A burst that suddenly stops can leave its final payment waiting until the deadline.

### Optional startup collection for large bursts

For synthetic burst workloads, build with `cargo build -p shanraq-http --release --locked --features burst-start`. Run the resulting sandbox with `SHANRAQ_HTTP_KEEP_ALIVE=1` and `SHANRAQ_HTTP_MAX_SESSIONS=128`. This feature only changes the grouped, local 128-session writer. Both Native and Hyper use that writer. Leave the feature off for sparse, interactive traffic.

With no recent group, the writer can wait up to 750 µs for a second post. Two to 15 pending posts allow collection up to 4 ms, and 16 or more up to 8 ms. All deadlines start at the first dequeue. They do not add up. A full queue of 128 collected posts needs no extra wait. A read ends collection. Timers and scheduling can add latency beyond these budgets.

A group of at least four posts arms the next startup probe. A smaller group disarms it, including after a recent surge. While there is a recent demand estimate, the regular collection policy applies. The 64-session writer never probes. Validation, durable synchronization, journal format and acknowledgement rules are unchanged. See the [adaptive scheduling study](../../benchmarks/results/xlii/README.md) for isolated connections, balanced bursts and sustained load.

The default single-use service drains up to 16 ready jobs. In-memory, serial and private cluster sessions drain up to 48 ready jobs with keep-alive. These paths do not start a collection timer. A custom Tokio host for grouped local sessions must enable its time driver.

A balance, receipt or audit read ends the current group. Each request keeps its own credential and outcome. Invalid inputs, repeated payment IDs, conflicting XML references and insufficient funds use ordered individual processing. An earlier credit may fund a later debit. The writer never queues an unfunded instruction for later settlement.

For eligible groups, the active voters append independently replayable records and sync their journals in parallel. A verified majority must acknowledge the entire group before the writer returns any successful receipt. Single commands also use parallel local broadcasts. Two persistent workers each own one local voter. The writer handles the third voter and collects both worker replies before it starts the next group. Each worker has one command slot. A disconnected worker supplies no vote. Dropping the transport joins the workers and releases the journal locks. After an uncertain vote, the writer refuses further settlements and reads of settlement state until recovery. A crash can leave a prefix. Reopen the same book and retry the original IDs.

A request that times out before admission can be skipped. Once admitted, settlement can finish after the connection closes. Always resolve timeouts by checking the receipt or retrying the same instruction.

## HTTP results

| HTTP status for JSON requests | Meaning |
| --- | --- |
| 201 | Settled once |
| 200 | Read or exact replay |
| 400, 411, 413, 415 | Invalid JSON, missing fixed length, body too large or unsupported content type |
| 401 | Missing, invalid or repeated bearer credential |
| 403 | Wrong role, disallowed account pair, unexpected host, absolute URI or browser Origin |
| 409 | Settled ID reused with different details |
| 422 | Invalid account, currency, amount or insufficient funds |
| 503 | Journal full or runtime unavailable |

Use fixed-length JSON with a positive integer amount. The sandbox accepts KZT and two accounts, BANK-A and BANK-B. Use plain ASCII identifiers without whitespace or JSON escapes. Unknown fields, repeated fields, decimal amounts and unsupported currencies fail before posting.

## Try an ISO 20022 retry

Run this in the same session from the workspace root. The fixed-length XML fixture repeats the JSON payment above. Its synthetic BICFI values SNAAKZK0 and SNBBKZK0 map to BANK-A and BANK-B. The posting count stays at one.

```sh
sandbox_request "$operator" "$BASE/v1/iso20022" -H 'Content-Type: application/xml' --data-binary @crates/shanraq-iso20022/fixtures/transfer.xml
sandbox_request "$reader" "$BASE/v1/balances"
```

Read the XML transaction status even on HTTP 200. The [local profile](../../crates/shanraq-iso20022/README.md) returns `ACSC` on success or replay and `RJCT` on a business rejection, including conflicts. HTTP errors return JSON. Invalid XML and unmapped institutions produce 400. Access, fixed length, size, media type and availability checks use the same HTTP error codes as the JSON route.

## Verify the audit trail offline

Each export includes its own access event. Reports contain actor names, decisions, posting references, timestamps and instruction fingerprints. Raw credentials and transfer bodies are omitted. The audit covers decisions on the protected operations. Health probes, rejected hosts, unsupported paths, query strings and connections dropped before a decision fall outside it.

```sh
verify="${CARGO_TARGET_DIR:-target}/debug/examples/verify"
sandbox_request "$auditor" "$BASE/v1/audit" >"$work/first.json"
cursor=$("$verify" "$work/first.json" "$key")
sandbox_request "$auditor" "$BASE/v1/audit" >"$work/next.json"
"$verify" "$work/next.json" "$key" "$cursor"
kill -INT "$server"
wait "$server"
unset operator reader auditor
```

The first check requires a complete history from sequence one. For later windows, pin the cursor returned by the last successful check. The verifier rejects altered events, an unexpected key, stale reports and missing intervals. Pin the new cursor only after success. If the server restarts, begin a new history with the new trusted key. A valid signature alone cannot establish the latest state.

## Resource limits

- One Tokio runtime thread, one blocking writer, a 16-entry channel and up to 16 active HTTP/1 connections by default (64 or 128 connections with keep-alive and the queue limits described under [group commit](#group-commit)). Local replication uses two additional persistent journal workers. A full task set pauses acceptance. The operating system may queue other connections.
- One request per connection by default. The four-second deadline starts at acceptance and covers request processing and response delivery. A slow client can lose its connection without receiving an HTTP status.
- Up to 32 headers, an 8192-byte HTTP/1 read buffer limit and body limits of 1,024 bytes for JSON and 8,192 bytes for XML.
- Up to 1024 journal entries. Existing IDs remain available for retries when the journal fills. The example never silently evicts a posting.
- The audit retains 1024 events in memory, including failed access attempts. Export before older events leave the window.
- Press Ctrl+C to stop acceptance and drain active requests within their remaining lifetimes.

Run `cargo test --locked --offline -p shanraq-http -- --test-threads=1` to exercise local sockets and concurrent retries. Run `cargo test --locked --offline -p shanraq-runtime` for the posting limit and simultaneous debit tests.

## Private voters

Use this optional drill only with synthetic accounts on isolated test systems. The HTTP API still binds to loopback. The `cluster` feature adds a dedicated TLS listener per voter and a manual single-writer campaign. The four roles may share one host or run on separate private machines.

Build on each host from the same revision. Use a fresh working directory per role, restrict access to its owner and keep credentials outside the repository.

```sh
cargo build --release --locked --offline -p shanraq-http --features cluster --bin shanraq-http
bin="$PWD/target/release/shanraq-http"
```

Provision mutually authenticated TLS 1.3 as in the [consensus setup](../../crates/shanraq-recovery/CONSENSUS.md). All roles need the public trust root `ca.der`. Use separate DER leaf certificates and PKCS#8 DER private keys. A voter leaf has serverAuth and the DNS SAN `voter-I.shanraq.test` for its numeric ID I. Candidate leaves have clientAuth. Supply all three distinct public pins for each opposite role, including the two unused candidate IDs.

| Working directory | Own identity | Peer certificates |
| --- | --- | --- |
| Voter I | voter-I.der and voter-I.key | candidate-0.der through candidate-2.der |
| HTTP writer | candidate-0.der and candidate-0.key | voter-0.der through voter-2.der |

Install only the private key of that role. Keep the CA signing key off all nodes. Restrict incoming connections to the writer over the private test link. Use explicit loopback or RFC 1918 IPv4 addresses. Change the example addresses to match the interfaces on your hosts. Each command below runs in its own voter directory on the corresponding machine.

```sh
"$bin" --voter 0 10.20.0.10:7400 new synthetic-01
"$bin" --voter 1 10.20.0.11:7400 new synthetic-01
"$bin" --voter 2 10.20.0.12:7400 new synthetic-01
```

From the writer directory, set the three token variables from [Start a local session](#start-a-local-session). The first argument after the book is a new positive ballot divisible by four for candidate 0. List voters in ID order.

```sh
SHANRAQ_OPERATOR_TOKEN="$operator" SHANRAQ_READER_TOKEN="$reader" \
SHANRAQ_AUDITOR_TOKEN="$auditor" \
  "$bin" --cluster synthetic-01 4 10.20.0.10:7400 10.20.0.11:7400 10.20.0.12:7400
```

Each campaign uses full network replay. Healthy voters sync their journal before replying. The writer waits for responses or failures from all active lanes with a one-second transport deadline. Two votes suffice in normal mode. A dropped voter stays excluded for that ballot. The writer stops serving settlement reads and writes after losing quorum. A missing reply can mean an unknown outcome.

To recover, stop the old writer, start any stopped voter with `open` instead of `new` on its original journal, then campaign with a fresh higher ballot, for example 8 after 4. Retry the original IDs and verify balances. Never replace a missing journal with an empty file. HTTP audit history and its signing key are process-local. This drill excludes automatic leader election, membership changes and independent disaster recovery.

The [benchmark](../../benchmarks/README.md#distributed-http) uses `--cluster-check` to require all three responses. Use a new, empty book for that test.

### Quorum acknowledgements

Replace `--cluster` with `--cluster-quorum` using the same arguments. The default remains wait-for-all. Campaign and replay complete before the writer enables early replies. For each new write, all active voters receive the same command or batch. A client can receive a receipt after two distinct authenticated acknowledgements for that exact request and ballot. Each voter syncs its journal before replying.

The ordered lanes retain up to four outstanding third replies. The writer validates them as it advances and waits for the oldest when full. A failed late acknowledgement excludes that lane for this writer. A read waits for pending replies before checking the ballot. If a write loses its majority, recover with a fresh higher ballot before retrying the same ID. Use one transport for the entire ballot. The strict `--cluster-quorum-check` variant is for the [benchmark](../../benchmarks/README.md#quorum-latency) only. It rejects missing replies at the latest by the next read barrier.
