"""Verify two complete, mirrored six-adapter series and print Markdown."""
import argparse
import itertools
import json
import datetime
import re
from pathlib import Path
from statistics import median

NAMES = {"native": "Shanraq Rust (native)", "shanraq": "Shanraq Rust (Hyper)",
         "hyper": "Hyper", "actix": "Actix Web", "axum": "Axum", "laravel": "Laravel Rust"}
GROUPS = list(itertools.product(("json", "payment"), (1, 16), (0, 64)))


def check(condition, message):
    if not condition:
        raise ValueError(message)


def groups(report):
    if report["suite"] == "cross-http-sessions":
        lanes = [(1, "keep"), (16, "keep"), (16, "close"), (64, "keep")]
        if report.get("burst"):
            lanes.append((128, "keep"))
        return [(profile, clients, warm, mode) for profile in ("json", "payment")
                for clients, mode in lanes for warm in (0, max(64, clients))]
    return GROUPS


def provenance(report):
    files = report.get("binary_sha256")
    check(isinstance(files, dict) and set(files) == {"load", "shanraq-http"}
          and all(isinstance(h, str) and re.fullmatch(r"[0-9a-f]{64}", h)
                  for h in files.values()) and len(set(files.values())) == 2,
          "Missing or invalid executable hashes")
    start, end = [datetime.datetime.fromisoformat(report[k])
                  for k in ("started_utc", "ended_utc")]
    check(start.tzinfo and end.tzinfo and start < end, "Invalid run timestamps")
    return start, end


