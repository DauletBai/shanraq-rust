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


def measure(binary, case):
    name, warmup, count = case["name"], case["warmup"], case["count"]
    with tempfile.TemporaryDirectory(prefix="shanraq-cluster-") as tmp:
        folder = Path(tmp)
        credentials(folder)
        voters = []
        try:
            for i in range(3):
                voters.append(subprocess.Popen([binary, "voter", str(i), "new", name],
                                               cwd=tmp, stdout=subprocess.PIPE, bufsize=0))
            addresses = list(map(line, voters))
            raw = subprocess.check_output([binary, "candidate", "0", *addresses, name,
                                           str(warmup), str(count)], cwd=tmp, timeout=120)
            campaign, elapsed, repair, samples = json.loads(raw)
            assert len(samples) == count and min(samples) > 0 and elapsed >= sum(samples)
            assert campaign > 0 and repair > 0
            # Prepare, payments, gap and (on 1 and 2) final payment + retry.
            for i, voter in enumerate(voters):
                frames = 1 + warmup + count + 16 + (2 if i else 0)
                assert voter.poll() is None
                assert (folder / f"voter-{i}.journal").stat().st_size == 32 + frames * 286
        finally:
            for child in voters:
                stop(child)
    ordered = sorted(samples)
    return dict(campaign_ns=campaign, elapsed_ns=elapsed, repair_ns=repair,
                first_ns=samples[0], p95_ns=ordered[(count*95-1)//100],
                p99_ns=ordered[(count*99-1)//100], samples_ns=samples,
                ops_s=count * 1e9 / elapsed, errors=0)


def main():
    if not __debug__:
        raise RuntimeError("enable assertions for validation")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--rounds", type=int, default=5, choices=range(3, 16, 2))
    args = parser.parse_args()
    os.umask(0o077)
    digest = fingerprint()
    binary = build(release=True)
    rounds = 1 if args.smoke else args.rounds
    cases = [dict(name=name, mode=mode, warmup=0 if mode == "cold" else (2 if args.smoke else 32),
                  count=4 if args.smoke else 256, runs=[])
             for mode in ("cold", "warm") for name in ("fresh", "reuse")]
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
