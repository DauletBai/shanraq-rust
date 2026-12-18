"""Recompute every statistic from the archived request timings."""
import gzip
import json
import subprocess
from pathlib import Path
from statistics import median
import sys

from sustained import CASES, NAMES, ORDERS, ROOT, cross, require

SECOND = 1_000_000_000


def validate(run, clients, warmup, count):
    elapsed = run["elapsed_ns"]
    samples = run["samples_ns"]
    ends = run["finished_ns"]
    require(run["connections"] == clients and run["receipts"] == count + warmup,
            "workload or recovery count changed")
    require(run["peak_bytes"] > 0 and run["recovery_ns"] > 0, "missing resource data")
    require(len(samples) == len(ends) == count and max(ends) == elapsed
            and all(0 < t <= end for t, end in zip(samples, ends)), "invalid timings")
    # The client emits in payment ID order. Each lane has one outstanding payment.
    require(all(ends[i-clients] <= ends[i] - samples[i] for i in range(clients, count)),
            "overlapping requests on one connection")
    ordered = sorted(samples)
    require(run["ops_s"] == count * SECOND / elapsed and run["max_ns"] == ordered[-1]
            and all(run[f"p{p}_ns"] == ordered[(count*p-1)//100] for p in (50, 95, 99)),
            "incorrect rate or latency")
    windows = [0] * (elapsed // SECOND)
    for end in ends:
        index = (end - 1) // SECOND
        if index < len(windows):
            windows[index] += 1
    first = sum(4*t <= elapsed for t in ends)
    last = sum(4*t > 3*elapsed for t in ends)
    return dict(windows=windows, first=4*first*SECOND/elapsed, last=4*last*SECOND/elapsed)


def summary(values, digits=0):
    return (f"{median(values):,.{digits}f} "
            f"({min(values):,.{digits}f}–{max(values):,.{digits}f})")


def report(data):
    power = data["power"]
    require(len(set(power)) == 1, "power state changed")
    hashes = data["hashes"]
    require(set(hashes) == {"before/server", "after/server", "load"}
            and len(set(hashes.values())) == 3
            and all(len(bytes.fromhex(h)) == 32 for h in [*hashes.values(), data["source"]]),
            "invalid input set")
    print("# XXXVI · Payment throughput and journal recovery\n")
    print(data["system"], data["compiler"], data["start"], power[0], sep=" · ")
    print("""
All four rounds count. Parentheses show the full range around the median.
Latency columns use the median of per-round nearest ranks. Reopen measures
process launch through readiness after a forced stop. Peak RSS covers the
original server process. The client and recovery checks run separately.
Compare builds at 64 clients only. The 128-client case changes concurrency.
""")
    timed = receipts = runs = 0
    for (c, w, n), case in zip(CASES, data["cases"], strict=True):
        require((case["clients"], case["warmup"], case["count"]) == (c, w, n),
                "unexpected case")
        names = [name for name in NAMES if c == 64 or name.startswith("XXXVI ")]
        stats = {name: [] for name in names}
        for order, row in zip(ORDERS, case["runs"], strict=True):
            require(list(row) == [name for name in order if name in names], "order changed")
            for name, r in row.items():
                stats[name].append({**r, **validate(r, c, w, n)})
                timed += n
                receipts += w+n
                runs += 1
        print(f"## {'Warm' if w else 'Cold'} · {c} clients · {w:,} warmup · {n:,} timed\n")
        print("| Build | Payments/s | p50 ms | p95 ms | p99 ms | Reopen ms | Peak MiB |")
        print("|---|---:|---:|---:|---:|---:|---:|")
        for name, rows in stats.items():
            def values(key, unit=1):
                return [r[key]/unit for r in rows]
            print(f"| {name} | {summary(values('ops_s'))} | "
                  f"{median(values('p50_ns', 1e6)):.2f} | {median(values('p95_ns', 1e6)):.2f} | "
                  f"{summary(values('p99_ns', 1e6), 2)} | {summary(values('recovery_ns', 1e6))} | "
                  f"{median(values('peak_bytes', 2**20)):.1f} |")
        print()
        if w:
            print("| Build | First quarter /s | Last quarter /s | Full seconds ≥10k | ≥15k | Best second /s |")
            print("|---|---:|---:|---:|---:|---:|")
            for name, rows in stats.items():
                sec = [x for r in rows for x in r["windows"]]
                print(f"| {name} | {median(r['first'] for r in rows):,.0f} | "
                      f"{median(r['last'] for r in rows):,.0f} | "
                      f"{sum(x >= 10000 for x in sec)}/{len(sec)} | "
                      f"{sum(x >= 15000 for x in sec)}/{len(sec)} | {max(sec):,} |")
            print()
    require(len(power) == 2*runs + 1, "missing power observations")
    print(f"{runs} runs · {timed:,} timed payments · {receipts:,} receipts checked after restart "
          f"· {len(power)} power observations.\n")
    print("Quarters use elapsed time. Each full second counts completions in (start, end]. "
          "Only the full-second columns omit the trailing fraction. "
          "These are short, closed-loop tests on one host. See the [protocol](README.md).")


def check_sources(control, candidate):
    # A separate interpreter keeps the control's local imports out of this process.
    script = str((control / "benchmarks/cross/run.py").resolve())
    digest = subprocess.check_output(
        [sys.executable, "-B", "-c",
         'import runpy,sys; print(runpy.run_path(sys.argv[1])["fingerprint"]())', script],
        text=True).strip()
    with gzip.open(ROOT / "benchmarks/results/xxxv/paired.json.gz", "rt") as stream:
        require(json.load(stream)["inputs"]["source"] == digest, "control changed")
    require(candidate == cross["fingerprint"](), "candidate changed")
    print("Both source fingerprints match.")


if __name__ == "__main__":
    archive = Path(__file__).with_name("data.json.gz")
    if len(sys.argv) == 3 and sys.argv[1] == "--check-sources":
        with gzip.open(archive, "rt") as stream:
            check_sources(Path(sys.argv[2]), json.load(stream)["source"])
    else:
        with gzip.open(sys.argv[1] if len(sys.argv) > 1 else archive, "rt") as stream:
            report(json.load(stream))
