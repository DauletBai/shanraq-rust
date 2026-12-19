# XLI · Journal timing

[Paired long books](comparison.md) · [Raw timing data](long.json.gz)

Four pairs of grouped Native runs use 128 persistent clients, 1,024 warmups and 64,512 timed synthetic payments. Each book runs on one Mac and shares local storage across three journals. The controls use the original writer. The optional burst-start feature changes startup collection. A separate trial also combined writes. The control changes between sessions, so interpret each pair within its own study.

Separate diagnostic profiles measure frame preparation, writes, sync and worker drain. Intervals overlap. These profiles cannot establish release throughput.

## Verify and reproduce

Run these commands at the root of this revision with Python 3.11 or later.

```sh
set -eu
study=benchmarks/results/xli
(cd "$study" && shasum -a 256 -c SHA256SUMS)
python3 -B "$study/report.py" | cmp - "$study/comparison.md"
```

For fresh measurements, use an idle Mac on stable power with Rust 1.97.0 and cached workspace dependencies. The script needs the original control commit. It builds temporary copies and prints their location. Keep enough room for both release targets and the transient voter files. The script leaves its output in that temporary folder for review.

```sh
RUSTUP_TOOLCHAIN=1.97.0 sh benchmarks/results/xli/reproduce.sh
```
