"""Validate a complete run and print an English Markdown report."""
import gzip
import json
from pathlib import Path
from statistics import median

from payments import CASES, NAMES, ORDERS, require


def report(data):
    cases = data["cases"]
    power = data["power"]
    require(len(power) == 1 + 2 * len(ORDERS) * len(CASES) and len(set(power)) == 1,
            "power samples missing or inconsistent")
    require(len(data["inputs"]["files"]) == len(set(data["inputs"]["files"].values())) == 3,
            "wrong binary set")
    print("# XXXV · Local payment throughput and latency\n")
    print(data["system"], data["rustc"], data["started"], power[0], sep=" · ")
    print("""
Both transports run the same local payment service. Compare each transport with its own
XXXIV build. All 12 rounds count. Rates are medians with full ranges. Latency is
the median of per-round nearest-rank p99 values in milliseconds. A negative latency
change is faster. Wins count paired rounds with higher throughput. Cold includes
connection setup. Warm reuses sockets after the listed untimed transfers.
""")
    total = checks = 0
    for i in [0, 2]:
        print("## " + NAMES[i].split()[1] + "\n")
        print("| Clients | Timed | Warmup | XXXIV /s (range) | XXXV /s (range) | Rate change | p99 before (range) | p99 after (range) | p99 change | Rate wins |")
        print("|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
        for (c, n, warm), case in zip(CASES, cases, strict=True):
            require(case["profile"] == "payment" and case["mode"] == "keep" and
                    (case["clients"], case["count"], case["warmup"]) == (c, n, warm), "case changed")
            rates, tails = [[], []], [[], []]
            for order, row in zip(ORDERS, case["runs"], strict=True):
                require(list(row) == order, "unbalanced order")
                for k, name in enumerate(NAMES[i:i+2]):
                    r = row[name]
                    values = sorted(r["samples_ns"])
                    require(r["errors"] == 0 and r["connections"] == c and
                            r["checked_receipts"] == n + warm, "request or recovery failure")
                    require(len(values) == n and 0 < values[0] <= values[-1] == r["max_ns"]
                            <= r["elapsed_ns"], "invalid timing")
                    require(all(r[f"p{p}_ns"] == values[(p*n-1)//100] for p in (50, 95, 99)),
                            "invalid percentile")
                    rate = n * 1e9 / r["elapsed_ns"]
                    require(rate == r["ops_s"], "invalid rate")
                    rates[k].append(rate)
                    tails[k].append(r["p99_ns"] / 1e6)
                    total += n
                    checks += n + warm
            a, b = (median(t) for t in tails)
            old, new = [f"{median(t):.3f} ({min(t):.2f}–{max(t):.2f})" for t in tails]
            before, after = rates
            wins = sum(y > x for x, y in zip(before, after))
            lines = [f"{median(t):,.1f} ({min(t):,.0f}–{max(t):,.0f})" for t in rates]
            print(f"| {c} | {n} | {warm} | {lines[0]} | {lines[1]} | "
                  f"{median(after)/median(before)-1:+.2%} | {old} | {new} | "
                  f"{b/a-1:+.2%} | {wins}/{len(ORDERS)} |")
        print()
    print(f"{len(CASES)*len(ORDERS)*len(NAMES)} runs · {total:,} timed synthetic payments · "
          f"{checks:,} receipts checked after restart · 0 errors.")
    print("\n[Protocol and limitations](README.md)")


if __name__ == "__main__":
    with gzip.open(Path(__file__).with_name("paired.json.gz"), "rt") as src:
        report(json.load(src))
