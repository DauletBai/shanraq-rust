"""Recalculate paired rates, latency and stability from request-level measurements."""
from bisect import bisect_right
import gzip
import json
from pathlib import Path
from statistics import median
import subprocess
import sys

from compare import CASES, HERE, NAMES, ORDERS, cross, require
from report import SECOND, summary, validate


def read(path):
    with gzip.open(path, "rt") as stream:
        return json.load(stream)


def sources(control):
    # Separate processes prevent Python from reusing the candidate's imports.
    script = str((control / "benchmarks/cross/run.py").resolve())
    digest = subprocess.check_output([
        sys.executable, "-B", "-c",
        'import runpy,sys; print(runpy.run_path(sys.argv[1])["fingerprint"]())', script],
        text=True).strip()
    require(digest == read(HERE.parent / "xxxvi/data.json.gz")["source"], "control changed")
    require(cross["fingerprint"]() == read(HERE / "data.json.gz")["source"], "candidate changed")
    print("Both source fingerprints match.")


def rolling_minimum(ends):
    """Minimum number of completions over all (t, t+1s] in a timed run."""
    ordered = sorted(ends)
    require(ordered[-1] >= SECOND, "no full second")
    worst = bisect_right(ordered, SECOND)
    # A count can decrease only as a completion leaves on the left.
    # At tied timestamps the last index gives the true count.
    for i, t in enumerate(ordered, 1):
        if t + SECOND > ordered[-1]:
            break
        worst = min(worst, bisect_right(ordered, t + SECOND, lo=i) - i)
    return worst


def observations(data):
    hashes = data["hashes"]
    require(set(hashes) == {"before/server", "after/server", "load"}
            and len(set(hashes.values())) == 3
            and all(len(bytes.fromhex(h)) == 32 for h in [*hashes.values(), data["source"]]),
            "invalid binary or source hashes")
    expected = len(CASES) * len(ORDERS) * len(NAMES)
    require(len(data["power"]) == 2*expected + 1 and len(set(data["power"])) == 1,
            "missing or inconsistent power samples")
    for (c, w, n), case in zip(CASES, data["cases"], strict=True):
        require((case["clients"], case["warmup"], case["count"]) == (c, w, n),
                "workload changed")
        stats = {name: [] for name in NAMES}
        for order, row in zip(ORDERS, case["runs"], strict=True):
            require(list(row) == order, "unbalanced measurement order")
            for name, run in row.items():
                extra = validate(run, c, w, n)
                require(not w or extra["windows"], "warm run shorter than one second")
                stats[name].append({**run, **extra})
        yield c, w, n, stats


def change(rows, control, field):
    def mid(group):
        return median(r[field] for r in group)
    return f"{100*(mid(rows)/mid(control)-1):+.1f}%"


def show(data):
    cases = list(observations(data))
    print("# XXXVII · Adaptive group commit\n")
    print(data["system"], data["compiler"], data["start"], data["power"][0], sep=" · ")
    print("""
Each row includes all four rounds. Ranges show the minimum and maximum.
Compare the same transport and client count. Changes use unrounded medians
relative to the XXXVI control. Lower p99 is better. Reopen covers process
launch through recovered readiness. Peak RSS covers the original server.
""")
    total = checks = runs = 0
    for c, w, n, stats in cases:
        print(f"## {'Warm' if w else 'Cold'} · {c} clients · {w:,} warmup · {n:,} timed\n")
        print("| Build | Payments/s | Change | p50 ms | p99 ms | Change | Reopen ms | Peak MiB |")
        print("|---|---:|---:|---:|---:|---:|---:|---:|")
        for name, rows in stats.items():
            control = stats["XXXVI " + name.split()[1]]
            def delta(field):
                return "—" if rows is control else change(rows, control, field)
            print(f"| {name} | {summary([r['ops_s'] for r in rows])} | {delta('ops_s')} | "
                  f"{median(r['p50_ns'] for r in rows)/1e6:.2f} | "
                  f"{summary([r['p99_ns']/1e6 for r in rows], 2)} | {delta('p99_ns')} | "
                  f"{median(r['recovery_ns'] for r in rows)/1e6:.0f} | "
                  f"{median(r['peak_bytes'] for r in rows)/2**20:.1f} |")
            total += n * len(rows)
            checks += (w+n) * len(rows)
            runs += len(rows)
        print()
        if not w:
            continue
        print("| Build | First quarter /s | Last quarter /s | Rounds ≥10k | Seconds ≥10k | Seconds ≥15k | Worst – best second | Rolling minimum |")
        print("|---|---:|---:|---:|---:|---:|---:|---:|")
        for name, rows in stats.items():
            sec = [x for r in rows for x in r["windows"]]
            worst = min(rolling_minimum(r["finished_ns"]) for r in rows)
            print(f"| {name} | {median(r['first'] for r in rows):,.0f} | "
                  f"{median(r['last'] for r in rows):,.0f} | "
                  f"{sum(r['ops_s'] >= 10000 for r in rows)}/{len(rows)} | "
                  f"{sum(x >= 10000 for x in sec)}/{len(sec)} | "
                  f"{sum(x >= 15000 for x in sec)}/{len(sec)} | {min(sec):,}–{max(sec):,} | {worst:,} |")
        print()
        if c == 128:
            print("### Individual warm runs at 128 clients\n")
            print("| Build | Round | Payments/s | p99 ms | Seconds below 10k | Completions by full second |")
            print("|---|---:|---:|---:|---:|---|")
            for name, rows in stats.items():
                for i, r in enumerate(rows, 1):
                    sec = r["windows"]
                    rates = " · ".join(f"{n:,}" for n in sec)
                    print(f"| {name} | {i} | {r['ops_s']:,.0f} | {r['p99_ns']/1e6:.2f} | "
                          f"{sum(x < 10000 for x in sec)}/{len(sec)} | {rates} |")
            print()
    print(f"{runs} runs · {total:,} timed payments · {checks:,} receipts checked after restart "
          f"· {len(data['power'])} power samples.\n")
    print("Latency uses per-round nearest ranks. Quarters split elapsed time. "
          "Full seconds count completions in (start, end] from the timing barrier. "
          "Rolling minimum checks every possible full second inside each run, including windows ending in the final fraction. See [method and limitations](README.md).")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--check-sources":
        sources(Path(sys.argv[2]))
    else:
        show(read(sys.argv[1] if len(sys.argv) > 1 else HERE / "data.json.gz"))
