"""Repeat only the 64-session workload with independent build and transport order."""
import gzip
import json
import os
from pathlib import Path
import sys
import time

from control import cross, digest, power, require, xli


def order(index):
    engines = ["native", "hyper"][::1 if index % 4 < 2 else -1]
    versions = xli["pair"](index)
    return [(e, v) for e in engines for v in versions]


def main(folder, output):
    state = power()
    if sys.platform == "darwin":
        require("lowpowermode=0" in state, state)
    hashes = {key: digest(folder / key) for key in ("before/server", "after/server", "load")}
    report = dict(power=state, hashes=hashes, rounds=[])
    os.environ.update(SHANRAQ_HTTP_KEEP_ALIVE="1", SHANRAQ_HTTP_MAX_SESSIONS="64")
    case = dict(profile="payment", clients=64, warmup=64, count=896, mode="keep")
    for i in range(24):
        rows = []
        for engine, version in order(i):
            os.environ["SHANRAQ_HTTP_ENGINE"] = engine
            require(power() == state, "power changed")
            time.sleep(0.15)
            result = cross["sample"](xli["paths"](folder, version), engine, case)
            rows.append(dict(engine=engine, version=version, run=result))
        report["rounds"].append(rows)
        print(i + 1, flush=True)
    require(power() == state, "power changed")
    with gzip.open(output, "xt") as f:
        json.dump(report, f, separators=(",", ":"), allow_nan=False)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), sys.argv[2])
