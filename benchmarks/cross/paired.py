"""Run two mirrored six-adapter series. Print the comparison without storing reports."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

from compare import check, compare

HERE = Path(__file__).resolve().parent


def fingerprints(bins):
    return {k: hashlib.sha256(Path(v).read_bytes()).hexdigest() for k, v in bins.items()}


def measure(bins, args, local):
    files = fingerprints(bins)
    command = [sys.executable, "-B", str(HERE / "run.py"), "--sessions", *args]
    if not local and sys.platform == "darwin":
        command.append("--require-ac")
    reports = []
    for extra in ([], ["--reverse"]):
        check(fingerprints(bins) == files, "Binary changed before run")
        data = json.loads(subprocess.check_output(command + extra, cwd=HERE))
        check(fingerprints(bins) == files, "Binary changed during run")
        data.update(schema=2, binary_sha256=files,
                    ended_utc=datetime.datetime.now(datetime.timezone.utc).isoformat())
        reports.append(data)
    compare(*reports, local=local)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--burst", action="store_true", help="Include 128-client cases")
    parser.add_argument("--local", action="store_true", help="Allow stable battery power on macOS")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="shanraq-pair-") as work:
        os.environ["CARGO_TARGET_DIR"] = work
        runner = runpy.run_path(str(HERE / "run.py"))
        bins = runner["build"]()
        check(all(Path(p).resolve().is_relative_to(Path(work).resolve()) for p in bins.values()),
              "Build escaped temporary target")
        measure(bins, ["--burst"] if options.burst else [], options.local)


if __name__ == "__main__":
    main()
