"""Validate the paired study and export Markdown or the public comparison."""
import argparse
import json
from pathlib import Path
from statistics import median

from study import (HERE, LABELS, check_source, cross, observations, read, require,
                   rolling_minimum, summary, change)
from sustained import LIMIT
from report import SECOND


def rotation(data, series):
    for field in ("hashes", "source"):
        require(series[field] == data[field], "different " + field)
    require(series["power"] == data["power"][0] and series["clients"] == 128
            and series["engine"] == "Hyper" and series["count"] == LIMIT, "rotation setup")
    rows = series["books"]
    active = sum(r["elapsed_ns"] for r in rows)
    require(series["wall_ns"] >= series["active_ns"] == active >= 120 * SECOND
            and active - rows[-1]["elapsed_ns"] < 120 * SECOND, "incorrect duration")
    for r in rows:
        require(r["receipts"] == LIMIT and r["connections"] == 128 and r["recovery_ns"] > 0
                and r["ops_s"] == LIMIT * SECOND / r["elapsed_ns"]
                and 0 < r["p50_ns"] <= r["p95_ns"] <= r["p99_ns"] <= r["max_ns"] <= r["elapsed_ns"]
                and len(r["windows"]) == r["elapsed_ns"] // SECOND
                and 0 <= r["rolling_min"] <= min(r["windows"])
                and sum(r["windows"]) <= LIMIT, "invalid book")
    return rows


def compact(data, cases, series):
    out = dict(before="XXXVII", after="XXXVIII", cpu="Apple M2", units="ns",
               power=data["power"][0], candidate_source=data["source"],
               control_source=data["control"], start=data["start"], compiler=data["compiler"],
               cases=[], rotation=series)
    def sample(row):
        return dict(elapsed=row["elapsed_ns"], p99=row["p99_ns"], peak_bytes=row["peak_bytes"],
                    recovery=row["recovery_ns"], seconds=row["windows"])
    for clients, warmup, count, stats in cases:
        for engine in ("Hyper", "Native"):
            before, after = [rows for role, rows in stats.items() if role.endswith(" " + engine)]
            rounds = [dict(before=sample(a), after=sample(b)) for a, b in zip(before, after, strict=True)]
            out["cases"].append(dict(profile=engine, clients=clients, warmup=warmup,
                                     count=count, rounds=rounds))
    print(json.dumps(out, separators=(",", ":"), allow_nan=False))


def report(data, cases, series, books):
    print("# XXXVIII · High-throughput journal and tail latency\n")
    print(data["system"], data["compiler"], data["start"], data["power"][0], sep=" · ")
    print("\nFour rounds per row. Median (minimum–maximum). Compare each transport to its own "
          "XXXVII control. Lower p99 is better. RSS is the server process peak. [Method](README.md).")
    total = verified = runs = 0
    for clients, warmup, count, stats in cases:
        print(f"\n## {'Warm' if warmup else 'Cold'} · {clients} clients · {warmup:,} warmup · {count:,} timed\n")
        print("| Build | Payments/s | Change | p99 ms | Change | Reopen ms | RSS MiB |")
        print("|---|---:|---:|---:|---:|---:|---:|")
        for role, rows in stats.items():
            name = LABELS[role]
            control = stats["XXXVI " + name.split()[1]]
            def delta(field):
                return "—" if rows is control else change(rows, control, field)
            print(f"| {name} | {summary([r['ops_s'] for r in rows])} | {delta('ops_s')} | "
                  f"{summary([r['p99_ns']/1e6 for r in rows], 2)} | {delta('p99_ns')} | "
                  f"{median(r['recovery_ns'] for r in rows)/1e6:.0f} | "
                  f"{median(r['peak_bytes'] for r in rows)/2**20:.1f} |")
            total += count * len(rows)
            verified += (warmup + count) * len(rows)
            runs += len(rows)
        if warmup:
            print("\n| Build | Full seconds ≥15k | Worst–best second | Rolling minimum |")
            print("|---|---:|---:|---:|")
            for role, rows in stats.items():
                sec = [v for r in rows for v in r["windows"]]
                low = min(rolling_minimum(r["finished_ns"]) for r in rows)
                print(f"| {LABELS[role]} | {sum(v >= 15000 for v in sec)}/{len(sec)} | "
                      f"{min(sec):,}–{max(sec):,} | {low:,} |")
    print(f"\n{runs} runs · {total:,} timed payments · {verified:,} receipts verified after restart.")
    print("\n## Separate Hyper rotation · 128 clients · XXXVIII only\n")
    n = LIMIT * len(books)
    active, wall = series["active_ns"]/SECOND, series["wall_ns"]/SECOND
    sec = [v for r in books for v in r["windows"]]
    print(f"{n:,} payments across {len(books)} books. Client time {active:.2f} s ({n/active:,.0f}/s). "
          f"Wall time including rotations {wall:.2f} s ({n/wall:,.0f}/s). "
          f"Book p99 in ms {summary([r['p99_ns']/1e6 for r in books], 2)}. "
          f"{sum(v >= 15000 for v in sec)}/{len(sec)} full seconds reached 15,000/s. "
          f"{sum(r['p99_ns'] < 15e6 for r in books)}/{len(books)} books had p99 below 15 ms. "
          "Each book starts fresh. Recovery checks follow the entire rotation.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check-sources", type=Path)
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--folder", type=Path, default=HERE)
    args = parser.parse_args()
    data = read(args.folder / "data.json.gz")
    require(data["labels"] == LABELS, "unknown roles")
    if args.check_sources:
        require(data["control"] == check_source(args.check_sources)
                and data["source"] == cross["fingerprint"](), "source mismatch")
    cases = list(observations(data))
    series = json.loads((args.folder / "rotation.json").read_text())
    books = rotation(data, series)
    if args.json:
        compact(data, cases, series)
    else:
        report(data, cases, series, books)
