#!/bin/sh
# Run in a clean checkout of this revision. All builds use temporary directories.
set -eu
study=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$study/../../.." && pwd)
work=$(mktemp -d)
echo "Temporary workspace $work"
cd "$work"
mkdir base combined
git -C "$root" archive a7e1df21d5069f40dbea009d511391a41532efb8 Cargo.lock Cargo.toml crates examples benchmarks > base.tar
tar -xf base.tar -C base
cp -R base candidate
cp -R base diagnostic
(cd candidate && git apply "$study/candidate.patch")
(cd diagnostic && git apply "$study/instrument.patch")
mkdir -p candidate/benchmarks/results/xli short/before short/after
cp "$study/measure.py" candidate/benchmarks/results/xli/
cp -R "$study/../xl" candidate/benchmarks/results/
export CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR="$work/target"
build() {
    export CARGO_TARGET_DIR="$work/target-$1"
    manifest=$1/Cargo.toml
    destination=$2
    shift 2
    cargo build --locked --offline --release --manifest-path "$manifest" -p shanraq-http "$@"
    cp "$CARGO_TARGET_DIR/release/shanraq-http" "$destination"
}
build base short/before/server
deps="$CARGO_TARGET_DIR/release/deps"
rustc --edition=2024 -O -L "dependency=$deps" --extern serde_json="$(ls "$deps"/libserde_json-*.rlib | head -1)" base/benchmarks/cross/src/bin/load.rs -o short/load
python3 -B base/benchmarks/results/xxxvi/build.py base long/before
cp short/load long/load
build diagnostic original --features latency-profile
build candidate final --features latency-profile

python3 -B base/benchmarks/results/xxxvi/build.py candidate combined-build/after
mkdir long/after
cp combined-build/after/server long/after/server
python3 -B "$study/capture.py" original short/load combined/original.json.gz
python3 -B "$study/capture.py" final short/load combined/final.json.gz
python3 -B candidate/benchmarks/results/xli/measure.py long long combined/long.json.gz
mkdir selected
tar -C "$root" --exclude=target --exclude=__pycache__ -cf selected.tar Cargo.toml Cargo.lock crates examples benchmarks
tar -xf selected.tar -C selected
(cd selected && git apply "$study/../xlii/previous.patch")
sed 's/"-p", "shanraq-http", "--target-dir"/"-p", "shanraq-http", "--features", "burst-start", "--target-dir"/' base/benchmarks/results/xxxvi/build.py > build-opt.py
grep -q burst-start build-opt.py
python3 -B build-opt.py selected selected-build/opt
cp selected-build/opt/server long/after/server
python3 -B selected/benchmarks/results/xli/measure.py long long long.json.gz
python3 -B "$study/report.py" . > comparison.md
echo "Results in $work/comparison.md"
