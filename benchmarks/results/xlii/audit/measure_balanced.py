"""From the project root, pass the temporary build folder and a new output path."""
from datetime import datetime, timezone
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import runpy
import subprocess
import sys
import time


def order(i):
    # Cross all three order factors twice. Reverse their sequence on pass two.
    mask = [0, 7, 2, 5, 4, 3, 6, 1][i if i < 8 else 15 - i]
    engines = ["native", "hyper"][::(-1 if mask & 4 else 1)]
    warmups = [0, 128][::(-1 if mask & 2 else 1)]
    versions = ["before", "after"][::(-1 if mask & 1 else 1)]
    return [(e, w, v) for e in engines for w in warmups for v in versions]


def main(work, dest):
    bench = Path("benchmarks/results").resolve()
    runner = runpy.run_path(str(bench / "xli/measure.py"))
    power, require = runner["power"], runner["require"]
    bins = work / "paired"
    hashes = {f: hashlib.sha256((bins / f).read_bytes()).hexdigest()
              for f in ["before/server", "after/server", "load"]}
    require(hashes["before/server"] != hashes["after/server"], "same server")
    state = power()
    require("AC Power" in state and "lowpowermode=0" in state, state)
    now = lambda: datetime.now(timezone.utc).isoformat()
    record = dict(started=now(), hashes=hashes, power=state, rounds=[],
                  compiler=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  system=platform.platform(), sources={})
    for label in ["xli", "xlii"]:
        with gzip.open(bench / label / "long.json.gz") as f:
            src = json.load(f)
        record["sources"][label] = src["source"]
        require(hashes["load"] == src["hashes"]["load"], "load binary changed")
    os.environ.update(SHANRAQ_HTTP_KEEP_ALIVE="1", SHANRAQ_HTTP_MAX_SESSIONS="128")
    sample = runner["cross"]["sample"]
    checks = []
    for i in range(16):
        rows = []
        for engine, warmup, version in order(i):
            os.environ["SHANRAQ_HTTP_ENGINE"] = engine
            case = dict(clients=128, warmup=warmup, count=896, mode="keep", profile="payment")
            paths = runner["paths"](bins, version)
            if i == 0 and warmup == 0:
                checks.append(sample(paths, engine, case, True))
                require(checks[0] == checks[-1], "preflight mismatch")
            require(power() == state, "power changed")
            time.sleep(0.15)
            result = sample(paths, engine, case)
            rows.append(dict(**case, engine=engine, version=version, run=result))
        record["rounds"].append(rows)
        print(i + 1, flush=True)
    require(power() == state, "power changed")
    record["ended"] = now()
    with gzip.open(dest, "xt") as f:
        json.dump(record, f, separators=(",", ":"), allow_nan=False)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
