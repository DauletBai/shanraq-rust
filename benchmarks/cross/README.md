# Cross-framework HTTP comparison

Run from this directory on macOS or Linux with Python 3.11+, a C toolchain and Rust 1.99.0. This optional Cargo workspace has its own lockfile. Use a disposable machine or an idle development machine. No external services, bank credentials or live payments are involved.

```sh
rustup toolchain install 1.99.0 --profile minimal
export RUSTUP_TOOLCHAIN=1.99.0
cargo fetch --locked
python3 run.py --smoke
python3 run.py > first.json
python3 run.py > repeat.json
```

On macOS pass `--require-ac` to each timed run. The harness checks for external power and Low Power Mode off at every group boundary. A smoke run checks the protocol with 16 requests and one round. Never include it in a ranking.

The separate [XXXVI payment study](../results/xxxvi/README.md) and [XXXVII writer comparison](../results/xxxvii/README.md) use the load client’s `sustained` mode with disposable server builds. Only that mode permits up to 128 persistent clients and 65,536 payments. The adapter comparison retains its original workload and limits.

## What changes between rows

One release binary starts a fresh loopback process for each adapter and case. A separate Rust load client prepares the request bytes before timing. It uses 1 or 16 closed-loop threads. Each request opens a new HTTP/1.1 connection. No TLS, proxy, compression or access logging. One HTTP worker is active per adapter. Actix uses a native worker and acceptor. All payment cases also use a dedicated writer.

- **Shanraq Rust** uses the HTTP example's route resolver on Hyper. The **Hyper** control matches the three test paths directly. Both use the same connection settings as the Axum-based routes.
- **Axum** registers three routes. **Laravel Rust** boots its application with the same route handlers and serves its Axum router. The isolated fixture clears Laravel's global middleware group and skips optional UI features to avoid running extra application middleware on one entrant. Never copy this configuration into a deployed application.
- **Actix Web** registers the same routes using its own HTTP server. The adapter translates between Actix and Hyper HTTP types for payments. This cost and the different server lifecycle are included. The public JSON fixture shares the response builder without converting payment requests.

All adapters use the same application-level checks, response bytes and required headers for the measured requests. HTTP library defaults such as transport headers and parser timeouts can differ. No keep-alive, WAN or production-stack conclusions follow from this test. Do not use this harness as a public server.

## What is counted

