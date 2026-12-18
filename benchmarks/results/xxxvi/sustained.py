"""Synthetic payments on two disposable long-day HTTP builds. No remote hosts."""
import datetime
import gzip
import hashlib
import http.client
import json
import platform
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]
cross = runpy.run_path(str(ROOT / "benchmarks/cross/run.py"))
from distributed import verify_journals
from engine import Sandbox, power, require, timings

LIMIT = 65_536
NAMES = ["XXXV Native", "XXXVI Native", "XXXV Hyper", "XXXVI Hyper"]
ORDERS = [[NAMES[(offset + j) % 4] for j in (0, 1, 3, 2)] for offset in range(4)]
CASES = [(64, 0, 8192), (64, 1024, LIMIT - 1024), (128, 1024, LIMIT - 1024)]


def balances(api, n):
    state = api.call("balances")
    require(state == dict(currency="KZT", postings=n, limit=LIMIT,
                          balances_minor={"BANK-A": 100000-n, "BANK-B": 50000+n}),
            "incorrect balances or book limit")


def recover(api, sequences):
    total = len(sequences)
    require(sorted(sequences) == list(range(1, total+1)), "missing or duplicate sequence")
    verify_journals(api.folder / "voters", total, 1)
    restart = api.start("--open")
    balances(api, total)
    headers = {"Authorization": "Bearer " + api.env["SHANRAQ_READER_TOKEN"]}
    reader = http.client.HTTPConnection(api.addr, timeout=10)
    try:
        for i, seq in enumerate(sequences, 1):
            reader.request("GET", f"/v1/receipts/{seq}", headers=headers)
            response = reader.getresponse()
            require(response.status == 200 and not response.will_close, "receipt lookup failed")
            require(json.load(response) == dict(sequence=seq, id=f"PAY-{i}", currency="KZT",
                    amount_minor=1, from_after_minor=100000-seq, to_after_minor=50000+seq,
                    **{"from": "BANK-A", "to": "BANK-B"}), "receipt mismatch")
    finally:
        reader.close()
    retry = cross["post"](api, 200, "OPERATOR")
    require(retry["replayed"] and retry["sequence"] == sequences[0], "bad replay")
    cross["post"](api, 409, "OPERATOR", 2)
    if total == LIMIT:
        api.call("transfers", 503, dict(id="OVERFLOW", currency="KZT", amount_minor=1,
                 **{"from": "BANK-A", "to": "BANK-B"}))
    balances(api, total)
    return restart


def sample(bins, name, clients, warmup, count):
    version, engine = name.split()
    paths = {"shanraq-http": str(bins / ("before" if version == "XXXV" else "after") / "server"),
             "load": str(bins / "load")}
    with tempfile.TemporaryDirectory(prefix="sustained-") as temp:
        api = Sandbox(paths, Path(temp))
        api.env.update(SHANRAQ_HTTP_ENGINE=engine.lower(), SHANRAQ_HTTP_KEEP_ALIVE="1",
                       CROSS_MODE="keep")
        api.env.pop("SHANRAQ_HTTP_MAX_SESSIONS", None)
        if clients == 128:
            require(version == "XXXVI", "128 sessions require the candidate")
            api.env["SHANRAQ_HTTP_MAX_SESSIONS"] = "128"
        try:
            api.start("--create")
            data = json.loads(subprocess.check_output(
                [paths["load"], api.addr, "sustained", str(clients), str(warmup), str(count)],
                cwd=api.folder, env=api.env, timeout=105))
            peak = api.stop()
            result = timings(data, count)
            require(data["connections"] == clients and len(data["sequences"]) == count+warmup,
                    "workload changed")
            ends = data["finished_ns"]
            require(len(ends) == count and max(ends) == result["elapsed_ns"] and
                    all(a <= b for a, b in zip(data["samples_ns"], ends)), "invalid completion")
            restart = recover(api, data["sequences"])
            return dict(**result, finished_ns=ends, recovery_ns=restart, peak_bytes=peak,
                        receipts=count+warmup, connections=clients)
        finally:
            api.stop()


def hashes(bins):
    return {n: hashlib.sha256((bins/n).read_bytes()).hexdigest()
            for n in ("before/server", "after/server", "load")}


def measure(bins):
    data = dict(hashes=hashes(bins), system=platform.platform(), source=cross["fingerprint"](),
                start=datetime.datetime.now(datetime.timezone.utc).isoformat(), power=[],
                compiler=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                cases=[dict(clients=c, warmup=w, count=n, runs=[]) for c, w, n in CASES])
    def check():
        state = power()
        if sys.platform == "darwin":
            require("lowpowermode=0" in state and any(x in state for x in
                    ("'AC Power'", "'Battery Power'")), state)
        require(not data["power"] or state == data["power"][0], "power source changed")
        data["power"].append(state)
    check()
    for idx, order in enumerate(ORDERS):
        for case in data["cases"][::1 if idx % 2 == 0 else -1]:
            row = {}
            for name in order:
                if case["clients"] == 128 and name.startswith("XXXV "):
                    continue
                check()
                r = sample(bins, name, case["clients"], case["warmup"], case["count"])
                check()
                row[name] = r
                print(idx+1, name, case["clients"], case["count"], round(r["ops_s"]), round(r["p99_ns"]/1e6, 2),
                      "verified", file=sys.stderr, flush=True)
            case["runs"].append(row)
    require(hashes(bins) == data["hashes"] and data["source"] == cross["fingerprint"](),
            "inputs changed")
    return data


if __name__ == "__main__":
    result = measure(Path(sys.argv[1]).resolve())
    sys.stdout.buffer.write(gzip.compress(json.dumps(result, separators=(",", ":"),
                                                   allow_nan=False).encode(), mtime=0))
