"""Capture the two instrumented builds separately from the throughput series."""
import gzip
import json
from pathlib import Path
import runpy
import sys

runner = Path(__file__).resolve().parents[2] / "cross/profile_native.py"
capture = runpy.run_path(str(runner))["capture"]
server, client, dest = (Path(arg).resolve() for arg in sys.argv[1:])
rows = [capture(server, client, 128)["stages"] for _ in range(6)]
with gzip.open(dest, "xt") as output:
    json.dump(rows, output, separators=(",", ":"))
