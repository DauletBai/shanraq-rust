"""Profile a disposable Native payment sandbox separately from the rankings."""
import argparse
import json
from pathlib import Path
import select
import signal
import subprocess
import sys
import tempfile

# engine imports the financial runner as "run". Load its directory first.
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from distributed import verify_journals
from engine import Sandbox, require, timings


def capture(server, client, lanes):
    with tempfile.TemporaryDirectory(prefix="native-profile-") as work:
        folder = Path(work)
        env = Sandbox({}, folder).env
        env.update(SHANRAQ_HTTP_ENGINE="native", SHANRAQ_HTTP_KEEP_ALIVE="1", CROSS_MODE="keep")
        if lanes == 128:
            env["SHANRAQ_HTTP_MAX_SESSIONS"] = "128"
        else:
            env.pop("SHANRAQ_HTTP_MAX_SESSIONS", None)
        with subprocess.Popen([server, "--create", "voters", "synthetic-day"], cwd=folder,
                              env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as child:
            try:
                require(select.select([child.stdout], [], [], 15)[0], "sandbox startup timeout")
                url = child.stdout.readline().decode().strip()
                require(url.startswith("http://127.0.0.1:"), "sandbox startup failed")
                output = subprocess.check_output(
                    [client, url[7:], "payment", str(lanes), "0", "1024"],
                    env=env, cwd=folder, timeout=15)
                child.send_signal(signal.SIGINT)
                raw, _ = child.communicate(timeout=10)
                require(child.returncode == 0 and raw, "expected a latency-profile build")
            finally:
                if child.poll() is None:
                    child.kill()
        data = json.loads(output)
        require(data["connections"] == lanes, "socket count mismatch")
        verify_journals(folder / "voters", 1024, 1)
        profile = json.loads(raw)
        groups = profile["group_size"]
        require(sum(groups) == 1024 and len(groups) == len(profile["submit_ns"])
                and len(profile["queue_ns"]) == len(profile["native_delivery_ns"]) == 1024
                and sum(n > 1 for n in groups) == len(profile["local_batch_ns"]),
                "incomplete stage samples")
        # Older archived builds predate the per-voter clocks.
        if "journal_ns" in profile or "worker_drain_ns" in profile:
            n = len(profile["local_batch_ns"])
            journals = profile.get("journal_ns", [])
            require(len(profile.get("worker_drain_ns", [])) == n and len(journals) == 3
                    and all(len(voter) == n and all(len(row) == 3 for row in voter)
                            for voter in journals), "incomplete voter samples")
        return dict(stages=profile, client=timings(data, 1024))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server", type=Path)
    parser.add_argument("client", type=Path)
    parser.add_argument("--clients", type=int, choices=(16, 32, 64, 128), default=64)
    args = parser.parse_args()
    print(json.dumps(capture(args.server.resolve(), args.client.resolve(), args.clients),
                     separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    main()
