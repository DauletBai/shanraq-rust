"""Recompute the XLI and XLII comparison directly from archived durations."""
from collections import defaultdict
import gzip
import json
from pathlib import Path
from statistics import median
import sys

here = Path(__file__).resolve().parent
root = Path("benchmarks/results")
outputs = Path(sys.argv[1]) if len(sys.argv) > 1 else here


def check(condition):
    if not condition:
        raise ValueError("invalid series or timing")


def read(file, repeats):
    with gzip.open(file) as f:
        d = json.load(f)
    check(len(d["rounds"]) == repeats)
    check(d["hashes"]["before/server"] != d["hashes"]["after/server"])
    groups = defaultdict(list)
    for rows in d["rounds"]:
        seen = set()
        for row in rows:
            k = row["engine"], row["clients"], row["warmup"], row["version"]
            check(k not in seen)
            seen.add(k)
            r = row["run"]
            n = row["count"]
            latencies = sorted(r["samples_ns"])
            check(len(latencies) == n and 0 < latencies[0] <= latencies[-1] <= r["elapsed_ns"])
            check(r["connections"] == k[1] and r["checked_receipts"] == k[2] + n and not r["errors"])
            check(row["mode"] == "keep" and row["profile"] == "payment")
            rate = n * 10**9 / r["elapsed_ns"]
            p99 = latencies[(99*n - 1)//100]
            check(rate == r["ops_s"] and p99 == r["p99_ns"])
            groups[k].append((rate, p99 / 1e6))
    check(all(len(g) == repeats for g in groups.values()))
    return d, groups


def change(a,b):
    return f"{100*(b/a-1):+.2f}%"


cases = [(e,128,w) for w in (0,128) for e in ("native","hyper")]
archives = {}
for name in ("xli","xlii"):
    long, more = read(root / name / "long.json.gz", 4)
    archives[name] = long, more
new, runs = read(outputs / "balanced.json.gz", 16)
for name, (d, _) in archives.items():
    check(d["source"] == new["sources"][name] and d["hashes"]["load"] == new["hashes"]["load"])
    check(all(d[field] == new[field] for field in ["system","power","compiler"]))
orders = defaultdict(int)
for rows in new["rounds"]:
    first = rows[0]
    order = first["engine"], first["warmup"], first["version"]
    orders[order] += 1
    expected = [(e,w,v) for e in sorted(["native","hyper"],reverse=order[0]=="native")
                for w in sorted([0,128],reverse=bool(order[1]))
                for v in sorted(["before","after"],reverse=order[2]=="before")]
    check([(r["engine"],r["warmup"],r["version"]) for r in rows] == expected)
    check(all(r["clients"] == 128 and r["count"] == 896 for r in rows))
check(len(orders)==8 and set(orders.values())=={2})
print("# XLI and XLII · measurement audit\n")
print("## New balanced run · 128 connections\n")
print("| Case | XLI | XLII | Rate change | Rate wins | XLI p99 ms | XLII p99 ms |")
print("|---|---:|---:|---:|---:|---:|---:|")
for key in cases:
    a,b = [runs[key+(v,)] for v in ("before","after")]
    name = "Native" if key[0]=="native" else "Shanraq Hyper"
    label = "warm" if key[2] else "cold"
    x,y = [median(v[0] for v in rows) for rows in (a,b)]
    p,q = [median(v[1] for v in rows) for rows in (a,b)]
    wins = sum(i[0]<j[0] for i,j in zip(a,b))
    print(f"| {name} {label} | {x:,.0f} | {y:,.0f} | {change(x,y)} | {wins}/16 | {p:.3f} | {q:.3f} |")
print("\n## Evidence · short runs\n")
for title,version in [("XLI","before"),("XLII","after")]:
    print(f"- {title} · {new['started']} · server SHA-256 `{new['hashes'][version+'/server']}`")
print(f"\nCommon client SHA-256 `{new['hashes']['load']}`. {new['power']}.")
