"""Three durable mTLS voters and one coordinator, on loopback only."""
import argparse
import datetime
import hashlib
import json
import os
import platform
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
from run import ROOT, power, revision

EXAMPLES = ROOT / "crates/shanraq-recovery/examples"
sys.path.insert(0, str(EXAMPLES))
from automatic import build, credentials, line, stop


def fingerprint():
    digest = hashlib.sha256(bytes.fromhex(revision()))
    for file in [Path(__file__), EXAMPLES / "automatic.py", EXAMPLES / "automatic.rs",
                 EXAMPLES / "automatic/cluster.rs"]:
        digest.update(hashlib.sha256(file.read_bytes()).digest())
    return digest.hexdigest()


def check_journal(path, voter, prefix):
    """Verify all chain links, slots and payment IDs after the timed window."""
    data = path.read_bytes()
    frames = 1 + prefix + (2 if voter else 0)
    assert len(data) == 32 + frames * 286
    digest = data[:32]
    commands = []
    for i in range(frames):
        start = 32 + 286 * i
        request = data[start:start+254]
        digest = hashlib.sha256(digest + request).digest()
        assert digest == data[start+254:start+286]
        assert request[1] == voter and int.from_bytes(request[34:42], "big") == 4
        if i == 0:
            assert request[0] == 1
            continue
        assert request[0] == 3 and int.from_bytes(request[42:50], "big") == i - 1
        assert request[51:115].rstrip(b"\0") == f"payment-{min(i, prefix+1)}".encode()
        commands.append(request[50:])
    return commands


def measure(binary, case):
    name, warmup, count = case["name"], case["warmup"], case["count"]
    with tempfile.TemporaryDirectory(prefix="shanraq-cluster-") as tmp:
        folder = Path(tmp)
        credentials(folder)
        voters = []
        try:
            transport = "fresh" if name == "fresh" else "reuse"
            for i in range(3):
                voters.append(subprocess.Popen([binary, "voter", str(i), "new", transport],
                                               cwd=tmp, stdout=subprocess.PIPE, bufsize=0))
            addresses = list(map(line, voters))
            raw = subprocess.check_output([binary, "candidate", "0", *addresses, name,
                                           str(warmup), str(count)], cwd=tmp, timeout=120)
            campaign, elapsed, repair, samples, exchanges = json.loads(raw)
            groups = count // case.get("width", 1)
            expected = groups
            if case.get("width") == 128:
                expected *= {"barrier-32":4,"barrier-64":2,"pipe-32":4,"pipe-64":2,
                             "barrier-128":1,"paced-32":4,"paced-64":2,"paced-128":1,
                             "adaptive":2,"mixed-32":6,"mixed-adaptive":5}[name]
                if name == "adaptive" and warmup == 0:
                    expected += 6 + (2 if groups > 1 else 0)
            assert exchanges == expected
            assert len(samples) == groups and min(samples) > 0 and elapsed >= sum(samples)
            assert campaign > 0 and repair > 0
            # Prepare, payments, gap and (on 1 and 2) final payment + retry.
            histories = []
            for i, voter in enumerate(voters):
                assert voter.poll() is None
                histories.append(check_journal(folder / f"voter-{i}.journal", i, warmup + count + 16))
            assert histories[0] == histories[1][:-2] and histories[1] == histories[2]
        finally:
            for child in voters:
                stop(child)
    ordered = sorted(samples)
    return dict(exchanges_per_voter=exchanges, campaign_ns=campaign, elapsed_ns=elapsed, repair_ns=repair,
                first_ns=samples[0], p95_ns=ordered[(groups*95-1)//100],
                p99_ns=ordered[(groups*99-1)//100], samples_ns=samples,
                ops_s=count * 1e9 / elapsed, errors=0)


def main():
    if not __debug__:
        raise RuntimeError("enable assertions for validation")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--rounds", type=int, default=5, choices=range(3, 16, 2))
    suites = parser.add_mutually_exclusive_group()
    suites.add_argument("--io", action="store_true", help="compare pacing and repair on shared storage")
    suites.add_argument("--pipeline", action="store_true", help="compare barriers, pipeline and adaptive batches")
    suites.add_argument("--parallel", action="store_true", help="compare serial and parallel replication with ready groups")
    args = parser.parse_args()
    os.umask(0o077)
    digest = fingerprint()
    binary = build(release=True)
    rounds = 1 if args.smoke else args.rounds
    cases = [dict(name=name, mode=mode, warmup=0 if mode == "cold" else (2 if args.smoke else 32),
                  count=4 if args.smoke else 256, runs=[])
             for mode in ("cold", "warm") for name in ("fresh", "reuse")]
    if args.parallel:
        profiles = [("reuse", 1), ("parallel-1", 1), ("parallel-8", 8),
                    ("serial-32", 32), ("parallel-32", 32)]
        cases = [dict(name=name, width=width, mode=mode, warmup=0 if mode == "cold" else 32,
                      count=32 if args.smoke else 1024, runs=[])
                 for mode in ("cold", "warm") for name, width in profiles]
    if args.pipeline or args.io:
        names = ["barrier-32", "pipe-32", "barrier-64", "pipe-64", "adaptive", "mixed-32", "mixed-adaptive"]
        if args.io:
            names = ["barrier-32", "pipe-32", "paced-32", "barrier-64", "pipe-64",
                     "paced-64", "barrier-128", "paced-128"]
        cases = [dict(name=name, width=128, mode=mode, warmup=0 if mode == "cold" else 256,
                      count=128 if args.smoke else 4096, runs=[])
                 for mode in ("cold", "warm") for name in names]
    cpu = platform.machine()
    if sys.platform == "darwin":
        cpu = subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
    report = dict(schema=1, suite="cluster", source_sha256=digest, smoke=args.smoke,
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  system=platform.platform(), cpu=cpu, rustc=subprocess.check_output(
                      ["rustc", "-V"], text=True).strip(), power=[power()],
                  rounds=rounds, workers=1, voters=3, cases=cases, gap=16,
                  transport="loopback TLS 1.3, fresh or up to 256 frames per connection",
                  latency="serial payments through receipt verification, nearest rank per round",
                  cold="new processes after campaign, no warmup, OS caches retained",
                  warm="untimed prefix after campaign", repair="separate 16-command link gap")
    if args.parallel:
        report.update(suite="parallel", transport="loopback mTLS 1.3, reused up to 256 exchanges",
                      latency="one sample per ready group through final receipt, nearest rank per round")
    if args.pipeline or args.io:
        report.update(suite="pipeline", depth=4, bursts=[128], mixed_bursts=[1,15,32,80],
                      transport="loopback mTLS 1.3, reused up to 256 exchanges",
                      latency="one sample per 128 payments through final receipt, nearest rank per round")
    if args.io:
        report.update(suite="io", mixed_bursts=[])
        for case in cases:
            family, cap = case["name"].split("-")
            case.update(cap=int(cap), depth=4 if family == "pipe" else 1,
                        repair_writes=1 if family == "paced" else 16)
    for i in range(rounds):
        for case in cases[::1 if i % 2 == 0 else -1]:
            case["runs"].append(measure(binary, case))
            report["power"].append(power())
    assert fingerprint() == digest
    for case in cases:
        rows = case["runs"]
        summary = {k: statistics.median(r[k] for r in rows)
                   for k in ("ops_s", "p95_ns", "p99_ns", "repair_ns")}
        print(case["name"], case["mode"], summary, file=sys.stderr)
    json.dump([report], sys.stdout, separators=(",", ":"))
    print()


if __name__ == "__main__":
    main()
