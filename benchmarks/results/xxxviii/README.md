# XXXVIII · Large bursts and journal latency

[Results](comparison.md) · [Paired request timings](data.json.gz) · [Book summaries](rotation.json)

The local grouped writer allows up to 4 ms to collect a group **only when its target exceeds 64**. This requires the opt-in 128-session limit. The previous 2 ms window still applies to smaller targets. The recent-demand hint still expires after 2 ms. An isolated request without a hint starts immediately. Reads cut a group short. A burst that ends early can leave its last requests waiting longer. The journal reserves room for new votes before appending records. Each voter still calls `sync_all()` before acknowledgement. The study measures both changes together.

## What the table measures

- Apple M2, 8 GB, battery power with Low Power Mode off. One host and one disk. Three local voter files, a loopback service and a closed-loop HTTP/1.1 load client. Hyper is the default transport. Native is experimental. No TLS, networked consensus or real funds.
- The [previous protocol](../xxxvii/README.md) runs unchanged. Its internal XXXVI and XXXVII keys select the before and after binary respectively. The archive's **labels** map resolves them to the actual builds XXXVII and XXXVIII. The control source must match the prior archived fingerprint. The binary hashes are recorded separately. Each transport and client count has its own control.
- Four balanced rounds per case, reversing case order on alternate rounds. Cold starts a fresh process and includes opening sockets for 8,192 payments. Warm times 64,512 payments on established connections after 1,024 untimed payments. Neither clears OS caches. One request in flight per connection. Each authorized request transfers one synthetic KZT minor unit. Disposable builds increase the book limit from 1,024 to 65,536 and socket deadline from 4 to 90 seconds. The shipped example retains its limits.
- Rates divide timed completions by elapsed client time. Each p99 uses nearest rank within the run. The table gives the median and range of four runs. One-second counts use (start, end] windows. The rolling minimum slides to each completion with a full second remaining. Four runs are descriptive, not a guarantee.
- The separate rotation repeatedly creates fresh books on XXXVIII Hyper with 128 clients and no warmup until at least 120 seconds of timed requests have completed. Wall time includes launching, closing, collecting data and switching books. This measures repeated full books with gaps. It cannot establish uninterrupted throughput on one long-running server. The rotation retains summary statistics and full-second counts per book, without individual request samples.
- After every book the runner kills the process. It verifies the three journal chains and commands, reopens the files, checks every receipt and both balances, retries an existing payment, rejects a conflicting retry and checks overflow on full books. Rotation verification runs after the last book. Recovery and validation are outside timing. A process restart does not test a power cut. No tokens or journals are published.

## Reproduce

Use Python 3.11+, the Rust compiler in the report and cached dependencies. In a checkout of this revision, run from the workspace root.

```sh
set -eu
study="$PWD/benchmarks/results/xxxviii"
(cd "$study" && shasum -a 256 -c SHA256SUMS)
work=$(mktemp -d)
mkdir "$work/control"
tar --exclude=target --exclude=results -cf - Cargo.toml Cargo.lock crates examples benchmarks | tar -xf - -C "$work/control"
(cd "$work/control" && git apply "$study/xxxvii.patch")
python3 -B "$study/review.py" --check-sources "$work/control" > "$work/comparison.md"
cmp "$work/comparison.md" "$study/comparison.md"
python3 -B "$study/review.py" --json > "$work/rust-writer.json"
```

For a fresh series use the same shell on an idle machine with at least 3 GB free. Keep power constant. Rotation stores all voter files until verification begins.

```sh
python3 -B "$study/../xxxvi/build.py" "$work/control" "$work/bin/before"
python3 -B "$study/../xxxvi/build.py" . "$work/bin/after"
deps="$work/bin/target/release/deps"
rustc --edition 2024 -O -L "dependency=$deps" \
  --extern serde_json="$(ls "$deps"/libserde_json-*.rlib | head -1)" \
  benchmarks/cross/src/bin/load.rs -o "$work/bin/load"
python3 -B "$study/study.py" "$work/control" "$work/bin" > "$work/data.json.gz"
python3 -B "$study/soak.py" "$work/bin" > "$work/rotation.json"
python3 -B "$study/review.py" --folder "$work"
```
