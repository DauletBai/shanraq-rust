"""Repeat the frozen XXXVII paired protocol on the next two builds."""
import gzip
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "xxxvii"))
from compare import NAMES, ORDERS, CASES, cross, measure, require
from results import observations, read, rolling_minimum, summary, change

# Keep the frozen harness's grouping and transport routing. Its two internal
# roles are bin/before and bin/after, identified independently by SHA-256.
LABELS = dict(zip(NAMES, ("XXXVII Native", "XXXVIII Native", "XXXVII Hyper", "XXXVIII Hyper"), strict=True))


def check_source(control):
    script = str((control / "benchmarks/cross/run.py").resolve())
    digest = subprocess.check_output([
        sys.executable, "-B", "-c",
        'import runpy,sys; print(runpy.run_path(sys.argv[1])["fingerprint"]())', script],
        text=True).strip()
    require(digest == read(HERE.parent / "xxxvii/data.json.gz")["source"], "control mismatch")
    return digest


def run(control, bins):
    digest = check_source(control)
    result = measure(bins)
    result.update(labels=LABELS, control=digest)
    with gzip.GzipFile(fileobj=sys.stdout.buffer, mode="wb", mtime=0, compresslevel=5) as out:
        out.write(json.dumps(result, separators=(",", ":"), allow_nan=False).encode())


if __name__ == "__main__":
    run(Path(sys.argv[1]), Path(sys.argv[2]).resolve())
