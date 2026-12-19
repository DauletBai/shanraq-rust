# Balanced short-payment check

[Verified comparison](comparison.md) · [Samples](balanced.json.gz)

The runner crosses the two possible orders of each factor (transport, warmup, build) twice. Each of the 128 runs uses 128 loopback connections, 0 or 128 warmup payments and 896 timed payments. Each row represents 16 pairs. The runner verifies the client digest against the long-book archives and uses isolated build directories. Compare medians within this session. An improvement in one row does not establish a general speedup.

From the root of the measured checkout, verify the archives and regenerate the comparison.

```sh
set -eu
audit=benchmarks/results/xlii/audit
for d in benchmarks/results/xli benchmarks/results/xlii "$audit"; do
    (cd "$d" && shasum -a 256 -c SHA256SUMS)
done
python3 -B "$audit/check.py" | cmp - "$audit/comparison.md"
```

For a fresh run on the same Mac with the same toolchain, cached dependencies and AC power, use a fresh temporary directory. Review the output in that directory.

```sh
set -eu
audit=benchmarks/results/xlii/audit
work=$(mktemp -d)
echo "$work"
sh "$audit/build.sh" "$work"
python3 -B "$audit/measure_balanced.py" "$work" "$work/balanced.json.gz"
python3 -B "$audit/check.py" "$work" > "$work/comparison.md"
```
