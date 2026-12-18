"""Verify two complete, mirrored six-adapter series and print Markdown."""
import argparse
import itertools
import json
from pathlib import Path
from statistics import median

NAMES = {"native": "Shanraq Rust (native)", "shanraq": "Shanraq Rust (Hyper)",
         "hyper": "Hyper", "actix": "Actix Web", "axum": "Axum", "laravel": "Laravel Rust"}
GROUPS = list(itertools.product(("json", "payment"), (1, 16), (0, 64)))


def check(condition, message):
    if not condition:
        raise ValueError(message)


def verify(report):
    check(report["suite"] == "cross-http-native" and report["schema"] == 1
          and report["rounds"] == 6 and not report["smoke"] and report["preflight"],
          "Expected a complete six-round native series")
    order = report["adapters"]
    check(sorted(order) == sorted(NAMES), "Unexpected adapters")
    if report["system"].startswith("macOS"):
        check(len(report["power"]) == 97 and all(
            "'AC Power'" in state and "lowpowermode=0" in state for state in report["power"]),
            "Unconfirmed AC power or Low Power Mode")
    rows = {}
    for case in report["cases"]:
        group = case["profile"], case["clients"], case["warmup"]
        name = case["adapter"]
        key = (*group, name)
        check(group in GROUPS and name in NAMES and key not in rows, f"Unexpected case {key}")
        count = 512 if group[0] == "json" else 128
        check(case["count"] == count and len(case["runs"]) == 6, f"Wrong load {key}")
        for index, run in enumerate(case["runs"]):
            check(run["errors"] == 0 and run["position"] == (order.index(name)-index) % 6,
                  f"Unmatched round {key}")
            if group[0] == "payment":
                check(run["checked_receipts"] == count+group[2], f"Missing recovery {key}")
            times = sorted(run["samples_ns"])
            check(len(times) == count and 0 < times[0] <= times[-1] <= run["elapsed_ns"],
                  f"Invalid timing {key}")
            check(run["ops_s"] == count*1e9/run["elapsed_ns"] and run["max_ns"] == times[-1]
                  and all(run[f"p{p}_ns"] == times[(count*p-1)//100] for p in (50, 95, 99)),
                  f"Incorrect statistics {key}")
        rows[key] = case["runs"]
    check(len(rows) == len(GROUPS)*len(NAMES), "Incomplete series")
    return rows


def compare(first, second):
    a, b = verify(first), verify(second)
    for field in ("source_sha256", "versions", "rustc", "system", "cpu", "transport", "storage", "latency"):
        check(first[field] == second[field], f"Different {field}")
    check(first["adapters"] == second["adapters"][::-1], "Expected mirrored order")
    print("# Shanraq Rust · Native HTTP comparison\n")
    print(first["cpu"], "·", first["system"], "·", first["rustc"], "\n")
    print("Source SHA-256", first["source_sha256"], "\n")
    print("Series started (UTC)", first["started_utc"], "and", second["started_utc"], "\n")
    print(", ".join(f"{name} {version}" for name, version in sorted(first["versions"].items())))
    print("\n576 runs · 184,320 timed requests · 0 errors. Each row includes all 12 rounds.")
    print("Rates are requests/s. Latencies are medians of per-round percentiles, in ms.")
    print("One local HTTP worker per server. One TCP connection per request. "
          "Cold starts without HTTP warmup. Warm uses 64 untimed requests. "
          "All payment adapters use the same Shanraq backend and three local journals. "
          "Results apply only to this host and these routes.\n")
    for group in GROUPS:
        profile, clients, warm = group
        print(f"## {profile.upper()} · {clients} concurrent · {'warm' if warm else 'cold'}\n")
        print("| Adapter | Median/s | Min–max/s | p50 | p95 | p99 | Startup ms | Peak MiB |")
        print("|---|---:|---:|---:|---:|---:|---:|---:|")
        rows = []
        for name, label in NAMES.items():
            runs = a[*group, name] + b[*group, name]
            rates = [r["ops_s"] for r in runs]
            rate = median(rates)
            latency = " | ".join(f"{median(r[f'p{p}_ns'] for r in runs)/1e6:.3f}" for p in (50, 95, 99))
            start = median(r["startup_ns"] for r in runs) / 1e6
            rss = median(r["peak_rss_bytes"] for r in runs) / (1024*1024)
            rows.append((rate, f"| {label} | {rate:,.1f} | {min(rates):,.1f}–{max(rates):,.1f} | "
                         f"{latency} | {start:.2f} | {rss:.2f} |"))
        for _, row in sorted(rows, reverse=True):
            print(row)
        print()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", type=Path, nargs=2)
    compare(*(json.loads(path.read_text()) for path in parser.parse_args().series))
