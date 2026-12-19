#!/bin/sh
# Leave the working tree untouched. Inspect the printed folder after the run.
set -eu
study=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$study/../../.." && pwd)
work=$(mktemp -d)
echo "Workspace $work"
cd "$work"
mkdir -p base trial bins paired/before paired/after books
tar -C "$root" --exclude=target --exclude=__pycache__ --exclude='*.journal' --exclude='*.key' --exclude='*.der' -cf source.tar Cargo.toml Cargo.lock crates examples benchmarks
tar -xf source.tar -C base
tar -xf source.tar -C trial
(cd base && git apply "$study/previous.patch")
(cd trial && git apply "$study/trial.patch")
for tree in base trial "$root"; do
    python3 -B - "$tree" <<'CHECK'
import gzip
import json
from pathlib import Path
import runpy
import sys
folder = Path(sys.argv[1])
bench = folder.resolve() / "benchmarks/results"
expected = {"base": "xli/long", "trial": "xlii/trial-data/long"}
record = expected.get(str(folder), "xlii/long")
with gzip.open(bench / (record + ".json.gz"), "rt") as stream:
    source = json.load(stream)["source"]
runner = runpy.run_path(str(bench / "xli/measure.py"))
runner["require"](runner["cross"]["fingerprint"]() == source, f"source mismatch for {folder}")
CHECK
done
export CARGO_BUILD_JOBS=2
build_server() {
    manifest=$1/Cargo.toml
    destination=$2
    export CARGO_TARGET_DIR="$work/target-$name"
    shift 2
    cargo build --locked --offline --release --manifest-path "$manifest" -p shanraq-http "$@"
    cp "$CARGO_TARGET_DIR/release/shanraq-http" "$destination"
}
name=base
build_server base bins/default
build_server base bins/xli --features burst-start
cp bins/xli paired/before/server
deps="$CARGO_TARGET_DIR/release/deps"
rustc --edition=2024 -O -L "dependency=$deps" --extern serde_json="$(ls "$deps"/libserde_json-*.rlib | head -1)" base/benchmarks/cross/src/bin/load.rs -o bins/load
cp bins/load paired/load
cp bins/load books/load
sed 's/"-p", "shanraq-http", "--target-dir"/"-p", "shanraq-http", "--features", "burst-start", "--target-dir"/' base/benchmarks/results/xxxvi/build.py >build-long.py
grep -q burst-start build-long.py
python3 -B build-long.py base books/before
python3 -B "$study/control.py" bins control.json.gz
for name in trial selected; do
    src=$root
    dest=$work
    if [ "$name" = trial ]; then
        src=$work/trial
        dest=$work/trial-data
        mkdir "$dest"
    fi
    if [ "$name" = selected ]; then build_server "$src" paired/after/server --features burst-start; fi
    python3 -B build-long.py "$src" "long-$name/build"
    mkdir -p books/after
    cp "long-$name/build/server" books/after/server
    python3 -B "$src/benchmarks/results/xli/measure.py" books long "$dest/long.json.gz"
done
python3 -B "$study/isolated.py" paired isolated.json.gz
python3 -B "$study/report.py" . >comparison.md
echo "Results in $work/comparison.md"
