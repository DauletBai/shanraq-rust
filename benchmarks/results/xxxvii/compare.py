"""Paired adaptive writer trials. Use XXXVI's exact single-run client and checks."""
import datetime
import gzip
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "xxxvi"))
from sustained import LIMIT, cross, hashes, power, require, sample

NAMES = ["XXXVI Native", "XXXVII Native", "XXXVI Hyper", "XXXVII Hyper"]
ORDERS = [[NAMES[(offset + j) % 4] for j in (0, 1, 3, 2)] for offset in range(4)]
CASES = [(c, w, n) for c in (64, 128) for w, n in ((0, 8192), (1024, LIMIT - 1024))]


def measure(bins):
    start = datetime.datetime.now(datetime.timezone.utc).isoformat()
    data = dict(hashes=hashes(bins), system=platform.platform(), start=start,
                source=cross["fingerprint"](), power=[],
                compiler=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                cases=[dict(clients=c, warmup=w, count=n, runs=[]) for c, w, n in CASES])

    def check():
        state = power()
        if sys.platform == "darwin":
            require("lowpowermode=0" in state and any(x in state for x in
                    ("'AC Power'", "'Battery Power'")), state)
        require(not data["power"] or state == data["power"][0], "power changed")
        data["power"].append(state)

    # Both builds support the XXXVI session protocol. Expose each binary in
    # the layout expected by that protocol without changing the archived runner.
    with tempfile.TemporaryDirectory(prefix="paired-") as temp:
        roots = {}
        for version, folder in (("XXXVI", "before"), ("XXXVII", "after")):
            root = Path(temp) / version
            root.mkdir()
            (root / "after").symlink_to(bins / folder, target_is_directory=True)
            (root / "load").symlink_to(bins / "load")
            roots[version] = root
        require(not (roots["XXXVI"] / "after/server").samefile(
            roots["XXXVII"] / "after/server"), "expected distinct builds")
        check()
        for idx, order in enumerate(ORDERS):
            for case in data["cases"][::1 if idx % 2 == 0 else -1]:
                row = {}
                for name in order:
                    version, transport = name.split()
                    check()
                    r = sample(roots[version], "XXXVI " + transport,
                               case["clients"], case["warmup"], case["count"])
                    check()
                    row[name] = r
                    print(idx+1, name, case["clients"], case["count"], round(r["ops_s"]),
                          round(r["p99_ns"]/1e6, 2), "verified", file=sys.stderr, flush=True)
                case["runs"].append(row)
    require(hashes(bins) == data["hashes"] and data["source"] == cross["fingerprint"](),
            "measurement inputs changed")
    return data


if __name__ == "__main__":
    result = measure(Path(sys.argv[1]).resolve())
    with gzip.GzipFile(fileobj=sys.stdout.buffer, mode="wb", mtime=0, compresslevel=5) as out:
        out.write(json.dumps(result, separators=(",", ":"), allow_nan=False).encode())
