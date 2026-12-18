# Native HTTP response delivery · XXXIV

The [six-adapter comparison](comparison.md) measures JSON and synthetic payments on a single Apple M2 using HTTP/1.1 over loopback. MacBook on battery, Low Power Mode off. Rust 1.99.0 for timings. No TLS or external banking network. The three local journals share one disk. Keep these measurements separate from older AC-powered series.

## What changed

- [XXXIII](https://github.com/DauletBai/shanraq-rust/commit/5632ca50a358bf407487ae4a974566448655034c) and [XXXIV](https://github.com/DauletBai/shanraq-rust/commit/5b50cf67c1dc4fc3bcd3792127c6a5ba253d8d72) both deliver the serialized payload from its original storage. XXXIV uses a stack buffer for Content-Length, contiguous status lines for 200 and 201, releases response metadata before socket I/O and resumes a partial write directly from the remaining body once the header is complete.
- The zero-copy boundary is the serialized body at the socket API. HTTP requests, serialization, kernel buffers and the ledger are outside this scope. A test sink checks exact slice addresses without allocating, including partial writes and a zero-byte failure. Repeated headers, variable lengths, authentication challenges and HEAD responses have separate checks.
- Workspace validation used Rust 1.97.0 with all features, 143 tests, 30 HTTP tests repeated under Native, formatting and Clippy. A six-adapter smoke run checked protocol parity before timing. Neither smoke traffic nor the isolated encoder probe enters the rankings.

## Interpret the results

The [paired test](paired-comparison.md) holds the application, queue policy and journals constant. Both Native builds and the candidate Hyper control share the same load executable. Two series of 12 rounds rotate all six orders twice each. At 64 warm clients the median JSON rate rose 0.13%. The 256-payment median fell 4.08%. In a [separate 960-payment series](longer.md) it rose 0.98%, with 13 wins in 24 rounds. The ranges overlap. These measurements do not establish a consistent payment throughput improvement. Hyper remains the default.

The header probe times 200,000 encodes per sample with alternating order, two warmup pairs and 24 measured pairs. It mixes 200, 201 and 400 responses with varying lengths, three headers and occasional close responses. Median time per head fell from 109.41 to 88.31 ns. This is a CPU microbenchmark and excludes socket delivery and settlement.

## Reproduce

Use Python 3.11+ with assertions enabled. From the repository root, verify and unpack a temporary copy.

```sh
work=$(mktemp -d)
cp -R benchmarks/results/xxxiv/. "$work/"
(cd "$work" && shasum -a 256 -c SHA256SUMS && gunzip ./*.json.gz) || exit 1
python3 -B benchmarks/cross/compare.py --local "$work/forward.json" "$work/reverse.json"
(cd "$work" && python3 -B combine.py && python3 -B sustained.py longer.json)
(cd "$work" && python3 -B export.py) > "$work/rust-delivery.json"
```

To repeat the measurements use clean source archives of 5632ca5 and 5b50cf6. Use the [cross workspace](../../cross/README.md#persistent-connections) with Rust 1.99.0. Set CARGO_TARGET_DIR to the absolute path of the candidate tree's target directory, build the baseline first with cargo build --locked --release --offline --bins -j2 in benchmarks/cross, save its shanraq-cross binary in base/ under the candidate root and rebuild the candidate with identical flags. Save the baseline examples/shanraq-http/src/native.rs as previous.rs in the candidate root for the standalone probe. Run from that root.

```sh
python3 -B "$work/ab.py" > paired.json
python3 -B "$work/ab.py" > repeat.json
python3 -B "$work/sustained.py" > longer.json
python3 -B "$work/head_probe.py" > head.json
python3 -B benchmarks/cross/run.py --sessions > forward.json
python3 -B benchmarks/cross/run.py --sessions --reverse > reverse.json
python3 -B benchmarks/cross/compare.py --local forward.json reverse.json
```

The probe generates probe.rs in the disposable candidate root and uses release dependencies there. Its raw arrays contain round index, build index (0 baseline, 1 candidate) and total nanoseconds. The web table uses elapsed and p99 values in nanoseconds from the paired runs only. Long payments use the same workload with 64 warmup and 960 timed requests, followed by recovery checks on all 1,024 receipts.
