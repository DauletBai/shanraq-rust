"""Verify every timed request and reproduce the tables from the two archives."""
import gzip
import json
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

from measure import NAMES, order, require, timings

LABELS = dict(zip(NAMES, ("Shanraq Native (XXXIX)", "Native XL (candidate)", "Shanraq Hyper", "Hyper",
                          "Axum", "Actix Web", "Laravel Rust"), strict=True))


def read(folder, kind):
    with gzip.open(folder / (kind + ".json.gz")) as f:
        archive = json.load(f)
    short = kind == "short"
    require(archive["kind"] == kind, "wrong study")
    groups = defaultdict(lambda: defaultdict(list))
    expected = {(p, w, n) for p, n in (("json", 4096), ("payment", 896))
                for w in (0, 128)} if short else {("payment", 1024, 64512)}
    rounds = 14 if short else 4
    for c in archive["cases"]:
        key = c["profile"], c["warmup"], c["count"]
        require(key in expected and c["clients"] == 128 and c["mode"] == "keep", "wrong case")
        run = c["run"]
        require(run["connections"] == 128 and run["errors"] == 0, "connection or request error")
        require(all(run[k] == v for k, v in timings(run, key[2]).items()), "timings mismatch")
        if key[0] == "payment":
            require(run["checked_receipts"] == sum(key[1:]), "receipt count mismatch")
        if not short:
            ends = run["finished_ns"]
            require(len(ends) == key[2] and max(ends) == run["elapsed_ns"] and
                    all(a <= b for a, b in zip(run["samples_ns"], ends)), "bad completions")
        groups[key][c["round"]].append((c["adapter"], run))
    require(set(groups) == expected, "missing group")
    for runs in groups.values():
        require(set(runs) == set(range(1, rounds + 1)), "missing rounds")
        for i, row in runs.items():
            names = order(i-1) if short else NAMES[:2][::1 if i % 2 else -1]
            require([a for a, _ in row] == names, "incomplete or reordered round")
    return archive, groups


def table(key, rounds):
    profile, warm, count = key
    title = "JSON" if profile == "json" else "Payments"
    print(f"## {title} · {'warm' if warm else 'cold'} · {count:,} timed · {len(rounds)} rounds\n")
    data = defaultdict(list)
    for i in sorted(rounds):
        for name, run in rounds[i]:
            data[name].append(run)
    timing = "startup_ns" if profile == "json" or count == 896 else "recovery_ns"
    metrics = ["ops_s", "p50_ns", "p95_ns", "p99_ns", "max_ns", "peak_rss_bytes", timing]
    values = {a: {k: median(r[k] for r in rows) for k in metrics} for a, rows in data.items()}
    best = {k: (max if k == "ops_s" else min)(row[k] for a, row in values.items()
            if a != "native") for k in metrics}
    print("| Adapter | req/s | Rate range | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB | " +
          ("Start" if timing == "startup_ns" else "Reopen") + " ms |")
    print("|---|" + "---:|" * 9)
    for name in sorted(data, key=lambda n: (n == "native", -values[n]["ops_s"])):
        rates = [r["ops_s"] for r in data[name]]
        cells = [LABELS[name]]
        for k in metrics:
            v = values[name][k]
            cell = f"{v:,.0f}" if k == "ops_s" else f"{v / (2**20 if k == 'peak_rss_bytes' else 1e6):.3f}"
            if name != "native" and best[k] == v and len(data) > 2:
                cell = "**" + cell + "**"
            cells.append(cell)
            if k == "ops_s":
                cells.append(f"{min(rates):,.0f}–{max(rates):,.0f}")
            if k == "p99_ns":
                cells.append(f"{max(r['p99_ns'] for r in data[name])/1e6:.3f}")
        print("| " + " | ".join(cells) + " |")
    print("\n| Native XL vs | Rate change | Higher rate | p99 change | Lower p99 |")
    print("|---|---:|---:|---:|---:|")
    for name in ("control", "shanraq", "hyper", "axum", "actix", "laravel"):
        if name not in data:
            continue
        cells = [LABELS[name]]
        for k, sign in (("ops_s", 1), ("p99_ns", -1)):
            change = 100 * (values["native"][k] / values[name][k] - 1)
            wins = sum(sign*(a[k]-b[k]) > 0 for a,b in zip(data["native"], data[name]))
            cells.extend([f"{change:+.2f}%", f"{wins}/{len(rounds)}"])
        print("| " + " | ".join(cells) + " |")
    print()


