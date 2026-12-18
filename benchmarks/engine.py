"""Benchmark authenticated, synthetic payments against fresh loopback servers."""
import argparse
import datetime
import hashlib
import http.client
import json
import os
import platform
import secrets
import select
import signal
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from run import ROOT, power, revision


def source():
    h = hashlib.sha256(revision().encode())
    for pattern in ("benchmarks/engine.py", "examples/shanraq-http/Cargo.toml",
                    "examples/shanraq-http/src/*.rs", "examples/shanraq-http/examples/engine_load.rs",
                    "crates/shanraq-iso20022/fixtures/transfer.xml"):
        for path in sorted(ROOT.glob(pattern)):
            h.update(str(path.relative_to(ROOT)).encode() + b"\0")
            h.update(hashlib.sha256(path.read_bytes()).digest())
    return h.hexdigest()


def timings(out, count):
    values = sorted(out["samples_ns"])
    elapsed = out["elapsed_ns"]
    if len(values) != count or not 0 < values[0] <= values[-1] <= elapsed:
        raise ValueError("invalid latency samples")
    return dict(elapsed_ns=elapsed, samples_ns=out["samples_ns"], ops_s=count * 1e9 / elapsed,
                max_ns=values[-1], **{f"p{p}_ns": values[(p * count - 1) // 100] for p in (50, 95, 99)})


def require(ok, message):
    if not ok:
        raise ValueError(message)


class Sandbox:
    def __init__(self, binaries, folder):
        self.binaries, self.folder = binaries, folder
        self.env = dict(os.environ)
        for role in ("READER", "OPERATOR", "AUDITOR"):
            self.env[f"SHANRAQ_{role}_TOKEN"] = secrets.token_hex(32)
        self.child = None

    def start(self, mode, serial=False, extra=()):
        args = [mode, "voters", "synthetic-day", *extra] if mode else []
        if serial:
            args.insert(0, "--serial")
        return self.launch(args)

    def launch(self, args):
        before = time.monotonic_ns()
        self.child = subprocess.Popen([self.binaries["shanraq-http"], *args], cwd=self.folder,
                                      stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=self.env)
        if not select.select([self.child.stdout], [], [], 90)[0]:
            raise TimeoutError("sandbox startup")
        url = self.child.stdout.readline().decode().strip()
        require(url.startswith("http://127.0.0.1:"), "sandbox failed to bind")
        self.addr = url[7:]
        return time.monotonic_ns() - before

    def stop(self):
        if self.child is None:
            return
        child, self.child = self.child, None
        child.kill()
        try:
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            require(child.returncode == -signal.SIGKILL, "sandbox exited unexpectedly")
            return usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024)
        finally:
            child.stdout.close()

    def load(self, clients, offset, count, action):
        run = subprocess.check_output([self.binaries["engine_load"], self.addr,
                                       str(clients), str(offset), str(count), action],
                                      env=self.env, cwd=self.folder, timeout=120)
        return json.loads(run)

    def call(self, path, expected=200, body=None):
        role = "OPERATOR" if body else "READER"
        token = self.env[f"SHANRAQ_{role}_TOKEN"]
        conn = http.client.HTTPConnection(self.addr, timeout=6)
        try:
            conn.request("POST" if body else "GET", "/v1/" + path,
                         json.dumps(body) if body else None,
                         {"Authorization": "Bearer " + token, "Content-Type": "application/json"})
            reply = conn.getresponse()
            data = json.load(reply)
            require(reply.status == expected, f"{path}: HTTP {reply.status}, expected {expected}")
            return data
        finally:
            conn.close()

    def verify(self, original, retries):
        n = len(original)
        require(len(retries) == n, "missing retry")
        seen = set()
        for i, (a, b) in enumerate(zip(original, retries), 1):
            seq = a if i % 2 else b
            require((b if i % 2 else a) is None and seq in range(1, n+1) and seq not in seen,
                    f"invalid receipt number for PAY-{i}")
            seen.add(seq)
            require(self.call(f"receipts/{seq}") == {
                "sequence": seq, "id": f"PAY-{i}", "from": "BANK-A", "to": "BANK-B",
                "currency": "KZT", "amount_minor": 1,
                "from_after_minor": 100000-seq, "to_after_minor": 50000+seq
            }, f"incorrect posting {seq}")
        payment = {"id": "PAY-1", "from": "BANK-A", "to": "BANK-B",
                   "currency": "KZT", "amount_minor": 2}
        self.call("transfers", 409, payment)
        if n == 1024:
            self.call("transfers", 503, dict(payment, id="OVERFLOW"))
        self.call(f"receipts/{n+1}", 404)
        self.balances(n)

    def balances(self, n):
        data = self.call("balances")
        require(data["postings"] == n and data["limit"] == 1024 and
                data["balances_minor"] == {"BANK-A": 100000-n, "BANK-B": 50000+n},
                "balance or posting mismatch")


def measure(binaries, case):
    serial = case["name"].startswith("serial-")
    replicated = serial or case["name"].startswith("replicated-")
    clients, warm, count = case["clients"], case["warmup"], case["count"]
    with tempfile.TemporaryDirectory(prefix="shanraq-engine-") as folder:
        server = Sandbox(binaries, folder)
        try:
            result = {"startup_ns": server.start("--create" if replicated else "", serial)}
            prefix = server.load(clients, 0, warm, "post")["sequences"] if warm else []
            out = server.load(clients, warm, count, "post")
            result.update(timings(out, count))
            total = warm + count
            server.balances(total)
            if replicated:
                result["peak_rss_bytes"] = server.stop()
                result["journal_bytes"] = sum(p.stat().st_size for p in Path(folder, "voters").glob("*.journal"))
                result["reopen_ns"] = server.start("--open", serial)
                server.balances(total)
            retry = server.load(clients, 0, total, "retry")
            server.verify(prefix + out["sequences"], retry["sequences"])
            peak = server.stop()
            if replicated:
                result["reopened_peak_rss_bytes"] = peak
            else:
                result["peak_rss_bytes"] = peak
            result.update(retry=timings(retry, total), checked_receipts=total, errors=0)
            return result
        finally:
            server.stop()


def recovery(binaries, index, count):
    """Rotate four recovery paths over byte-identical copies of a killed book."""
    tail = min(16, count // 2)
    result = {}
    with tempfile.TemporaryDirectory(prefix="shanraq-restart-") as folder:
        server = Sandbox(binaries, folder)
        logs = Path(folder, "voters")
        original = Path(folder, "original")

        def export(n):
            image = Path(folder, f"day-{n}.img")
            before = time.monotonic_ns()
            slots, digest = subprocess.check_output(
                [binaries["shanraq-http"], "--snapshot", logs, "synthetic-day", image],
                text=True, cwd=folder, timeout=90).split()
            result[f"export_{n}_ns"] = time.monotonic_ns() - before
            require(int(slots) == n and len(bytes.fromhex(digest)) == 32, "invalid anchor")
            return image, slots, digest

        try:
            server.start("--create")
            seq = server.load(16, 0, count-tail, "post")["sequences"]
            server.balances(count-tail)
            server.stop()
            earlier = export(count-tail)
            server.start("--open")
            seq += server.load(16, count-tail, tail, "post")["sequences"]
            server.balances(count)
            server.stop()
            shutil.copytree(logs, original)
            latest = export(count)
            shutil.rmtree(logs)
            files = sorted(original.glob("*.journal"))
            require(len(files) == 3, "missing journal")
            result["input_sha256"] = [hashlib.sha256(p.read_bytes()).hexdigest() for p in files]
            result["image_bytes"] = latest[0].stat().st_size
            modes = [("full", "--full-replay", (), count), ("local", "--open", (), 0),
                     ("image", "--restore", latest, 0), ("tail", "--restore", earlier, tail)]
            pos = index % len(modes)
            for name, mode, extra, length in modes[pos:] + modes[:pos]:
                shutil.copytree(original, logs)
                require([hashlib.sha256((logs/p.name).read_bytes()).hexdigest() for p in files]
                        == result["input_sha256"], "copy mismatch")
                elapsed = server.start(mode, extra=extra)
                server.balances(count)
                growth = [(logs/p.name).stat().st_size - p.stat().st_size for p in files]
                require(growth == [286 * (1 + length)] * 3, f"{name} unexpected writes {growth}")
                retry = server.load(16, 0, count, "retry")
                server.verify(seq, retry["sequences"])
                server.stop()
                result[name] = dict(reopen_ns=elapsed, added_bytes=sum(growth), checked=count)
                shutil.rmtree(logs)
        finally:
            server.stop()
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=5, choices=range(3, 16))
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--capacity", action="store_true", help="separate full-book stress test")
    parser.add_argument("--compare", action="store_true", help="serial and grouped on the same journals")
    parser.add_argument("--recovery", action="store_true", help="paired restart drill with verified snapshots")
    args = parser.parse_args()
    if args.recovery and (args.capacity or args.compare):
        parser.error("recovery is a separate comparison")
    if sys.platform not in ("darwin", "linux") or (args.smoke and args.capacity):
        parser.error("use macOS or Linux and choose one mode")
    os.chdir(ROOT)
    rev = source()
    build = subprocess.check_output(["cargo", "build", "--release", "--locked", "--offline", "-j", "2",
                                     "-p", "shanraq-http", "--bin", "shanraq-http", "--example", "engine_load",
                                     "--message-format=json"], text=True)
    binaries = {m["target"]["name"]: m["executable"] for m in map(json.loads, build.splitlines())
                if m.get("executable")}
    rounds = 1 if args.smoke or args.capacity else args.rounds
    backends = ("serial", "replicated") if args.compare else ("memory", "replicated")
    suite = "engine-commit" if args.compare else "engine"
    cases = [dict(name=f"{storage}-{clients}", clients=clients, mode=mode,
                  count=1024 if args.capacity else 16 if args.smoke else 128,
                  warmup=16 if mode == "warm" else 0, runs=[])
             for clients in ([16] if args.capacity else [1, 4, 16])
             for storage in backends
             for mode in (["cold"] if args.capacity else ["cold", "warm"])]
    cpu = platform.machine()
    if sys.platform == "darwin":
        cpu = subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
    report = dict(schema=1, suite=suite + ("-capacity" if args.capacity else ""),
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  cpu=cpu, system=platform.platform(), rustc=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                  source_sha256=rev, smoke=args.smoke, rounds=rounds, power=[power()], cases=cases,
                  latency="closed loop, connect to EOF, nearest rank, nanoseconds in payment ID order",
                  transport="HTTP/1 loopback, new connection, one writer, 50% JSON / 50% pacs.009",
                  retry="opposite format, includes warmup IDs, after restart for replicated books",
                  peak_rss="initial sandbox process through kill, excluding client and restarted server")
    if args.recovery:
        count = 32 if args.smoke else 1024
        report = {k: report[k] for k in ("schema", "started_utc", "cpu", "system", "rustc",
                                        "source_sha256", "smoke", "rounds", "power")}
        report.update(suite="engine-recovery", postings=count, suffix=16, runs=[],
                      timing="process launch to address announcement, OS caches retained")
    for i in range(rounds):
        if args.recovery:
            report["runs"].append(recovery(binaries, i, count))
            report["power"].append(power())
            print(f"Restart round {i+1}/{rounds} verified", file=sys.stderr)
            continue
        start = (5*i) % len(cases)
        order = cases[start:] + cases[:start]
        if args.compare and i % 2:
            order.reverse()
        for case in order:
            case["runs"].append(measure(binaries, case))
        report["power"].append(power())
        print(f"Round {i+1}/{rounds} verified", file=sys.stderr)
    require(source() == rev, "sources changed during measurement")
    print(json.dumps(report, separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    main()
