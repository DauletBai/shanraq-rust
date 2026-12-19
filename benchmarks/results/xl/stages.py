"""Local instrumented runs, intentionally separate from the release binaries."""
import gzip
import json
import runpy
import sys
from pathlib import Path
from statistics import median

from measure import CROSS, power, require

capture = runpy.run_path(str(CROSS / "profile_native.py"))["capture"]


def measure(folder, output):
    results = dict(power=power(), before=[], after=[])
    for i in range(6):
        for name in ("before", "after")[::1 if i % 2 == 0 else -1]:
            require(results["power"] == power(), "supply change")
            run = capture(folder / name / "server", folder / "load", 128)
            results[name].append(dict(**run["stages"], client_ns=run["client"]["samples_ns"]))
    with gzip.open(output, "xt") as f:
        json.dump(results, f, separators=(",", ":"))


def summary(folder):
    with gzip.open(folder / "profile.json.gz") as f:
        data = json.load(f)
    print("## Instrumented Native · 1,024 cold payments per run · 6 pairs\n")
    print("Median of run percentiles. Group submission includes local voter work. "
          "The queue includes both backlog and collection. Percentiles cannot be added.\n")
    print("| Version | Median groups | Stage | p50 ms | p99 ms |")
    print("|---|---:|---|---:|---:|")
    for name, label in (("before", "XXXIX"), ("after", "XL")):
        rows = data[name]
        require(len(rows) == 6, "profile count")
        sizes = [r["group_size"] for r in rows]
        require(all(sum(g) == 1024 and 0 < min(g) <= max(g) <= 128 for g in sizes), "group sizes")
        for metric in ("queue_ns", "submit_ns", "local_batch_ns", "native_delivery_ns", "client_ns"):
            samples = [sorted(row[metric]) for row in rows]
            for group, values in zip(sizes, samples):
                count = {"submit_ns": len(group), "local_batch_ns": sum(v > 1 for v in group)}.get(metric, 1024)
                require(len(values) == count and count > 0, "profile length")
            p50, p99 = [median(a[(len(a)*p-1)//100] for a in samples)/1e6 for p in (50, 99)]
            print(f"| {label} | {median(map(len, sizes)):g} | {metric[:-3].replace('_', ' ')} "
                  f"| {p50:.4f} | {p99:.4f} |")
    print()


if __name__ == "__main__":
    measure(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
