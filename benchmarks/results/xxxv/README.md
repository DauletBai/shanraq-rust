# Payment throughput and tail latency · XXXV

[Results](comparison.md) · [Compressed samples](paired.json.gz) · [Writer policy](../../../examples/shanraq-http/README.md#group-commit)

## Findings

On battery with Low Power Mode off, all 289 power observations agreed.
In the warm 64-client test with 960 timed payments, median throughput rose
from 5,166 to 10,100 payments/s on Native and from 5,084 to 9,351 on Hyper.
The median p99 fell on both transports. The slowest Hyper round still reached
40.87 ms p99, up from 21.94 ms for the slowest baseline round in this case.
Do not infer a worst-case bound from a median. The shorter warm 256-payment
case favored Hyper slightly in the new build. Keep Hyper as the default.

The candidate had higher throughput in 144 of 144 paired Native runs and
142 of 144 Hyper runs. Its p99 was lower in 132 and 133 pairs respectively.
The queue and the local journal dispatch changed together. These tests do
not isolate their individual effects or rank third-party servers.

All 147 workspace tests and 34 repeat HTTP tests on Native passed with all
features enabled. Formatting, Clippy, mixed JSON and ISO 20022 group commit
checks and snapshot recovery checks passed. These checks are outside timing.

## What this measures

This is a local comparison of two versions of the same synthetic settlement service.
It tests the entire change together. Single-command broadcasts use the same parallel
voter workers as batches. Grouped local sessions can gather bursts within one
2 ms window, with a queue limit of 64 instead of 48. Each voter still writes and
synchronizes its own journal. A receipt still requires a verified majority.

The test compares the HTTP example at revision 13d3be1 with the current writer.
Both use the root Cargo.lock, Rust 1.97.0, the release profile and the same load
binary. Hyper remains the default. Native is experimental. The earlier
six-adapter test used a different binary and toolchain. Do not combine those tables.

- Apple M2, one macOS host, HTTP/1.1 on loopback without TLS. The three voter
  journals share a disk. No network replication, independent storage or real funds.
- One request at a time per persistent connection, one HTTP worker, closed loop.
  Each timed case starts a fresh process and book. Warmup transfers are excluded
  from timing but included in recovery checks. The Rust client builds request bytes
  outside timing and records elapsed time through the fixed-length response.
- Twelve rounds per case. Each of the four configurations occupies every position
  three times. Each ordered pair of distinct configurations occurs equally often
  in adjacent positions. Cases alternate between forward and reverse order.
- Check authentication, role rejection, malformed input, posting, replay and
  conflict before measuring. Validate every timed reply, stop the server, check
  all three original journal chains before reopening, recover every receipt and
  verify balances, replay and conflict handling again. These checks run outside
  the timed interval.
- Short cases deliberately include only a few commit groups. At 32 or 64 samples
  p99 equals the slowest request in that round. The table uses the median of
  round p99s. These values cannot predict a production service level.
- An optional latency-profile build helped identify queue waiting and fragmented
  groups. Neither profiling nor exploratory tuning runs enter the paired report.

## Reproduce

With Python 3.11 or later, run from the root of the candidate source tree.

```sh
(cd benchmarks/results/xxxv && shasum -a 256 -c SHA256SUMS)
python3 -B benchmarks/results/xxxv/report.py
```

To repeat timings, use a clean disposable copy with the candidate sources.
Prepare the baseline from the Git checkout. Use the same Rust compiler and
locked dependencies throughout. The Rust client is compiled from the unchanged
cross-comparison source against the workspace's serde_json build.

```sh
set -eu
work=$(mktemp -d)
mkdir "$work/old" "$work/new"
git archive 13d3be1267e28b8afee941a6b7a529e5be77a6b8 | tar -x -C "$work/old"
tar -cf - Cargo.toml Cargo.lock crates examples benchmarks | tar -x -C "$work/new"
export CARGO_TARGET_DIR="$work/new/target"
(cd "$work/old" && cargo build --offline --locked -j2 --release -p shanraq-http)
cd "$work/new"
mkdir base
cp target/release/shanraq-http base/
rustc --edition 2024 -O -L dependency=target/release/deps \
  --extern serde_json="$(ls target/release/deps/libserde_json-*.rlib | head -1)" \
  benchmarks/cross/src/bin/load.rs -o load
cargo build --offline --locked -j2 --release -p shanraq-http
cd benchmarks/results/xxxv
python3 -B payments.py > paired.json.gz
python3 -B report.py
```

Use a fresh target directory for this procedure. Keep the machine on one power source with Low Power Mode disabled. On macOS
the runner records the setting before and after each four-build comparison and
aborts on a detected change. The source digest covers the service and shared
benchmark code. Binary hashes identify the two servers and the single client.
