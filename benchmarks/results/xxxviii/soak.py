"""Rotate full synthetic books for two minutes of client time, then verify each."""
from array import array
from datetime import datetime, timezone
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

from study import cross, require, rolling_minimum
from sustained import LIMIT, Sandbox, hashes, power, recover, timings
from report import SECOND, validate


def run(bins):
    paths = {"shanraq-http": str(bins / "after/server"), "load": str(bins / "load")}
    state = power()
    if sys.platform == "darwin":
        require("lowpowermode=0" in state, state)
    result = dict(start=datetime.now(timezone.utc).isoformat(), hashes=hashes(bins),
                  source=cross["fingerprint"](), power=state, clients=128, engine="Hyper",
                  count=LIMIT, books=[])
    pending = []
    active = 0
    with tempfile.TemporaryDirectory(prefix="books-") as temp:
        start = time.monotonic_ns()
        while active < 120 * SECOND:
            require(shutil.disk_usage(temp).free > 800 * 2**20, "low disk space")
            folder = Path(temp) / str(len(pending))
            folder.mkdir()
            api = Sandbox(paths, folder)
            api.env.update(SHANRAQ_HTTP_ENGINE="hyper", SHANRAQ_HTTP_KEEP_ALIVE="1",
                           CROSS_MODE="keep", SHANRAQ_HTTP_MAX_SESSIONS="128")
            try:
                api.start("--create")
                data = json.loads(subprocess.check_output(
                    [paths["load"], api.addr, "sustained", "128", "0", str(LIMIT)],
                    cwd=folder, env=api.env, timeout=105))
            finally:
                peak = api.stop()
            require(data["connections"] == 128 and len(data["sequences"]) == LIMIT,
                    "unexpected connections or response count")
            row = timings(data, LIMIT)
            active += row["elapsed_ns"]
            row.update(peak_bytes=peak, connections=128, receipts=LIMIT,
                       finished_ns=data["finished_ns"])
            pending.append((api, array("I", data["sequences"]), row))
            require(power() == state, "power changed")
            print(len(pending), round(active/SECOND, 2), round(row["ops_s"]),
                  round(row["p99_ns"]/1e6, 2), file=sys.stderr, flush=True)
        result.update(wall_ns=time.monotonic_ns()-start, active_ns=active)
        for api, sequences, row in pending:
            try:
                row["recovery_ns"] = recover(api, sequences)
            finally:
                api.stop()
            shutil.rmtree(api.folder)
            row.update(validate(row, 128, 0, LIMIT))
            row["rolling_min"] = rolling_minimum(row.pop("finished_ns"))
            del row["samples_ns"]
            result["books"].append(row)
            print("verified", len(result["books"]), file=sys.stderr, flush=True)
    require(hashes(bins) == result["hashes"] and result["source"] == cross["fingerprint"](),
            "inputs changed")
    return result


if __name__ == "__main__":
    print(json.dumps(run(Path(sys.argv[1]).resolve()), indent=2, allow_nan=False))
