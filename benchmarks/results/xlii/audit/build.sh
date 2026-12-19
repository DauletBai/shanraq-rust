#!/bin/sh
set -eu
root=$PWD
work=$1
cd "$work"
mkdir -p base current paired/before paired/after
tar -C "$root" --exclude=target --exclude=__pycache__ --exclude='*.journal' --exclude='*.key' --exclude='*.der' -cf source.tar Cargo.toml Cargo.lock crates examples benchmarks
tar -xf source.tar -C base
tar -xf source.tar -C current
(cd base && git apply benchmarks/results/xlii/previous.patch)
for tree in base current; do
    python3 -B - "$tree" <<'CHECK'
import gzip,json,runpy,sys
from pathlib import Path
bench=Path(sys.argv[1]).resolve()/'benchmarks/results'
runner=runpy.run_path(str(bench/'xli/measure.py'))
archive='xli' if sys.argv[1]=='base' else 'xlii'
with gzip.open(bench/archive/'long.json.gz') as f:
    source=json.load(f)['source']
runner['require'](runner['cross']['fingerprint']()==source, 'source mismatch')
print(archive,source)
CHECK
done
export CARGO_BUILD_JOBS=2
for tree in base current; do
    dest=before
    if [ "$tree" = current ]; then dest=after; fi
    export CARGO_TARGET_DIR="$work/target-$tree"
    cargo build --locked --offline --release --manifest-path "$tree/Cargo.toml" -p shanraq-http --features burst-start
    cp "$CARGO_TARGET_DIR"/release/shanraq-http "paired/$dest/server"
done
deps=target-base/release/deps
rustc --edition=2024 -O -L "dependency=$deps" --extern serde_json="$(ls "$deps"/libserde_json-*.rlib | head -1)" base/benchmarks/cross/src/bin/load.rs -o paired/load
shasum -a 256 paired/*/server paired/load
