# XXXII · scheduling and tail latency

This is a local experiment using synthetic payments, one Mac, one filesystem and loopback HTTP/1.1. The data do not establish performance on a real bank network. The primary comparison uses uninstrumented release builds and retains every round.

## What changed

- XXXI Native (964d247) used a 16-entry channel with groups of up to 16 ready jobs. XXXII Native and XXXII Hyper both use 32 in session mode. The shared queue change applies to all six session adapters. Comparisons with XXXI measure the combined change. Compare the two XXXII rows to study the transports under identical application settings.
- Native advances through buffered pipelined requests in place and yields after eight replies with pending input. The throughput test has one outstanding request per client. It does not directly measure pipelining.
- The first integration run reported a connection reset after a close response. Persistent connections now discard trailing input briefly after the FIN, including on success. The unchanged close test passed 24 consecutive repetitions, followed by the workspace and native suite. The sustained test also verifies receipts and balances after process death.
- Rust 1.97.0 workspace checks, all features, 139 tests and 26 HTTP tests on the Native repeat. Formatting, Clippy and the 96-case six-adapter smoke test passed. The smoke test is excluded from the ranking.

## Reproduction

Use Python 3.11+ without optimization. Run the following inside this report directory to validate and recompute the tables.

```sh
python3 -B combine.py
python3 -B sustained.py longer.json
python3 -B diagnostic.py
```

Use a clean source archive with CARGO_TARGET_DIR set to the absolute path of the archive's target directory, Rust 1.99.0 and the pinned cross-workspace dependencies. Starting from 964d247 run `cargo build --release --offline --locked --bins -j2` in benchmarks/cross. Save target/release/shanraq-cross as base/shanraq-cross in the archive root. Overlay the XXXII source, rebuild and run this folder's ab.py twice from the archive root redirecting stdout to new paired.json and repeat.json files. Then run sustained.py with no arguments and save stdout to longer.json. Both builds used the same client executable. Each release test checks power consistency, output bytes and all three voter journal histories, followed by receipt recovery, replay, conflict and balance checks. The longer series changes only the payment workload length. Keep it separate.

[Diagnostic samples](diagnostic.md) use the profile_native.py runner. For the baseline only the latency measurement hooks were applied to XXXI. These six sessions per build ran separately in version order with counters enabled. They locate time spent in the service and are excluded from comparisons of release throughput. They cannot attribute previously observed stalls to a specific operating system event.

[Cross-connection check](pipeline.md) uses a separate Python client. Use `python3 -B pipeline.py pipeline.json` to recompute it. In the same clean build tree as the main comparison, pipeline.py without arguments replays that workload. It does not run the ledger. A 64-request burst and a probe on the second connection exercise scheduling under read-ahead. Timing includes the client. The throughput series has no pipeline.

Candidate e8ee690. The previous 539 transfers/s observation was not reproduced in these paired long runs. No inference is made about the cause or permanent elimination of that outlier.