def verify(report, local=False):
    sessions = report["suite"] == "cross-http-sessions"
    expected = groups(report)
    check((sessions or report["suite"] == "cross-http-native") and report["schema"] in (1, 2)
          and report["rounds"] == 6 and not report["smoke"] and report["preflight"],
          "Expected a complete six-round native series")
    if report["schema"] == 2:
        provenance(report)
    order = report["adapters"]
    check(sorted(order) == sorted(NAMES), "Unexpected adapters")
    if report["system"].startswith("macOS"):
        allowed = ("'AC Power'", "'Battery Power'") if local else ("'AC Power'",)
        check(len(report["power"]) == 1+12*len(expected) and all(
            any(source in state for source in allowed) and state.endswith("lowpowermode=0")
            for state in report["power"]), "Unconfirmed power source or Low Power Mode")
        check(len(set(report["power"])) == 1, "Power changed during a series")
    rows = {}
    for case in report["cases"]:
        group = case["profile"], case["clients"], case["warmup"]
        if sessions:
            group += (case["mode"],)
        name = case["adapter"]
        key = (*group, name)
        check(group in expected and name in NAMES and key not in rows, f"Unexpected case {key}")
        count = 512 if group[0] == "json" else 128
        if sessions:
            count = {1: 1024, 16: 512, 64: 4096, 128: 4096}[group[1]] if group[0] == "json" else {1: 128, 16: 128, 64: 256, 128: 896}[group[1]]
        check(case["count"] == count and len(case["runs"]) == 6, f"Wrong load {key}")
        for index, run in enumerate(case["runs"]):
            check(run["errors"] == 0 and run["position"] == (order.index(name)-index) % 6,
                  f"Unmatched round {key}")
            if sessions:
                sockets = group[1] if group[3] == "keep" else group[2]+count
                check(run["connections"] == sockets, f"Wrong socket count {key}")
            if group[0] == "payment":
                check(run["checked_receipts"] == count+group[2], f"Missing recovery {key}")
            times = sorted(run["samples_ns"])
            check(len(times) == count and 0 < times[0] <= times[-1] <= run["elapsed_ns"],
                  f"Invalid timing {key}")
            check(run["ops_s"] == count*1e9/run["elapsed_ns"] and run["max_ns"] == times[-1]
                  and all(run[f"p{p}_ns"] == times[(count*p-1)//100] for p in (50, 95, 99)),
                  f"Incorrect statistics {key}")
        rows[key] = case["runs"]
    check(len(rows) == len(expected)*len(NAMES), "Incomplete series")
    return rows


def compare(first, second, local=False):
    a, b = verify(first, local), verify(second, local)
    check(a.keys() == b.keys(), "Different workloads")
    check(first["schema"] == second["schema"], "Different archive formats")
    if first["schema"] == 2:
        check(first["binary_sha256"] == second["binary_sha256"], "Different executables")
        start, end = provenance(first)
        other_start, other_end = provenance(second)
        check(end <= other_start or other_end <= start, "Overlapping runs")
    if first["system"].startswith("macOS"):
        check(first["power"][0] == second["power"][0], "Mismatched power sources")
    for field in ("suite", "source_sha256", "versions", "rustc", "system", "cpu", "transport", "storage", "latency"):
        check(first[field] == second[field], f"Different {field}")
    check(first["adapters"] == second["adapters"][::-1], "Expected mirrored order")
    print("# Shanraq Rust · Native HTTP comparison\n")
    print(first["cpu"], "·", first["system"], "·", first["rustc"], end="\n\n")
    if first["suite"] == "cross-http-sessions":
        print("Local measurements ·" if local else "Power ·", first["power"][0], end="\n\n")
    print("Source SHA-256", first["source_sha256"], end="\n\n")
    print("Series started (UTC)", first["started_utc"], "and", second["started_utc"], end="\n\n")
    if first["schema"] == 2:
        for name, digest in sorted(first["binary_sha256"].items()):
            print(f"{name} SHA-256 {digest}\n")
        print("A and B are separate series of the same executables. B/A shows session drift. "
              "A change in the leading adapter is flagged for review.\n")
    print(", ".join(f"{name} {version}" for name, version in sorted(first["versions"].items())))
    requests = sum(c["count"]*len(c["runs"]) for s in (first,second) for c in s["cases"])
    print(f"\n{len(a)*12:,} runs · {requests:,} timed requests · 0 errors. Each row includes all 12 rounds.")
    print("Rates are requests/s. Latencies are medians of per-round percentiles, in ms.")
    if first["suite"] == "cross-http-sessions":
        print("Keep uses one socket per client including warmup. Close opens a fresh connection per request. "
              "Both time through the final body byte. No automatic reconnects or pipelining. "
              "Only 16 clients have a matched close control.")
    else:
        print("One TCP connection per request. Timing includes EOF.")
    print("One local HTTP worker per server. Cold starts without HTTP warmup. Warm uses 64 untimed requests or 128 at 128 clients. "
          "All payment adapters use the same Shanraq backend and three local journals. "
          "Results apply only to this host and these routes.\n")
    if first["suite"] == "cross-http-sessions":
        combined = {k: a[k]+b[k] for k in a}
        print("## Socket reuse at 16 clients\n")
        print("Ratio of median keep-alive rate to median fresh-connection rate in the same series.\n")
        print("| Adapter | JSON cold | JSON warm | Payment cold | Payment warm |")
        print("|---|---:|---:|---:|---:|")
        for name, label in NAMES.items():
            ratios = []
            for profile, warm in itertools.product(("json", "payment"), (0, 64)):
                keep, close = [median(r["ops_s"] for r in combined[profile,16,warm,mode,name])
                               for mode in ("keep", "close")]
                ratios.append(f"{keep/close:.3f}×")
            print("|", label, "|", " | ".join(ratios), "|")
        print("\n## Shanraq transport comparison\n")
        print("Keep-alive in both columns. The last column counts same-round throughput wins. "
              "Lower p99 is better. Small differences can change sign between runs.\n")
        print("| Workload | Clients | Mode | Native/s | Hyper-backed/s | Rate change | p99 change | Native faster |")
        print("|---|---:|---|---:|---:|---:|---:|---:|")
        for profile, clients, warm, mode in groups(first):
            if mode != "keep":
                continue
            x, y = [combined[profile,clients,warm,mode,k] for k in ("native", "shanraq")]
            active, control = [median(r["ops_s"] for r in rows) for rows in (x, y)]
            p, q = [median(r["p99_ns"] for r in rows) for rows in (x, y)]
            wins = sum(u["ops_s"] > v["ops_s"] for u, v in zip(x, y))
            print(f"| {profile} | {clients} | {'warm' if warm else 'cold'} | {active:,.1f} | {control:,.1f} | "
                  f"{(active/control-1)*100:+.2f}% | {(p/q-1)*100:+.2f}% | {wins}/12 |")
        print()
    for group in groups(first):
        profile, clients, warm = group[:3]
        mode = f" · {group[3]}" if len(group) == 4 else ""
        print(f"## {profile.upper()} · {clients} concurrent · {'warm' if warm else 'cold'}{mode}\n")
        if first["schema"] == 2:
            print("| Adapter | A/s | B/s | B/A change | A p99 ms | B p99 ms |")
            print("|---|---:|---:|---:|---:|---:|")
            leaders = [{}, {}]
            for name, label in NAMES.items():
                runs = (a[*group, name], b[*group, name])
                x, y = [median(r["ops_s"] for r in series) for series in runs]
                p, q = [median(r["p99_ns"] for r in series) / 1e6 for series in runs]
                leaders[0][name], leaders[1][name] = x, y
                print(f"| {label} | {x:,.1f} | {y:,.1f} | {100*(y/x-1):+.2f}% | {p:.3f} | {q:.3f} |")
            winners = [{k for k, v in column.items() if v == max(column.values())}
                       for column in leaders]
            if winners[0] != winners[1] or len(winners[0]) != 1:
                print("\n**No consistent throughput leader across both series.**")
            print()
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
        if group != groups(first)[-1]:
            print()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("series", type=Path, nargs=2)
    parser.add_argument("--local", action="store_true", help="Allow two matching local battery runs with Low Power Mode off")
    args = parser.parse_args()
    compare(*(json.loads(path.read_text()) for path in args.series), local=args.local)
