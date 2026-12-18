"""Opt-in three-voter synthetic HTTP payments, local drill or provisioned peers."""
import argparse
import datetime
import hashlib
import json
from pathlib import Path
import platform
import select
import socket
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import contextmanager

sys.dont_write_bytecode = True
from cluster import credentials, line, stop, EXAMPLES
from engine import ROOT, Sandbox, power, require, source, timings

BOOK = "synthetic-cluster"


def fingerprint():
    h = hashlib.sha256(bytes.fromhex(source()))
    for file in (Path(__file__), EXAMPLES / "automatic.py", ROOT / "benchmarks/cluster.py"):
        h.update(file.read_bytes())
    return h.hexdigest()


def build():
    output = subprocess.check_output([
        "cargo", "build", "--release", "--locked", "--offline", "-j", "2",
        "-p", "shanraq-http", "--features", "cluster", "--bin", "shanraq-http",
        "--example", "engine_load", "--message-format=json"], cwd=ROOT, text=True)
    return {item["target"]["name"]: item["executable"] for item in map(json.loads, output.splitlines())
            if item.get("executable")}


@contextmanager
def relay(target, delay):
    """Same transparent TCP hop to voter two in both cases. Never terminate TLS."""
    halted = threading.Event()
    failures = []

    def run():
        try:
            while not halted.is_set():
                if not select.select([listener], [], [], 0.1)[0]:
                    continue
                client, _ = listener.accept()
                with client, socket.create_connection(("127.0.0.1", port), 2) as peer:
                    client.settimeout(2)
                    for sock in (client, peer):
                        sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    try:
                        while not halted.is_set():
                            ready = select.select([peer, client], [], [], 0.1)[0]
                            if not ready:
                                continue
                            src = ready[0]
                            data = src.recv(65536)
                            if not data:
                                break
                            if delay and src is peer:
                                time.sleep(delay / 1000)
                            (client if src is peer else peer).sendall(data)
                    except (ConnectionResetError, BrokenPipeError):
                        pass
        except Exception as exc:
            failures.append(exc)

    port = int(target.split(":")[1])
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(4)
        worker = threading.Thread(target=run, daemon=True)
        worker.start()
        try:
            yield f"127.0.0.1:{listener.getsockname()[1]}"
        finally:
            halted.set()
            worker.join(5)
            require(not worker.is_alive() and not failures, f"relay failed: {failures}")


class Cluster:
    def __init__(self, binaries, folder):
        self.binary = binaries["shanraq-http"]
        self.folder = folder
        self.nodes = [None] * 3
        self.peers = [None] * 3
        self.api = Sandbox(binaries, folder)
        credentials(folder)

    def start(self, i, mode):
        child = subprocess.Popen([self.binary, "--voter", str(i), "127.0.0.1:0", mode, BOOK],
                                 stdout=subprocess.PIPE, cwd=self.folder)
        self.nodes[i] = child
        self.peers[i] = line(child)

    def down(self, i):
        if self.nodes[i] is not None:
            stop(self.nodes[i])
            self.nodes[i] = None

    def close(self):
        try:
            self.api.stop()
        finally:
            for i in range(3):
                self.down(i)

    def check(self, n):
        verify_journals(self.folder, n, 4)


def verify_journals(folder, n, ballot):
    """Validate every hash chain and compare actual command bytes in slot order."""
    histories = []
    for i in range(3):
        data = (folder / f"voter-{i}.journal").read_bytes()
        require(len(data) == 32 + (n+1)*286, "missing or extra votes")
        digest = data[:32]
        history = []
        for j in range(n+1):
            pos = 32+j*286
            frame = data[pos:pos+254]
            digest = hashlib.sha256(digest+frame).digest()
            require(digest == data[pos+254:pos+286] and frame[1] == i, "invalid voter chain")
            require(frame[0] == (3 if j else 1) and int.from_bytes(frame[34:42], "big") == ballot
                    and int.from_bytes(frame[42:50], "big") == max(0, j-1), "wrong ballot or slot")
            history.append(frame[50:])
        histories.append(history)
    require(histories[0] == histories[1] == histories[2], "voter histories diverged")


