# Shanraq Rust local HTTP sandbox

The sandbox serves synthetic accounts on IPv4 loopback. Keep it on a trusted development machine without port forwarding. Only the health route is public. There is no TLS, durable storage or payment network connection.

| Grant | Allowed request |
| --- | --- |
| Observer | `GET /v1/balances` for the two synthetic accounts |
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

After a lost response, retry with the exact same instruction and payment ID in the same process. A client timeout alone cannot establish whether a posting committed. Restarting discards all IDs and balances. Never infer cross-restart deduplication.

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

Each export includes its own access event. Reports contain actor names, decisions, posting references, timestamps and instruction fingerprints. Raw credentials and transfer bodies are omitted. The audit covers decisions on the three protected operations. Health probes, rejected hosts, unsupported paths, query strings and connections dropped before a decision fall outside it.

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

- One Tokio runtime thread and up to 16 active HTTP/1 connections. A full task set pauses acceptance. The operating system may queue other connections.
- One request per connection. The four-second deadline starts at acceptance and covers request processing and response delivery. A slow client can lose its connection without receiving an HTTP status.
- Up to 32 headers, an 8192-byte HTTP/1 read buffer limit and body limits of 1,024 bytes for JSON and 8,192 bytes for XML.
- Up to 1024 journal entries. Existing IDs remain available for retries when the journal fills. The example never silently evicts a posting.
- The audit retains 1024 events in memory, including failed access attempts. Export before older events leave the window.
- Press Ctrl+C to stop acceptance and drain active requests within their remaining lifetimes.

Run `cargo test --locked --offline -p shanraq-http -- --test-threads=1` to exercise local sockets and concurrent retries. Run `cargo test --locked --offline -p shanraq-runtime` for the posting limit and simultaneous debit tests.
