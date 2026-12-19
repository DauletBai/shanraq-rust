# XL · Native HTTP/1.1 framing and tail latency

[Measurements and paired comparisons](comparison.md) · [Bursts](short.json.gz) · [Long books](long.json.gz) · [CPU diagnostic](scan.txt)

## Decision

Retain XXXIX in the framework. The [XL candidate](native-xl.patch) remains available for testing. Its isolated framing check is faster, but the four long pairs did not demonstrate an end-to-end gain. The median rate fell 2.60%, median p99 increased 2.23% and the candidate won one rate comparison. Four pairs cannot establish causation. The isolated improvement alone is insufficient to justify switching builds.

At 128 warm connections the retained Native build led both throughput medians. It served 213,805 JSON responses/s and 14,549 payments/s. The candidate reached 211,349 and 14,159. In cold payments Shanraq Hyper had the highest rate and direct Hyper had the lowest p99. The same Hyper version lost 18.90% in warm payment rate relative to the previous session, while its JSON rate changed by only +0.13%. Repeat sessions and control builds matter.

In the separate XL diagnostic, median group submission took 7.04 ms, including 6.39 ms of local voter work by its own median. Per-request median queue time was 1.14 ms and response delivery took 0.0024 ms. The next investigation should separate queue collection, journal append, sync and worker scheduling without weakening durability.

## Change

The experimental Native transport finds the first empty line and checks CRLF in the same pass. It resumes at the next unread byte or at a trailing CR when a read splits the pair. Its cursor follows the start of the request through buffer compaction. Body bytes and pipelined requests are outside that scan. A malformed line ending can now fail before the rest of the head arrives. The 8 KiB head limit, 32 fields, httparse syntax checks, authorization, writer, journal synchronization and default Hyper transport are unchanged.

## Method

Apple M2 on battery with Low Power Mode off. Both builds use Rust 1.99.0 in release mode, one client binary, loopback HTTP/1.1, 128 persistent connections and one outstanding request per connection. Timings include sending the request and reading the full fixed-length response. Cold includes connecting. Warm excludes the initial requests on the same connections. Process startup and verification are outside the rate. The client uses a closed loop, so it does not model an independent arrival rate.

- **Bursts.** The [XXXIX adapters](../xxxix/README.md) share the same synthetic work. The only extra row is the unmodified XXXIX Native control. Seven rotations and their reverses give every entry two turns in every position. Each new server handles 4,096 timed JSON requests or 896 authenticated payments. Warm runs first send 128 additional requests. JSON skips the ledger. Payment runs verify three original voter journals, reopened balances, every receipt, replay and conflict handling. An initial incomplete attempt exhausted temporary TCP ports. It contributed no samples. The complete repeat allows 11 seconds between rounds for port reuse.
- **Long books.** Only the two Native builds run here. Four pairs alternate order. Each disposable standalone build uses the same enlarged capacity of 65,536 postings and 90-second session lifetime from the [XXXVI build script](../xxxvi/build.py). Each run warms up with 1,024 payments, times 64,512, kills the server, checks journals and reopens the book. Verification also checks overflow and all 65,536 receipts. Reopen measures the time to readiness. Separate books have gaps. These results do not rank the other adapters under sustained load.
- **CPU diagnostic.** The extracted code compares the previous delimiter search and CRLF check to the combined scan on complete, valid, synthetic heads. Twelve passes alternate first position, processing about 30 MB per size per pass. The diagnostic excludes HTTP parsing, I/O and the ledger.
- **Stage diagnostics.** Separate builds with the latency-profile feature run six alternating pairs of cold, 1,024-request Native sessions. The queue timer includes collection and waiting for previous work. Submission includes the local voters. Socket delivery measures the server write. Per-group and per-request samples have different denominators. These [profiles](profile.json.gz) are excluded from all release rates.
- **Scope.** One host and disk, synthetic data, no TLS or external network. A restart does not simulate loss of power. Rates and nearest-rank latencies are summarized across runs. Small differences with overlapping ranges do not establish a general advantage. Compare adapters within the same profile and warmup condition.

## Verify

Use Python 3.11 or later. From this revision's repository root, run the following commands.

```sh
set -eu
study="$PWD/benchmarks/results/xl"
work=$(mktemp -d)
(cd "$study" && shasum -a 256 -c SHA256SUMS)
python3 -B "$study/report.py" > "$work/comparison.md"
cmp "$work/comparison.md" "$study/comparison.md"
```

## Repeat locally

Use the same shell, Rust 1.99.0, the locked dependencies cached for both workspaces and an idle host with stable power. The control commit must be available locally. All test servers bind to loopback. Keep the two study runs separate.

```sh
export RUSTUP_TOOLCHAIN=1.99.0 CARGO_TARGET_DIR="$work/target"
mkdir "$work/base" "$work/before" "$work/after"
git archive a7e1df21d5069f40dbea009d511391a41532efb8 Cargo.lock Cargo.toml crates examples benchmarks | tar -xf - -C "$work/base"
cp -R "$work/base" "$work/candidate"
(cd "$work/candidate" && git apply "$study/native-xl.patch")
runner="$work/candidate/benchmarks/results/xl"
mkdir "$runner"
cp "$study/measure.py" "$runner/"
build_cross() {
    (cd "$1/benchmarks/cross" && cargo build --release --locked --offline --bins -j2)
    cp "$work/target/release/shanraq-cross" "$work/$2/server"
}
build_cross "$work/base" before
cp "$work/target/release/load" "$work/load"
build_cross "$work/candidate" after
python3 -B "$study/scan.py" "$work/base" "$work/candidate" > "$work/scan.rs"
rustc --edition=2024 -O "$work/scan.rs" -o "$work/scan"
"$work/scan" > "$work/scan.txt"
python3 -B "$study/../xxxvi/build.py" "$work/base" "$work/long/before"
python3 -B "$study/../xxxvi/build.py" "$work/candidate" "$work/long/after"
cp "$work/load" "$work/long/load"
sleep 6
python3 -B "$runner/measure.py" "$work/long" long "$work/long.json.gz"
python3 -B "$runner/measure.py" "$work" short "$work/short.json.gz"
mkdir -p "$work/diagnostics/before" "$work/diagnostics/after"
cp "$work/load" "$work/diagnostics/load"
build_profile() {
    cargo build --manifest-path "$1/Cargo.toml" --target-dir "$work/long/target" --locked --offline --release -j2 -p shanraq-http --features latency-profile
    cp "$work/long/target/release/shanraq-http" "$work/diagnostics/$2/server"
}
build_profile "$work/base" before
build_profile "$work/candidate" after
python3 -B "$study/stages.py" "$work/diagnostics" "$work/profile.json.gz"
python3 -B "$study/report.py" "$work"
```
