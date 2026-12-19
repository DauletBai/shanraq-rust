"""Check every run, then print the XLI Markdown comparison."""
from collections import defaultdict
import gzip
import json
from pathlib import Path
from statistics import median
import sys

from measure import HERE, LONG, cross, pair, require


def load(path):
    with gzip.open(path, "rt") as f:
        return json.load(f)


def check(folder, kind):
    data = load(folder / (kind + ".json.gz"))
    require(kind == data["kind"] == "long" and len(data["rounds"]) == 4, "series")
    engines, cases = ["native"], LONG
    require(data["hashes"]["before/server"] != data["hashes"]["after/server"], "same binary")
    groups = defaultdict(lambda: defaultdict(list))
    for i, rows in enumerate(data["rounds"]):
        step = 1 if i % 2 == 0 else -1
        expected = [(engine, c, w, n, name) for engine in engines[::step]
                    for c, w, n in cases[::step] for name in pair(i)]
        for row, key in zip(rows, expected, strict=True):
            engine, clients, warm, count, version = key
            require(tuple(row[k] for k in ("engine", "clients", "warmup", "count", "version"))
                    == key and row["mode"] == "keep" and row["profile"] == "payment", "order")
            result = row["run"]
            require(result["errors"] == 0 and result["connections"] == clients
                    and result["checked_receipts"] == warm + count, "incomplete run")
            for k, v in cross["timings"](result, count).items():
                require(v == result[k], "timing mismatch " + k)
            ends = result["finished_ns"]
            require(len(ends) == count and max(ends) == result["elapsed_ns"] and
                        all(x <= y for x, y in zip(result["samples_ns"], ends)), "completion")
            groups[key[:-1]][version].append(result)
    return data, groups


def table(key, runs):
    engine, clients, warm, count = key
    name = "Native" if engine == "native" else "Shanraq Hyper"
    print(f"### {name} · {clients} {'clients' if clients != 1 else 'client'} · {warm:,} warmup · {count:,} timed\n")
    print("| Build | req/s | Min–max | p50 ms | p95 ms | p99 ms | Worst p99 ms | Max ms | RSS MiB |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|---:|")
    for version in ("before", "after"):
        series = runs[version]
        rates = [r["ops_s"] for r in series]
        cells = [version, f"{median(rates):,.0f}", f"{min(rates):,.0f}–{max(rates):,.0f}"]
        for k in ("p50_ns", "p95_ns", "p99_ns", "max_ns"):
            cells.append(f"{median(r[k] for r in series)/1e6:.3f}")
            if k == "p99_ns":
                cells.append(f"{max(r[k] for r in series)/1e6:.3f}")
        cells.append(f"{median(r['peak_rss_bytes'] for r in series)/2**20:.2f}")
        print("| " + " | ".join(cells) + " |")
    for k, direction, label in (("ops_s", 1, "Rate"), ("p99_ns", -1, "p99")):
        a, b = [[r[k] for r in runs[v]] for v in ("before", "after")]
        wins = sum((y-x)*direction > 0 for x,y in zip(a,b))
        print(f"\n{label} {100*(median(b)/median(a)-1):+.2f}%. Candidate wins {wins}/{len(a)} pairs.")
    print()


def profiles(folder):
    print("## Separate Native diagnostics for the combined trial · milliseconds\n")
    print("Six cold runs of 1,024 payments per build. Pooled nearest ranks by stage. "
          "Preparation, write and sync are per voter in multi-command groups. "
          "Drain is the remaining wait for workers after the inline voter. "
          "Intervals overlap. Do not add these percentiles.\n")
    print("| Build | Stage | Samples | p50 | p99 |")
    print("|---|---|---:|---:|---:|")
    groups = []
    for name in ("original", "final"):
        rows = load(folder / (name + ".json.gz"))
        require(len(rows) == 6, "diagnostic runs")
        samples = defaultdict(list)
        for r in rows:
            sizes = r["group_size"]
            n = sum(x > 1 for x in sizes)
            require(sum(sizes) == 1024 and 1 <= min(sizes) <= max(sizes) <= 128, "group size")
            require(len(r["journal_ns"]) == 3 and n == len(r["local_batch_ns"])
                    == len(r["worker_drain_ns"]) and len(r["submit_ns"]) == len(sizes),
                    "incomplete profile")
            for voter in r["journal_ns"]:
                require(len(voter) == n, "voter samples")
                for row in voter:
                    for k,v in zip(("Prepare", "Write", "Sync"), row, strict=True):
                        samples[k].append(v)
            for k in ("worker_drain_ns", "local_batch_ns", "submit_ns", "queue_ns"):
                samples[k[:-3].replace("_"," ").capitalize()].extend(r[k])
        for k, values in samples.items():
            values.sort()
            require(values[0] >= 0, "negative duration")
            p50, p99 = (values[(p*len(values)-1)//100]/1e6 for p in (50,99))
            print(f"| {name} | {k} | {len(values)} | {p50:.3f} | {p99:.3f} |")
        groups.append(name + " · " + ", ".join(str(len(r["group_size"])) for r in rows))
    print("\nSubmissions per run. " + ". ".join(groups) + ".\n")


def series(folder, title):
    long, books = check(folder, "long")
    print(f"## {title}\n")
    print(long["system"], "·", long["compiler"], "·", long["power"] + "\n")
    print("Medians across four paired runs. The range covers all rates. "
          "Max is the median of individual maxima. [Method](README.md).\n")
    for key, runs in books.items():
        table(key, runs)
    return long


def main(folder):
    print("# XLI · Journal and commit measurements\n")
    primary = series(folder, "Burst startup only")
    combined = series(folder / "combined", "Earlier trial with a combined frame and hash write")
    for k in ("before/server", "load"):
        require(primary["hashes"][k] == combined["hashes"][k], "different control or client")
    profiles(folder / "combined")


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else HERE)
