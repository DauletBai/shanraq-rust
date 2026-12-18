# XXXVII · Adaptive group commit

[All results](comparison.md) · [Raw samples](data.json.gz) · [Writer policy](../../../examples/shanraq-http/README.md#group-commit)

## Findings

At 128 clients, all eight warm candidate runs averaged over 11,000 payments/s. Native improved from a median of 9,921 to 11,449 (+15.4%). Hyper went from 9,939 to 11,717 (+17.9%). Neither fell below 10,000 completions in any full one-second window during these runs. The lowest rolling counts were 10,301 and 10,399. Each timed candidate run lasted only about 5.4 to 5.7 seconds. Neither transport reached 15,000 in any aligned full second under warm load.

The latency result is mixed. Median warm p99 fell 7.0% on Hyper at 128 clients but rose 1.4% on Native. Native also had a higher cold p99 at 128 clients. At 64 clients both improved warm throughput by less than 3%, and cold Hyper throughput fell 2.4%. Keep Hyper as the default and the higher session limit opt-in. The cold 128-client bursts ended in less than a second. Their rates cannot establish sustained performance.

## Question

Can the HTTP writer complete 10,000 synthetic payments per second throughout a growing book while reducing p99 latency? Check each transport at the same concurrency. For each warm case count both whole runs and complete one-second intervals above the threshold. Faster runs have fewer intervals. Every payment still counts in the run rate. The 15,000/s column tracks the next goal.

## What changed

The local writer used to remember just the size of its last burst. Under load that could leave a backlog waiting through a second journal sync. Now it samples the queue before waking the group and adds those jobs to the next target, up to capacity. It keeps the same collection deadline. Reads still end the group and every caller gets a separate decision. No changes to credentials, role checks, duplicate handling, audit, journal synchronization, voting, ledger or recovery.

An exploratory Native profile at 128 clients saw 806 groups for 65,536 payments before the change and 603 after. Mean group size went from 81.3 to 108.7 and mean queue wait from 4.92 to 1.93 ms. At 64 clients both writers averaged about 64 payments per group. These single diagnostic runs used instrumentation. They are excluded from all comparison tables.

## Protocol

- Two fresh release builds of the same example with the same root lockfile, one load client, two transports and one host. The control comes from the local XXXVI sources. Its shared source fingerprint must match the archived XXXVI run. Use the reverse patch below to recover those files. Rebuilding in another directory can change a binary hash.
- The unchanged [XXXVI builder](../xxxvi/build.py) raises the posting limit from 1,024 to 65,536 and the absolute socket deadline from four to 90 seconds in both disposable copies. Neither adjustment applies to the normal example. The paired runner exposes each binary to the [same measurement and recovery code](../xxxvi/sustained.py) through a separate temporary directory. Each directory points to its own server and the common client.
- A single machine hosts the service, three voter journals on one disk and the Rust client. Each HTTP/1.1 loopback socket has one outstanding request. Each authenticated JSON request moves one synthetic KZT minor unit from BANK-A to BANK-B with a distinct ID. No TLS or remote services. The test covers a closed loop. It cannot establish a production rate, networked quorum latency, loss-of-power safety or a sustained service level over hours.
- Cold runs time 8,192 postings including connection setup. Warm runs time 64,512 postings after 1,024 untimed postings on the same connections. Both start with a fresh process and book. Their different lengths make them unsuitable for estimating the cost of connection setup by subtraction.
- Each case has four rounds. Every configuration takes each position once. Case order alternates. No profile, failed request, retry or partial run enters the rate. A failed check aborts the series. The runner records the power source before and after each run on macOS.
- After every timed run the client verifies every response. The runner kills the server, checks all three original journal chains and their ordered contents, reopens the book and verifies all receipts, balances, replay and conflict handling. It also checks capacity rejection on full books. These checks are outside timing.
- The report recomputes latencies and rates from per-request timings, checks each lane for overlapping requests and uses median per-round percentiles. Full seconds start at the timing barrier. For the rolling minimum, also slide the left boundary to each completion timestamp for which a full second remains. This covers every possible decrease, including simultaneous departures. Overlapping window counts are correlated. The archive contains timings, counts and hashes. It excludes secrets and journals. Repeat the experiment to rerun the recovery checks.

## Reproduce

Use Python 3.11 or later, the compiler listed in the report and cached dependencies. From the workspace root verify the archive, then prepare the control in a new temporary directory.

```sh
set -eu
study="$PWD/benchmarks/results/xxxvii"
(cd "$study" && shasum -a 256 -c SHA256SUMS)
python3 -B "$study/results.py" | cmp - "$study/comparison.md"
work=$(mktemp -d)
mkdir "$work/control"
tar --exclude=target --exclude=results -cf - Cargo.toml Cargo.lock crates examples benchmarks | tar -xf - -C "$work/control"
(cd "$work/control" && git apply "$study/xxxvi.patch")
python3 -B "$study/results.py" --check-sources "$work/control"
```

Keep the power source unchanged, disable Low Power Mode on macOS and avoid concurrent builds. Run from the same shell. Keep repeats separate from the archive.

```sh
python3 -B "$study/../xxxvi/build.py" "$work/control" "$work/bin/before"
python3 -B "$study/../xxxvi/build.py" . "$work/bin/after"
deps="$work/bin/target/release/deps"
rustc --edition 2024 -O -L "dependency=$deps" \
  --extern serde_json="$(ls "$deps"/libserde_json-*.rlib | head -1)" \
  benchmarks/cross/src/bin/load.rs -o "$work/bin/load"
python3 -B "$study/compare.py" "$work/bin" > "$work/repeat.json.gz"
python3 -B "$study/results.py" "$work/repeat.json.gz"
```
