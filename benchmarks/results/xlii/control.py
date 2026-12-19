"""Blind-slot control. Two names run the very same executable at 64 clients."""
import gzip
import hashlib
import itertools
import json
import os
from pathlib import Path
import runpy
import sys
import time

HERE = Path(__file__).resolve().parent
xli = runpy.run_path(str(HERE.parent / "xli/measure.py"))
cross = xli["cross"]
power, require = xli["power"], xli["require"]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main(folder, output):
    aliases = {"A": "default", "B": "xli", "C": "xli"}
    state = power()
    if sys.platform == "darwin":
        require("lowpowermode=0" in state, state)
    report = dict(power=state, hashes={k: digest(folder / v) for k, v in aliases.items()},
                  client=digest(folder / "load"), rounds=[])
    os.environ.update(SHANRAQ_HTTP_KEEP_ALIVE="1", SHANRAQ_HTTP_MAX_SESSIONS="64")
    case = dict(profile="payment", clients=64, warmup=64, count=896, mode="keep")
    for i, order in enumerate(itertools.permutations(aliases)):
        runs = {}
        for engine in ("native", "hyper")[::1 if i % 2 == 0 else -1]:
            os.environ["SHANRAQ_HTTP_ENGINE"] = engine
            runs[engine] = {}
            for name in order:
                require(power() == state, "power changed")
                paths = {"load": str(folder / "load"), "shanraq-http": str(folder / aliases[name])}
                runs[engine][name] = cross["sample"](paths, engine, case)
        report["rounds"].append(runs)
        print(i + 1, flush=True)
        time.sleep(1)
    require(power() == state, "power changed")
    with gzip.open(output, "xt") as f:
        json.dump(report, f, separators=(",", ":"), allow_nan=False)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), sys.argv[2])
