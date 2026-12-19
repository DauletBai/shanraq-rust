"""XL. Matched local 128-lane HTTP runs, or paired long books."""
import datetime
import gzip
import hashlib
import json
import platform
import runpy
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
CROSS = HERE.parents[1] / "cross"
cross = runpy.run_path(str(CROSS / "run.py"))
from engine import Sandbox, power, require, timings

NAMES = ["control", "native", "shanraq", "hyper", "axum", "actix", "laravel"]
CLIENTS = 128


def book(bins):
    recover = runpy.run_path(str(HERE.parent / "xxxvi/sustained.py"))["recover"]
    with tempfile.TemporaryDirectory(prefix="xl-") as tmp:
        api = Sandbox(bins, Path(tmp))
        api.env.update(SHANRAQ_HTTP_ENGINE="native", CROSS_MODE="keep",
                       SHANRAQ_HTTP_KEEP_ALIVE="1", SHANRAQ_HTTP_MAX_SESSIONS="128")
        try:
            api.start("--create")
            out = json.loads(subprocess.check_output(
                [bins["load"], api.addr, "sustained", "128", "1024", "64512"],
                cwd=tmp, env=api.env, timeout=105))
            peak = api.stop()
            result = timings(out, 64512)
            ends = out["finished_ns"]
            require(out["connections"] == CLIENTS and len(out["sequences"]) == 65536 and
                    len(ends) == 64512 and max(ends) == result["elapsed_ns"] and
                    all(a <= b for a, b in zip(out["samples_ns"], ends)), "invalid book")
            restart = recover(api, out["sequences"])
            return dict(**result, recovery_ns=restart, finished_ns=ends, errors=0,
                        connections=CLIENTS, peak_rss_bytes=peak, checked_receipts=65536)
        finally:
            api.stop()


def order(r):
    seq = [NAMES[(r + i) % 7] for i in (0, 1, 6, 2, 5, 3, 4)]
    return seq if r < 7 else seq[::-1]


def main(folder, kind, output):
    require(kind in ("short", "long"), "expected short or long")
    short = kind == "short"
    paths = ["before/server", "after/server", "load"]
    hashes = {p: hashlib.sha256((folder / p).read_bytes()).hexdigest() for p in paths}
    require(hashes[paths[0]] != hashes[paths[1]], "identical builds")

    def bins(name):
        return {"shanraq-http": str(folder / paths[int(name != "control")]),
                "load": str(folder / "load")}

    def sample(name, case, probe=False):
        return cross["sample"](bins(name), "native" if name == "control" else name, case, probe)

    state = power()
    if sys.platform == "darwin":
        require("lowpowermode=0" in state, state)
    now = lambda: datetime.datetime.now(datetime.timezone.utc).isoformat()
    packages = tomllib.loads((CROSS / "Cargo.lock").read_text())["package"]
    report = dict(kind=kind, control="a7e1df21d5069f40dbea009d511391a41532efb8",
                  source=cross["fingerprint"](), hashes=hashes, power=state,
                  compiler=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  system=platform.platform(), started=now(), cases=[], versions={
                      p["name"]: p["version"] for p in packages if p["name"] in
                      ("axum", "hyper", "actix-web", "laravel-rust", "tokio", "shanraq-http")})
    if short:
        for profile in ("json", "payment"):
            probe = dict(profile=profile, clients=CLIENTS, mode="keep", count=128, warmup=0)
            baseline = sample("control", probe, True)
            for name in NAMES[1:]:
                require(sample(name, probe, True) == baseline, "preflight mismatch " + name)
    groups = [(p, w, n) for p, n in (("json", 4096), ("payment", 896))
              for w in (0, 128)] if short else [("payment", 1024, 64512)]
    for r in range(14 if short else 4):
        # Give ephemeral loopback ports time to leave TIME_WAIT.
        if short and r:
            time.sleep(11)
        names = order(r) if short else NAMES[:2][::1 if r % 2 == 0 else -1]
        for profile, warm, count in groups[::1 if r % 2 == 0 else -1]:
            case = dict(profile=profile, clients=CLIENTS, mode="keep", count=count, warmup=warm)
            for name in names:
                require(power() == state, "power changed")
                data = sample(name, case) if short else book(bins(name))
                report["cases"].append(dict(**case, adapter=name, round=r+1, run=data))
            print(r+1, profile, warm, len(report["cases"]), flush=True)
    require(power() == state, "power changed")
    report["ended"] = now()
    with gzip.open(output, "xt") as f:
        json.dump(report, f, separators=(",", ":"))


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(), sys.argv[2], sys.argv[3])
