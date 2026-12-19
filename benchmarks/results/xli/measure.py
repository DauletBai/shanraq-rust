"""XLI. Independent local servers, shared client, verified synthetic payments."""
import datetime
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import runpy
import subprocess
import sys

HERE = Path(__file__).resolve().parent
xl = runpy.run_path(str(HERE.parent / "xl/measure.py"))
cross = xl["cross"]
power, require = xl["power"], xl["require"]
LONG = [(128, 1024, 64512)]


def paths(folder, version):
    return {"shanraq-http": str(folder / version / "server"), "load": str(folder / "load")}


def pair(i):
    return ["before", "after"][::1 if i % 2 == 0 else -1]


def main(folder, kind, dest):
    require(kind == "long", "only the long paired protocol is supported")
    hashes = {s: hashlib.sha256((folder / s).read_bytes()).hexdigest()
              for s in ("before/server", "after/server", "load")}
    require(hashes["before/server"] != hashes["after/server"], "identical builds")
    state = power()
    if sys.platform == "darwin":
        require("lowpowermode=0" in state, state)
    report = dict(kind=kind, system=platform.platform(), power=state, hashes=hashes,
                  started=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  compiler=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  source=cross["fingerprint"](), rounds=[])
    for i in range(4):
        runs = []
        for clients, warmup, count in LONG:
            case = dict(profile="payment", clients=clients, warmup=warmup, count=count, mode="keep")
            for version in pair(i):
                require(power() == state, "power changed")
                result = xl["book"](paths(folder, version))
                runs.append(dict(**case, engine="native", version=version, run=result))
        report["rounds"].append(runs)
        print(kind, i+1, "verified", flush=True)
    require(power() == state, "power changed")
    report["ended"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    with gzip.open(dest, "xt") as f:
        json.dump(report, f, allow_nan=False, separators=(",", ":"))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), sys.argv[2], Path(sys.argv[3]))
