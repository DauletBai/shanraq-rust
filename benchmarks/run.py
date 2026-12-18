"""Build once, then measure fresh processes on macOS or Linux. Stdlib only."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
# Per round: measured operations and optional warm-up operations.
CASES = {"ledger": (50000, 5000), "rtgs": (50000, 5000),
         "queue": (25000, 2500), "retry": (50000, 5000),
         "mirror": (128, 16), "reopen": (128, 16), "failover": (128, 16)}
METRICS = ("elapsed_ns", "first_ns", "p50_ns", "p95_ns", "p99_ns", "max_ns")


def revision():
    digest = hashlib.sha256()
    for item in ("Cargo.toml", "Cargo.lock", "benchmarks/run.py", "benchmarks/Cargo.toml",
                 "benchmarks/src/main.rs", "crates/shanraq-*/Cargo.toml", "crates/shanraq-*/src/**/*.rs"):
        for file in sorted(ROOT.glob(item)):
            digest.update(str(file.relative_to(ROOT)).encode() + b"\0")
            digest.update(hashlib.sha256(file.read_bytes()).digest())
    return digest.hexdigest()


def power():
    if sys.platform != "darwin":
        return "unrecorded"
    batt = subprocess.check_output(["pmset", "-g", "batt"], text=True)
    settings = subprocess.check_output(["pmset", "-g"], text=True)
    low = next((s.split()[-1] for s in settings.splitlines() if "lowpowermode" in s), "?")
    return f"{batt.splitlines()[0]}, lowpowermode={low}"


def measure(binary, name, warmup, count):
    with tempfile.TemporaryDirectory(prefix="shanraq-round-") as tmp, tempfile.TemporaryFile() as output:
        if name in ("reopen", "failover"):
            subprocess.run([binary, "seed"], check=True, cwd=tmp)
        with subprocess.Popen([binary, name, str(warmup), str(count)], cwd=tmp, stdout=output) as child:
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            if child.returncode:
                raise RuntimeError(f"{name}: invalid round (exit {child.returncode})")
        output.seek(0)
        values = json.load(output)
        if len(values) != len(METRICS) or values[0] <= 0 or values[2:] != sorted(values[2:]):
            raise ValueError(f"{name}: malformed timing data")
        rss = usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
        return dict(zip(METRICS, values), ops_s=count * 1_000_000_000 / values[0],
                    peak_rss_bytes=rss, errors=0)


def summarize(rows):
    rates = [r["ops_s"] for r in rows]
    result = {k: statistics.median(r[k] for r in rows) for k in
              ("ops_s", "first_ns", "p50_ns", "p95_ns", "p99_ns", "peak_rss_bytes")}
    result.update(min_ops_s=min(rates), max_ops_s=max(rates), errors=sum(r["errors"] for r in rows))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true", help="correctness only, not for publication")
    parser.add_argument("--rounds", type=int, default=7, choices=range(3, 32, 2))
    parser.add_argument("--groups", action="store_true", help="compare durable RTGS group sizes")
    args = parser.parse_args()
    if sys.platform not in ("darwin", "linux"):
        parser.error("peak RSS reporting supports macOS and Linux")
    os.chdir(ROOT)
    rev = revision()
    build = subprocess.check_output(["cargo", "build", "--release", "--locked", "--offline",
                                     "-j", "2", "-p", "shanraq-bench", "--message-format=json"], text=True)
    binary, = [m["executable"] for m in map(json.loads, build.splitlines())
               if m.get("executable") and m["target"]["name"] == "shanraq-bench"]
    rounds = 1 if args.smoke else args.rounds
    cpu = platform.machine()
    if sys.platform == "darwin":
        info = subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True)
        cpu = info.stdout.strip() or cpu
    report = dict(schema=1, smoke=args.smoke, rounds=rounds, source_sha256=rev,
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  rustc=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  system=platform.platform(), cpu=cpu, workers=1, history_commands=128,
                  latency="nearest rank per round, then median of rounds",
                  peak_rss="whole worker, including warm-up and checks",
                  cold="fresh worker, no warm-up, OS cache retained",
                  warm="fresh worker, untimed prefix on the same book or recovery files",
                  cases=[], power=[power()])
    workloads = CASES
    if args.groups:
        workloads = {f"group-{size}": (512, 128) for size in (1, 8, 32, 128)}
        report.update(suite="group-commit", latency="per payment from submission through reply, including local queue",
                      arrivals="closed loop, one ready burst per group, no collection wait")
        report.pop("history_commands")
    jobs = {}
    for name, (count, warm) in workloads.items():
        for mode in ("cold", "warm"):
            warmup = 0 if mode == "cold" else (1 if args.smoke else warm)
            case = dict(name=name, mode=mode, count=3 if args.smoke else count,
                        warmup=warmup, runs=[])
            report["cases"].append(case)
            jobs[name, mode] = case
    order = list(jobs)
    for i in range(rounds):
        start = (3*i) % len(order)
        for key in order[start:] + order[:start]:
            case = jobs[key]
            case["runs"].append(measure(binary, case["name"], case["warmup"], case["count"]))
        report["power"].append(power())
        print(f"Round {i+1}/{rounds} verified", file=sys.stderr)
    for case in report["cases"]:
        case["summary"] = summarize(case["runs"])
    if revision() != rev:
        raise RuntimeError("sources changed while measuring")
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
