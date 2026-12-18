"""Recheck the mirrored HTTP archives, summarize wins and compare matched cells."""
from collections import Counter
from contextlib import redirect_stdout
import gzip
import io
import json
from pathlib import Path
from statistics import median
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[1] / "cross"))
from compare import compare, verify, groups, NAMES, check

METRICS = ("ops_s", "p50_ns", "p95_ns", "p99_ns", "peak_rss_bytes", "startup_ns")
LABELS = ("Rate", "p50", "p95", "p99", "Peak RSS", "Start")
NAMES.update(native="Shanraq Native", shanraq="Shanraq Hyper")


def study(folder):
    pair = [json.loads(gzip.decompress((folder / name).read_bytes()))
            for name in ("forward.json.gz", "reverse.json.gz")]
    with redirect_stdout(io.StringIO()):
        compare(*pair, local=True)
    first, second = [verify(s, local=True) for s in pair]
    return pair, {key: {m: median(r[m] for r in rows + second[key]) for m in METRICS}
                  for key, rows in first.items()}


def label(g):
    return f"{g[0].upper()} · {g[1]} · {'warm' if g[2] else 'cold'} · {g[3]}"


def history(previous, pair):
    # Expose timings for recalculation. These studies ran at different times,
    # so compare their medians without interpreting a pair as a race.
    def columns(study):
        cells = {}
        for s in study:
            for c in s["cases"]:
                if c["adapter"] == "hyper":
                    key = tuple(c[k] for k in ("profile", "clients", "warmup", "mode", "count"))
                    cells.setdefault(key, []).extend(
                        dict(elapsed=r["elapsed_ns"], p99=r["p99_ns"]) for r in c["runs"])
        return cells
    before, after = columns(previous), columns(pair)
    cases = []
    for key, rows in before.items():
        profile, clients, warmup, mode, count = key
        label = ("JSON" if profile == "json" else "Payments") + (" · new TCP" if mode == "close" else "")
        cases.append(dict(profile=label, clients=clients, warmup=warmup, count=count,
                          rounds=[dict(before=a, after=b) for a, b in zip(rows, after[key], strict=True)]))
    return dict(before="XXXIV", after="XXXIX", units="ns", cpu=pair[0]["cpu"],
                power=pair[0]["power"][0], hyper=pair[0]["versions"]["hyper"],
                baseline_source=previous[0]["source_sha256"], candidate_source=pair[0]["source_sha256"],
                cases=cases)


def report():
    pair, current = study(HERE)
    previous, old = study(HERE.parent / "xxxiv")
    for field in ("system", "cpu", "rustc", "versions", "transport", "storage", "latency"):
        check(pair[0][field] == previous[0][field], "unmatched " + field)
    check(pair[0]["power"][0] == previous[0]["power"][0], "different power")
    check(old.keys() < current.keys(), "missing reference cases")
    if "--history" in sys.argv:
        print(json.dumps(history(previous, pair), separators=(",", ":"), allow_nan=False))
        return
    if "--json" in sys.argv:
        print(json.dumps(pair, separators=(",", ":"), allow_nan=False))
        return
    print("# HTTP leaders · XXXIX\n")
    print("Twelve rounds per cell. Highest median rate and lowest median latency, peak RSS and startup. "
          "Ties receive one count each. Counts weight each case equally and do not measure statistical significance. "
          "The programs share one payment engine. [All medians and ranges](comparison.md).\n")
    print("| Case | " + " | ".join(LABELS) + " |\n|---|" + "---|" * len(LABELS))
    wins = {k: Counter() for k in METRICS}
    for g in groups(pair[0]):
        line = []
        for k in METRICS:
            values = {name: current[*g, name][k] for name in NAMES}
            best = (max if k == "ops_s" else min)(values.values())
            leaders = [n for n, v in values.items() if v == best]
            wins[k].update(leaders)
            line.append(" / ".join(NAMES[n] for n in leaders))
        print("| " + label(g) + " | " + " | ".join(line) + " |")
    print("\n| First places | " + " | ".join(LABELS) + " |\n|---|" + "---:|" * len(LABELS))
    for name in NAMES:
        print("| " + NAMES[name] + " | " + " | ".join(str(wins[k][name]) for k in METRICS) + " |")
    print("\n## Direct Hyper · historical comparison\n")
    print("Matched workloads in XXXIV and XXXIX. The Hyper version is unchanged. "
          "The shared payment writer changed and the sessions ran at different times. "
          "Differences do not isolate a Hyper library improvement. No earlier 128-client baseline.\n")
    print("| Case | Earlier/s | Current/s | Change | Earlier p99 ms | Current p99 ms |\n|---|---:|---:|---:|---:|---:|")
    for g in groups(previous[0]):
        a, b = old[*g, "hyper"], current[*g, "hyper"]
        print(f"| {label(g)} | {a['ops_s']:,.1f} | {b['ops_s']:,.1f} | "
              f"{100*(b['ops_s']/a['ops_s']-1):+.1f}% | {a['p99_ns']/1e6:.3f} | {b['p99_ns']/1e6:.3f} |")


if __name__ == "__main__":
    report()