@contextmanager
def local(binaries):
    with tempfile.TemporaryDirectory(prefix="shanraq-distributed-") as folder:
        cluster = Cluster(binaries, Path(folder))
        try:
            for i in range(3):
                cluster.start(i, "new")
            yield cluster
        finally:
            cluster.close()


def crash_after_quorum(binaries):
    """Rebuild with one acknowledging voter and one stale voter."""
    with local(binaries) as nodes:
        api = nodes.api
        api.launch(["--cluster-quorum", BOOK, "4", *nodes.peers])
        nodes.down(2)
        seq = api.load(4, 0, 8, "post")["sequences"]
        api.stop()  # SIGKILL immediately after the replies, no read barrier
        nodes.down(1)
        nodes.down(0)
        for i in (0, 2):
            nodes.start(i, "open")
        api.launch(["--cluster-quorum", BOOK, "8", *nodes.peers])
        api.balances(8)
        api.verify(seq, api.load(4, 0, 8, "retry")["sequences"])
        return len(seq)


def failure_drill(binaries, mode):
    with local(binaries) as nodes:
        api = nodes.api
        def launch(ballot):
            return api.launch([mode, BOOK, str(ballot), *nodes.peers])
        launch(4)
        seq = api.load(4, 0, 8, "post")["sequences"]
        api.balances(8)
        nodes.check(8)
        time.sleep(1.15)  # expired sessions must reconnect before sending
        api.balances(8)
        nodes.down(2)
        seq += api.load(4, 8, 8, "post")["sequences"]
        api.balances(16)
        nodes.down(1)
        api.call("balances", 503)
        pending = dict(id="PAY-17", currency="KZT", amount_minor=1, to="BANK-B")
        pending["from"] = "BANK-A"
        api.call("transfers", 503, pending)
        api.call("receipts/1", 503)
        api.stop()
        nodes.down(0)
        for i in range(3):
            nodes.start(i, "open")
        elapsed = launch(8)
        api.balances(16)
        retry = api.load(4, 0, 16, "retry")
        api.verify(seq, retry["sequences"])
        require(api.call("transfers", 201, pending)["sequence"] == 17, "lost next sequence")
        api.balances(17)
        api.stop()
        # Normal operation allows two replies. A benchmark must reject this.
        nodes.down(2)
        denied = subprocess.run([nodes.binary, mode+"-check", BOOK, "12", *nodes.peers],
                                cwd=nodes.folder, env=api.env, capture_output=True, timeout=10)
        require(denied.returncode != 0 and not denied.stdout and b"no voting majority" in denied.stderr,
                "benchmark accepted a degraded cluster")
        return dict(verified=16, next_sequence=17, reopen_ns=elapsed, unavailable_checks=3)


