# XLII · Adaptive commit scheduling

[Paired and control runs](comparison.md) · [Balanced short runs](audit/README.md)

The feature remains optional. Compare each candidate with the control in the same session. The long-book series uses four pairs of 128-client runs with 1,024 warmups and 64,512 timed synthetic payments. Three local journals share one device. Check recovery, tail latency and worst-run behavior alongside throughput.

The 64-client control rotates two slots using identical executables and one default build. The isolated 64-client series uses 24 pairs per transport with independent transport and build order. The separate balanced check covers cold and warm 128-client cases. Profiles are instrumented diagnostics and are excluded from throughput.

## Verify and reproduce

Use Python 3.11 or later from the root of this revision.

```sh
set -eu
study=benchmarks/results/xlii
(cd "$study" && shasum -a 256 -c SHA256SUMS)
python3 -B "$study/report.py" | cmp - "$study/comparison.md"
```

For fresh paired measurements, use an idle Mac with stable power, Rust 1.97.0 and cached workspace dependencies. The script reconstructs the two earlier versions in a temporary directory, checks source fingerprints, and uses offline, locked builds with up to two build jobs. It prints the workspace location and leaves it for inspection. The separate instrumented profiles are optional.

```sh
RUSTUP_TOOLCHAIN=1.97.0 sh benchmarks/results/xlii/reproduce.sh
```