- JSON times 512 requests to `GET /v1/receipts/{id}`. The numeric ID drives a synthetic JSON response. There is no ledger in this profile.
- Payments time 128 unique `POST /v1/transfers` requests of one synthetic KZT minor unit each. The same Shanraq backend checks the host, bearer token, scope, content length, 1 KiB body limit, amount, balances and IDs. It records audit decisions and groups ready payments across three local voter journals on one filesystem. It does not test three independent hosts or compare different databases.
- Before measurement, compare the same valid and invalid responses, including 401, 403, 400, 201, replay and 409. The load client verifies response status, required headers, exact JSON and sequence coverage after collecting timed samples. For each payment case the harness kills the writer, checks all three hash chains and ordered histories, then reopens the book, verifies all receipts, checks replay and conflict semantics and checks balances. A failed check stops the suite.
- Each case rotates through all five positions over five rounds. Cold starts after address announcement without prior HTTP traffic. Warm uses 64 untimed requests. OS caches stay intact. Startup measures process launch to address announcement. First-request lazy work remains in cold timing. Latency spans connect through EOF. Throughput divides completed requests by elapsed client time. Peak RSS covers the whole server process through the timed run, including startup. The binaries share dependencies, so RSS does not estimate standalone binary size.
- Combine all successful, matched series from the same source digest and machine. Show median rate, full range and median round p50/p95/p99 using nearest ranks, plus median startup and peak RSS. Report failed attempts separately. Small differences and overlapping ranges do not establish a winner. [Published report](https://shanraq.com/rust/benchmarks#cross).

## Native transport

Use two six-round series to compare the optional native HTTP/1.1 transport with the existing Shanraq router on Hyper. The native path reads from a Tokio socket, validates a bounded request head with httparse, builds an owned request for the same handler, and sends a vectored response. Both Shanraq rows share application routing, receipt encoding and authorization. The JSON fixture uses typed serialization for every participant. The new results cannot isolate a change in speed relative to earlier runs with a different serializer.

Run the following from this directory after the toolchain setup above. On macOS add `--require-ac` to both timed commands. Do not run another workload at the same time.

```sh
python3 run.py --native --smoke > smoke.json
python3 run.py --native > native-a.json
python3 run.py --native --reverse > native-b.json
python3 compare.py native-a.json native-b.json > comparison.md
```

Each adapter visits each position once per series. The second series starts in reverse order. The report verifier rejects a smoke run, missing cases, a different source fingerprint, unverified receipts, inconsistent latency statistics and unconfirmed AC power on macOS. It recomputes each rate and percentile from the measured counts, elapsed times and samples. It retains the slowest and fastest rounds.

The allocation test in `shanraq-http` uses a test-only allocator on the calling thread. It measures isolated parsing, routing, header formatting and receipt serialization. The release benchmark uses the normal allocator. Peak RSS is a separate process-level measurement.

## Persistent connections

Run from this directory with the toolchain above. Use the same host and keep other workloads idle. On macOS append `--require-ac` to both timed commands. For the [XXXIX study](../results/xxxix/README.md), add `--burst` to all three runner commands. For matching battery runs with Low Power Mode off, omit `--require-ac` and pass `--local` to compare.py. The sessions suite always includes both Shanraq transports and the other four adapters.

```sh
python3 run.py --sessions --smoke > smoke.json
python3 run.py --sessions > sessions-a.json
python3 run.py --sessions --reverse > sessions-b.json
python3 compare.py sessions-a.json sessions-b.json > sessions.md
```

Each client sends one request at a time on its own TCP connection. A fresh process starts each case. The cold case times the initial connection. In the warm case, the same sockets carry 64 untimed requests (128 at 128 clients) across the clients before a barrier starts timing. A lost connection fails the case. The client counts socket opens and checks every response including warmup. Only the transport integration tests send pipelined requests.

| Clients | Connection modes | JSON requests | Synthetic transfers |
|---:|---|---:|---:|
| 1 | Keep | 1,024 | 128 |
| 16 | Keep and close | 512 | 128 |
| 64 | Keep | 4,096 | 256 |
| 128 (with `--burst`) | Keep | 4,096 | 896 |

At 16 clients, compare Keep with Close under the same client, payloads, 64-socket server limit and fixed-length response reader. Close opens a new TCP connection per request. Both modes include connection setup when needed and stop at the last response byte. Historical single-use reports timed through EOF and have a different workload. Do not merge the two suites. The 64-client load changes the total request count. Use comparisons within each row of the workload table.

One HTTP worker runs per participant. Native and the Hyper family use a four-second absolute session deadline. Actix uses its four-second idle timeout. Timed requests use neither TLS nor a proxy. Keep and Close both use the same [group commit policy](../../examples/shanraq-http/README.md#group-commit) for all adapters. The current local keep-alive writer admits 64 jobs by default. The separate [large-burst study](../results/xxxviii/README.md) also uses the opt-in 128-session limit and a longer collection window for targets above 64. Do not compare that study to the six-adapter ranking. Published XXXIII and XXXIV session results used a 48-entry queue and ready work only. The [XXXV paired test](../results/xxxv/comparison.md) compares the two writer versions separately on Hyper and Native. The single-use suites outside `--sessions` retain the 16-entry queue. Earlier sessions reports used limits of 16 or 32. Two persistent workers and the writer handle the three journals in the current implementation. Compare queue changes separately from transport differences. After restart, one untimed reader connection checks every payment receipt for each participant, including the Close control. The report checks the measured connection counts, per-round rates, percentiles and recovered receipts. Peak RSS includes process startup. Per-round p99 is sensitive to occasional delays, especially with short samples.

For private battery experiments on macOS, omit `--require-ac` on both runs and pass `--local` to `compare.py`. This mode still requires one consistent power source across all checks and Low Power Mode off. Never merge these runs with AC results. The default verifier requires external power on macOS.


## Native latency profile

Run from the repository root with Rust 1.99.0, both workspaces fetched and the default target directories. This separate experiment uses the Native example server with diagnostics enabled. Do not rank these samples against normal builds.

```sh
cargo build --release --locked --offline -p shanraq-http --bin shanraq-http --features latency-profile -j2
cargo build --release --locked --offline --manifest-path benchmarks/cross/Cargo.toml --bin load -j2
python3 benchmarks/cross/profile_native.py target/release/shanraq-http benchmarks/cross/target/release/load --clients 64 > profile.json
```

The client sends 1,024 synthetic payments without warmup, checks every receipt and closes the sockets. The runner requests a graceful shutdown, checks all three journal histories and emits the client samples and server stages. Choose 16, 32 or 64 clients. Each stage has a separate bounded sample buffer. No credentials or payment bodies are recorded.

- `queue_ns` measures each admitted post from the start of the channel send through the start of its group, including backpressure.
- `group_size` and `submit_ns` describe each group and the duration of the engine submission, including authorization and settlement.
- `local_batch_ns` measures the local parallel voter calls through the final join for grouped journal writes. This is a subset of submission time. Single writes have no batch sample.
- `native_delivery_ns` spans response encoding and the socket write on the server. It excludes network delivery to the client.

The series have different units of observation and no cross-stage request identifiers. Do not add their percentiles. A slow group can delay many queued requests.
