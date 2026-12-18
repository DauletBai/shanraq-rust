# XXXIX · Six HTTP adapters under equal payment work

[All 20 cases](comparison.md) · [Leaders and changes in direct Hyper](leaders.md) · [First series](forward.json.gz) · [Mirrored repeat](reverse.json.gz)

The same client measured two workloads. JSON constructs a receipt without a ledger. Payments authenticate an operator, validate a synthetic transfer, audit it and persist it through one shared Shanraq writer and three local journals. These are six HTTP entry points to the same service. They do not compare six independent ledgers.

Shanraq Native parses HTTP/1.1 directly. Both direct Hyper and Shanraq Hyper use the same Hyper connection loop. The former matches three paths inline, the latter uses Shanraq's route resolver. Axum and Laravel Rust use their routers. Optional global middleware is disabled in Laravel Rust. Actix Web converts the request and response types for the same handler. The test includes these integration costs. It cannot establish a universal framework ranking.

The MacBook ran on battery with Low Power Mode off. Each server used one HTTP worker, HTTP/1.1 loopback, no TLS and one outstanding request per connection. Cold includes socket setup. Warm uses 64 untimed requests or 128 at 128 clients. The 16-client control creates fresh connections. The 128-client case opts into a 128-entry writer and times 896 payments or 4,096 JSON responses. Other cases retain a 64-entry writer, including the fresh-connection control. The 128-client warm payment test fills the standard 1,024-entry book. This is a short burst. The [earlier long-book study](../xxxviii/README.md) uses different binaries, durations and limits.

Each adapter occupies each position twice across two mirrored series. The median uses all 12 rounds in each cell. A small difference or a first-place count does not guarantee a repeatable lead. Startup ends at the listening announcement. RSS covers the entire server including startup. Every payment run includes journal and receipt verification after process restart, outside timing. Smoke checks and preflight requests are excluded. Comparisons to XXXIV use matched settings and versions, but the shared writer changed. Historical differences include machine variability.

## Reproduce

Use the workspace at this commit, Python 3.11 or later and Rust 1.99.0. Run from the repository root. Use a temporary directory for output and keep the machine otherwise idle.

```sh
set -eu
out=$(mktemp -d)
cd benchmarks/cross
export RUSTUP_TOOLCHAIN=1.99.0
cargo fetch --locked
python3 -B run.py --sessions --burst --smoke > "$out/smoke.json"
python3 -B run.py --sessions --burst > "$out/first.json"
python3 -B run.py --sessions --burst --reverse > "$out/second.json"
python3 -B compare.py --local "$out/first.json" "$out/second.json"
cd ../results/xxxix
shasum -a 256 -c SHA256SUMS
python3 -B leaders.py | cmp - leaders.md
python3 -B leaders.py --json > "$out/rust-cross.json"
python3 -B leaders.py --history > "$out/rust-hyper-history.json"
```

The final four commands check and export the archived measurements. The two new JSON files stay separate. To recalculate the full archive table, decompress forward.json.gz and reverse.json.gz and pass those files to compare.py in that order.
