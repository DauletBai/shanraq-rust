# Rust HTTP benchmark archive

All measurements used synthetic requests, an Apple M2 and loopback. Three journal files on the same host share storage. These tests cannot establish production settlement capacity, network fault tolerance or a universal framework ranking.

| Stage | Source | Question | Power |
|---|---|---|---|
| [XXIX](xxix/comparison.md) | [06e70c6](https://github.com/DauletBai/shanraq-rust/commit/06e70c6) | Six adapters with a fresh socket per request | AC |
| [XXX](xxx/comparison.md) | [7e2839b](https://github.com/DauletBai/shanraq-rust/commit/7e2839b) | Persistent sessions and 16-client TCP control | AC |
| [XXXI](xxxi/comparison.md) | [964d247](https://github.com/DauletBai/shanraq-rust/commit/964d247) | Response delivery and [longer transfers](xxxi/longer.md) | Battery |
| [XXXII](xxxii/comparison.md) | [e8ee690](https://github.com/DauletBai/shanraq-rust/commit/e8ee690) | Scheduling, [profiling](xxxii/diagnostic.md), [read-ahead](xxxii/pipeline.md) and [longer transfers](xxxii/longer.md) | Battery |
| [XXXIII](xxxiii/comparison.md) | [dc8de6c](https://github.com/DauletBai/shanraq-rust/commit/dc8de6c) | Six adapters with adaptive drains and persistent local journal workers, plus a [paired comparison](xxxiii/longer.md) and [validation](xxxiii/verification.md) | Battery |
| [XXXIV](xxxiv/comparison.md) | [5b50cf6](https://github.com/DauletBai/shanraq-rust/commit/5b50cf67c1dc4fc3bcd3792127c6a5ba253d8d72) | Six adapters, [paired Native builds](xxxiv/paired-comparison.md), [longer payments](xxxiv/longer.md) and [response encoding](xxxiv/verification.md) | Battery |
| [XXXV](xxxv/README.md) | [Study](xxxv/payments.py) | Payment throughput and tail latency | Battery |
| [XXXVI](xxxvi/README.md) | [Study](xxxvi/sustained.py) | Extended books and recovery | Battery |
| [XXXVII](xxxvii/README.md) | [Study](xxxvii/) | Adaptive group commit | Battery |
| [XXXVIII](xxxviii/README.md) | [972dff4](https://github.com/DauletBai/shanraq-rust/commit/972dff4) | Large bursts and journal latency | Battery |
| [XXXIX](xxxix/README.md) | [a7e1df2](https://github.com/DauletBai/shanraq-rust/commit/a7e1df2) | Six HTTP adapters and [leaders by metric](xxxix/leaders.md) | Battery |
| [XL](xl/README.md) | [Candidate patch](xl/native-xl.patch) | Header framing, 128-client [comparisons](xl/comparison.md) and stage profiles | Battery |
| [XLI](xli/README.md) | [Writer](../../examples/shanraq-http/src/api.rs) | Journal timing and sustained payments | AC |
| [XLII](xlii/README.md) | [Paired results](xlii/comparison.md) | Adaptive startup deadlines · [Balanced retest](xlii/audit/README.md) | AC |
| [XLIII](xliii/README.md) | [Paired runner](../cross/paired.py) | Six adapters at 128 warm clients · summary only | Battery |

For XXXV through XLII, use the verification steps in each study. The commands below cover the earlier archive.

Low Power Mode was off during timed comparisons. Keep power conditions, payloads, transport policies, queue limits and run lengths separate. Within XXXIII every adapter shares the same payment implementation. The longer test compares the combined change to XXXII with a common load generator, rotating three binaries through all six orders four times. Use its results to assess the change under that workload. The short HTTP comparison alone does not isolate the writer.

## Inspect the data

Each directory includes Markdown and gzip-compressed original JSON. The files include per-request timings. No warmup, diagnostic or smoke-test traffic enters the published throughput medians. To verify and unpack a copy from the repository root, use Python 3.11 or later with assertions enabled.

```sh
work=$(mktemp -d)
cp -R benchmarks/results/. "$work/"
for stage in xxix xxx xxxi xxxii xxxiii xxxiv; do
  (cd "$work/$stage" && shasum -a 256 -c SHA256SUMS && gunzip ./*.json.gz) || exit 1
done
python3 -B benchmarks/cross/compare.py "$work/xxix/first.json" "$work/xxix/repeat.json"
python3 -B benchmarks/cross/compare.py "$work/xxx/ac1.json" "$work/xxx/ac2.json"
for stage in xxxi xxxii; do
  (cd "$work/$stage" && python3 -B combine.py && python3 -B sustained.py longer.json) || exit 1
done
python3 -B benchmarks/cross/compare.py --local "$work/xxxiii/first.json" "$work/xxxiii/repeat.json"
(cd "$work/xxxiii" && python3 -B sustained.py longer.json)
python3 -B benchmarks/cross/compare.py --local "$work/xxxiv/forward.json" "$work/xxxiv/reverse.json"
(cd "$work/xxxiv" && python3 -B combine.py && python3 -B sustained.py longer.json)
```

For new measurements, follow the [session runner](../cross/README.md#persistent-connections). Use a clean source tree, pinned cross-workspace dependencies and Rust 1.99.0. For the longer test, set CARGO_TARGET_DIR to the absolute path of the candidate tree's target directory. Build the preceding release in a separate clean archive and save its shanraq-cross executable as base/shanraq-cross in the candidate root. Build the candidate with the same flags in benchmarks/cross using cargo build --release --locked --offline --bins -j2. Run the stage's sustained.py without arguments from the candidate root. The longer workload uses one client binary for all three participants and checks all 1,024 receipts per run after restart.