def scanner(folder):
    rows = defaultdict(lambda: defaultdict(list))
    for line in (folder / "scan.txt").read_text().splitlines():
        size, candidate, ns = line.split()
        rows[int(size)][candidate].append(float(ns))
    print("## Isolated head framing · median nanoseconds over 12 passes\n")
    print("| Bytes | Native XXXIX | Native XL | Time change |")
    print("|---:|---:|---:|---:|")
    for size in (63, 191, 1087, 7963):
        old, new = (rows[size][k] for k in ("false", "true"))
        require(len(old) == len(new) == 12 and min(old + new) > 0, "scanner sample")
        ratio = median(new) / median(old)
        print(f"| {size} | {median(old):.2f} | {median(new):.2f} | {100*(ratio-1):+.2f}% |")
    print()


def stability(books):
    from bisect import bisect_right

    print("## Long books · completions in the slowest full second\n")
    print("Windows (start, start + 1 s] start at zero and at every completion with a full second left.\n")
    print("| Round | Build | req/s | Slowest second | p99 ms | Max ms |")
    print("|---:|---|---:|---:|---:|---:|")
    for i, runs in next(iter(books.values())).items():
        for name, r in runs:
            ends = sorted(r["finished_ns"])
            floor = min(bisect_right(ends, t+10**9) - bisect_right(ends, t)
                        for t in [0, *ends] if t+10**9 <= ends[-1])
            print(f"| {i} | {LABELS[name]} | {r['ops_s']:,.0f} | {floor:,} | "
                  f"{r['p99_ns']/1e6:.3f} | {r['max_ns']/1e6:.3f} |")
    print()


def history(archive, bursts):
    earlier = defaultdict(list)
    for name in ("forward", "reverse"):
        with gzip.open(Path(__file__).resolve().parent.parent / "xxxix" / (name + ".json.gz")) as f:
            old = json.load(f)
        require(old["versions"] == archive["versions"] and old["rustc"] == archive["compiler"]
                and set(old["power"]) == {archive["power"]}, "history conditions differ")
        for c in old["cases"]:
            if c["adapter"] == "hyper" and c["clients"] == 128 and c["mode"] == "keep":
                earlier[c["profile"], c["warmup"], c["count"]].extend(c["runs"])
    print("## Direct Hyper · earlier and current observations\n")
    print("Same pinned version. XXXIX used 12 runs and XL used 14 with an extra control and pauses. "
          "The difference shows run-to-run variation across sessions, not a Hyper upgrade.\n")
    print("| Workload | XXXIX req/s | XL req/s | Rate change | XXXIX p99 ms | XL p99 ms |")
    print("|---|---:|---:|---:|---:|---:|")
    for key, rounds in bursts.items():
        before = earlier[key]
        require(len(before) == 12, "incomplete history")
        after = [dict(row)["hyper"] for row in rounds.values()]
        a, b = (median(r["ops_s"] for r in rows) for rows in (before, after))
        x, y = (median(r["p99_ns"] for r in rows) / 1e6 for rows in (before, after))
        print(f"| {key[0]} · {'warm' if key[1] else 'cold'} | {a:,.0f} | {b:,.0f} | "
              f"{100*(b/a-1):+.2f}% | {x:.3f} | {y:.3f} |")
    print()


def main(folder):
    short, bursts = read(folder, "short")
    long, books = read(folder, "long")
    for field in ("source", "control", "compiler", "power", "system"):
        require(short[field] == long[field], "different " + field)
    require(short["hashes"]["load"] == long["hashes"]["load"], "different client")
    print("# XL · 128 persistent HTTP/1.1 connections\n")
    print("[Method and limitations](README.md) · " + short["power"] + " · " + short["compiler"] + "\n")
    print("Each column gives the median of per-run values except the rate range and worst p99. "
          "Max is the median of run maxima. Bold marks the best current median per metric in bursts. "
          "The unmerged XL candidate is listed separately. Changes compare medians. Counts compare individual rounds.\n")
    for key, rounds in list(bursts.items()) + list(books.items()):
        table(key, rounds)
    history(short, bursts)
    stability(books)
    from stages import summary
    summary(folder)
    scanner(folder)


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent)