def measure(api, peers, book, ballot, serial, warm, count, nodes=None, quorum=False):
    mode = "--cluster-quorum-check" if quorum else "--cluster-check"
    flags = ["--serial"] if serial else []
    try:
        startup = api.launch([*flags, mode, book, str(ballot), *peers])
        api.balances(0)
        seq = api.load(16, 0, warm, "post")["sequences"] if warm else []
        if warm:
            api.balances(warm)  # drain the warmup on both paths
        before = time.monotonic_ns()
        out = api.load(16, warm, count, "post")
        total = warm+count
        api.balances(total)
        barrier = time.monotonic_ns() - before
        result = timings(out, count)
        result["barrier_ns"] = barrier
        require(barrier >= result["elapsed_ns"], "invalid barrier clock")
        if nodes:
            nodes.check(total)
        api.stop()
        reopen = api.launch([*flags, mode, book, str(ballot+4), *peers])
        api.balances(total)
        retry = api.load(16, 0, total, "retry")
        api.verify(seq+out["sequences"], retry["sequences"])
        result.update(startup_ns=startup, reopen_ns=reopen, checked_receipts=total, errors=0)
        return result
    finally:
        api.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quorum", action="store_true", help="compare grouped policies or select quorum on dedicated peers")
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--rounds", type=int, default=4, choices=[4, 8])
    parser.add_argument("--peers", nargs=3, help="three provisioned, dedicated test voters in ID order")
    parser.add_argument("--book")
    parser.add_argument("--identity", type=Path)
    parser.add_argument("--serial", action="store_true")
    parser.add_argument("--warm", action="store_true")
    parser.add_argument("--require-ac", action="store_true")
    args = parser.parse_args()
    if args.peers:
        if not args.book or not args.identity or args.smoke or len(set(args.peers)) != 3:
            parser.error("--peers requires three endpoints, --book and --identity, for one fresh book")
    elif args.identity or args.book or args.serial or args.warm:
        parser.error("these options require --peers")
    binaries = build()
    rev = fingerprint()
    def supply():
        value = power()
        if args.require_ac:
            require("'AC Power'" in value and "lowpowermode=0" in value, "AC power required")
        return value
    report = dict(schema=1, suite="quorum-http" if args.quorum else "distributed-http", cpu=platform.machine(), system=platform.platform(),
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(), source_sha256=rev,
                  rustc=subprocess.check_output(["rustc", "-V"],text=True).strip(),
                  topology="operator-provisioned" if args.peers else "loopback", clients=16,
                  smoke=args.smoke, power=[supply()], cases=[])
    if sys.platform == "darwin":
        report["cpu"] = subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"],text=True).strip()
    if args.peers:
        api = Sandbox(binaries, args.identity.resolve())
        result = measure(api, args.peers, args.book, 4, args.serial, 16 if args.warm else 0, 64, quorum=args.quorum)
        report["cases"].append(dict(serial=args.serial, quorum=args.quorum, warmup=16 if args.warm else 0, count=64, runs=[result]))
        report["power"].append(supply())
    else:
        report["fault_drill"] = failure_drill(binaries, "--cluster-quorum" if args.quorum else "--cluster")
        if args.quorum:
            report["intersecting_recovery"] = crash_after_quorum(binaries)
            report["barrier"] = "wall ns from client launch through verified balances after all replies"
        report["rounds"] = 1 if args.smoke else args.rounds
        report["transport"] = "mTLS 1.3, reused sessions, TCP relay on voter 2, delay per return read"
        report["latency"] = "closed loop HTTP/1 connect to EOF, nearest rank, ns in payment ID order"
        cases = report["cases"]
        count = 16 if args.smoke else 64
        for warm in (0,16):
            for delay in (0,4):
                policies = [(False, False), (False, True)] if args.quorum else [(True, False), (False, False)]
                for serial, quorum in policies:
                    cases.append(dict(warmup=warm, delay_ms=delay, serial=serial, quorum=quorum, count=count, runs=[]))
        rounds = report["rounds"]
        for i in range(rounds):
            order = list(range(len(cases)))
            if i%2:
                order.reverse()
            if (i//2)%2:
                order = order[4:]+order[:4]
            for j in order:
                c = cases[j]
                report["power"].append(supply())
                with local(binaries) as nodes, relay(nodes.peers[2], c["delay_ms"]) as addr:
                    stats = measure(nodes.api, [*nodes.peers[:2],addr], BOOK, 4, c["serial"],
                                    c["warmup"], count, nodes, c["quorum"])
                c["runs"].append(stats)
                report["power"].append(supply())
            print(f"Verified round {i+1}/{rounds}", file=sys.stderr)
    require(rev == fingerprint(), "benchmark sources changed")
    print(json.dumps(report, separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    main()
