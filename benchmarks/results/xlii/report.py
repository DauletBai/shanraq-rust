"""Validate the XLII paired trials and the identical-binary control."""
from itertools import permutations
from pathlib import Path
import runpy
from statistics import median
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "xli"))
old = runpy.run_path(str(HERE.parent / "xli/report.py"))
require = old["require"]


def validate64(run):
    require(run["errors"] == 0 and run["connections"] == 64
            and run["checked_receipts"] == 960, "64-session receipts")
    for field, value in old["cross"]["timings"](run, 896).items():
        require(run[field] == value, "64-session timing " + field)


def isolated(folder, long):
    data = old["load"](folder / "isolated.json.gz")
    require(data["hashes"]["load"] == long["hashes"]["load"] and data["power"] == long["power"]
            and data["hashes"]["before/server"] != data["hashes"]["after/server"], "isolated setup")
    control(folder, data)
    require(len(data["rounds"]) == 24, "isolated rounds")
    groups = {e: {"before": [], "after": []} for e in ("native", "hyper")}
    for i, rows in enumerate(data["rounds"]):
        engines = ["native", "hyper"][::1 if i % 4 < 2 else -1]
        versions = ["before", "after"][::1 if i % 2 == 0 else -1]
        expected = [(e, v) for e in engines for v in versions]
        for row, (engine, version) in zip(rows, expected, strict=True):
            require((row["engine"], row["version"]) == (engine, version), "isolated order")
            validate64(row["run"])
            groups[engine][version].append(row["run"])
    print("## 64 sessions only · 24 pairs per transport\n")
    print("Same binaries, without other cases in between. The four combinations "
          "of transport order and build order each occur six times.\n")
    for engine, runs in groups.items():
        old["table"]((engine, 64, 64, 896), runs)
        order_effect(runs)
    return sum(map(len, data["rounds"]))


def order_effect(runs):
    print("| First build | XLI median req/s | XLII median req/s |")
    print("|---|---:|---:|")
    for start, first in enumerate(("XLI", "XLII")):
        a, b = [median(r["ops_s"] for r in runs[v][start::2]) for v in ("before", "after")]
        print(f"| {first} | {a:,.0f} | {b:,.0f} |")
    print()


def control(folder, short):
    archive = old["load"](folder / "control.json.gz")
    hashes = archive["hashes"]
    require(hashes["B"] == hashes["C"] == short["hashes"]["before/server"]
            and hashes["A"] != hashes["B"], "control binaries")
    require(archive["client"] == short["hashes"]["load"], "control client")
    require(archive["power"] == short["power"], "control power")
    print("### 64-client control · 64 warmup and 896 measured per run\n")
    print("A uses the default policy. B and C use the identical XLI executable. "
          "Each order occurs once per transport.\n")
    print("| Transport | Slot | Median req/s | Min–max | Median p99 ms |")
    print("|---|---|---:|---:|---:|")
    for engine, name in (("native", "Native"), ("hyper", "Shanraq Hyper")):
        samples = {k: [] for k in "ABC"}
        for i, (row, order) in enumerate(zip(archive["rounds"], permutations("ABC"), strict=True)):
            require(list(row) == ["native", "hyper"][::1 if i % 2 == 0 else -1]
                    and tuple(row[engine]) == order, "control order")
            for slot, run in row[engine].items():
                validate64(run)
                samples[slot].append(run)
        for slot, rows in samples.items():
            rates = [r["ops_s"] for r in rows]
            tail = median(r["p99_ns"] for r in rows) / 1e6
            print(f"| {name} | {slot} | {median(rates):,.0f} | "
                  f"{min(rates):,.0f}–{max(rates):,.0f} | {tail:.3f} |")
    print()


def main(folder):
    print("# XLII · Adaptive scheduling\n")
    selected = old["series"](folder, "Long books · 128-session policy")
    trial = old["series"](folder / "trial-data", "Long books · earlier trial")
    for k in ("compiler", "system", "power"):
        require(selected[k] == trial[k], k)
    for k in ("before/server", "load"):
        require(selected["hashes"][k] == trial["hashes"][k], k)
    require(selected["source"] != trial["source"], "duplicate trial")
    isolated(folder, selected)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve() if len(sys.argv)>1 else HERE)
