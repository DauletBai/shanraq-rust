"""Local paired comparison of two payment writers on Native and Hyper."""
import datetime
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import runpy
from statistics import median
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
cross = runpy.run_path(str(ROOT / "benchmarks/cross/run.py"))
require = cross["require"]
NAMES = ["XXXIV Native", "XXXV Native", "XXXIV Hyper", "XXXV Hyper"]
ORDERS = [[NAMES[(offset + j) % 4] for j in (0, 1, 3, 2)] for offset in range(4)] * 3
CASES = [(1, 32, 0), (1, 32, 8), (4, 64, 8), (12, 240, 60),
         (16, 256, 0), (16, 256, 64), (16, 960, 64), (32, 256, 64),
         (64, 256, 0), (64, 256, 64), (64, 960, 0), (64, 960, 64)]


def inputs():
    files = ["base/shanraq-http", "target/release/shanraq-http", "load"]
    digests = {f: hashlib.sha256((ROOT / f).read_bytes()).hexdigest() for f in files}
    require(len(set(digests.values())) == 3, "expected different builds")
    return dict(files=digests, source=cross["fingerprint"]())


def measure():
    report = dict(baseline="13d3be1267e28b8afee941a6b7a529e5be77a6b8",
                  inputs=inputs(), system=platform.platform(), power=[],
                  rustc=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  started=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  cases=[dict(profile="payment", mode="keep", clients=c, count=n,
                              warmup=w, runs=[]) for c, n, w in CASES])

    def check_power():
        state = cross["power"]()
        if sys.platform == "darwin":
            require("lowpowermode=0" in state and any(s in state for s in
                    ("'Battery Power'", "'AC Power'")), state)
        require(not report["power"] or state == report["power"][0], "power changed")
        report["power"].append(state)

    def sample(name, case, probe=False):
        version, engine = name.split()
        folder = "base" if version == "XXXIV" else "target/release"
        bins = {"load": str(ROOT / "load"), "shanraq-http": str(ROOT / folder / "shanraq-http")}
        os.environ.update(SHANRAQ_HTTP_ENGINE=engine.lower(), SHANRAQ_HTTP_KEEP_ALIVE="1")
        return cross["sample"](bins, engine.lower(), case, probe)

    check_power()
    os.chdir(ROOT)
    replies = [sample(name, report["cases"][0], True) for name in NAMES]
    require(all(row == replies[0] for row in replies), "preflight mismatch")
    for i, order in enumerate(ORDERS):
        for case in report["cases"][::1 if i % 2 == 0 else -1]:
            check_power()
            case["runs"].append({name: sample(name, case) for name in order})
            check_power()
        print(f"Round {i+1}/{len(ORDERS)} verified", file=sys.stderr, flush=True)
    require(inputs() == report["inputs"], "inputs changed")
    return report


if __name__ == "__main__" and len(sys.argv) == 1:
    sys.stdout.buffer.write(gzip.compress(json.dumps(measure(), separators=(",", ":"),
                                                   allow_nan=False).encode(), mtime=0))
