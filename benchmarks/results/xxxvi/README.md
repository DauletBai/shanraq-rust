# XXXVI · Payment throughput under sustained load

[Recomputed results](comparison.md) · [Raw timings](data.json.gz) · [Checksums](SHA256SUMS)

## Findings

Full-book recovery is the clearest gain. With 64 clients the median time to reopen 65,536 postings fell from 927 to 676 ms on Native and from 939 to 681 ms on Hyper. Warm median throughput rose 1.86% and 0.28% respectively. Four rounds with overlapping ranges give little evidence of a consistent throughput gain. One Hyper run fell to 5,552 payments/s with 20.94 ms p99. It remains in the sample. The cause is unknown.

With 128 clients, Native reached 10,149 payments/s in its best run and Hyper reached 10,001. Their medians were 9,963 and 9,918. Only 6 of 24 full seconds on Native and 4 of 24 on Hyper reached 10,000 completions. Neither reached 15,000 in a full second. Both slowed toward the end of the book. Median p99 increased from 14.16 to 21.79 ms on Native and from 13.15 to 20.98 ms on Hyper relative to 64 clients on the same candidate. Keep the higher limit opt-in.

## Scope

Can the local writer keep completing 10,000 authenticated transfers per second as the book grows? Does doubling the socket budget help? Use the warm 64-client case to compare versions and the two warm XXXVI cases to compare concurrency. Inspect the full-second counts and latency alongside aggregate rates.

- The control is a fresh build of the local pre-XXXVI writer, labelled XXXV here. Reconstruct it with the patch below. Its source fingerprint is `78ec720d3d88c317249938aec271f17eb69b8d44f8cc84022ef1631f5576c205`. This matches the [short run](../xxxv/README.md) when the shared harness is loaded by absolute path as in both studies. No numbers from that study enter this comparison.
- The candidate validates canonical command bytes directly, reads journals through a 64 KiB buffer and retains a 32-byte digest per audit event to advance the eviction cursor. Signed report verification still recomputes the chain. The wire format, voter synchronization, verified majority requirement and posting rules stay the same.
- The default keep-alive limit is 64. With 128 sockets the grouped local queue can hold 128 jobs. This option affects admission and grouping. It does not isolate a transport speedup. Hyper remains the default and Native remains experimental.
- The sandbox normally stops at 1,024 postings with a four-second connection deadline. The builder raises these to 65,536 and 90 seconds **in both temporary copies only**. This is a measurement of disposable builds. The example retains its normal limits.

## Method

One Mac, one local disk, three journal files, one HTTP runtime thread, a blocking writer and two additional journal workers. HTTP/1.1 on loopback without TLS. All funds, accounts and credentials are synthetic. This is a closed-loop capacity test. The shared client runs on the same host and waits for a response before sending another request on that socket. It cannot measure queueing from an independent fixed-rate source, network replication, power-loss durability or production capacity.

Every run creates a fresh process and book. Cold starts timing before opening sockets. Warm starts after 1,024 untimed transfers on the same sockets. Neither includes process startup or client request preparation. Each transfer posts one KZT minor unit from BANK-A to BANK-B with a unique ID. Each response must be a 201 with expected headers, sequence, balances and ID. Elapsed time ends with the last complete response. Latencies cover sending through receiving the body. Validation runs outside timing.

In each of four rounds the 64-client cases run all four configurations. Each occupies every position once. The 128-client case runs only the two candidate transports, each first twice. Case order alternates. All rounds count. Medians of four observations average the two middle values. The first and last quarters measure completion rates over equal spans of elapsed time. One-second windows start at the timing barrier. They are correlated samples and should not be counted as independent rounds.

After every run the harness kills the process, verifies the three original hash chains and compares their ordered command bytes before reopening. It reads every receipt, checks balances and confirms replay and conflict behavior. A full book must reject a new payment. Reopen time ends when the recovered server announces its listener. It excludes the separate journal and receipt checks. No disk caches are flushed. The raw archive retains ID-ordered request latencies and completion offsets, counts, input hashes, power observations and run statistics. It omits credentials and journals. Reproducing receipt checks requires running the service again.

## Verify and repeat

From the workspace root use Python 3.11 or later and the Rust compiler listed in the report. The runner uses the root lockfile and an already populated Cargo cache. Keep the machine on the same power source with Low Power Mode off. On macOS the runner samples power before and after each run and rejects a detected change.

```sh
set -eu
study="$PWD/benchmarks/results/xxxvi"
(cd "$study" && shasum -a 256 -c SHA256SUMS)
python3 -B "$study/report.py" | cmp - "$study/comparison.md"
```

For a new series use a fresh temporary directory. Keep the archived data unchanged.

```sh
work=$(mktemp -d)
mkdir "$work/old"
git archive 13d3be1267e28b8afee941a6b7a529e5be77a6b8 | tar -x -C "$work/old"
(cd "$work/old" && git apply "$study/xxxv.patch")
python3 -B "$study/report.py" --check-sources "$work/old"
python3 -B "$study/build.py" "$work/old" "$work/bin/before"
python3 -B "$study/build.py" . "$work/bin/after"
deps="$work/bin/target/release/deps"
rustc --edition 2024 -O -L "dependency=$deps" \
  --extern serde_json="$(ls "$deps"/libserde_json-*.rlib | head -1)" \
  benchmarks/cross/src/bin/load.rs -o "$work/bin/load"
python3 -B "$study/sustained.py" "$work/bin" > "$work/repeat.json.gz"
python3 -B "$study/report.py" "$work/repeat.json.gz"
```
