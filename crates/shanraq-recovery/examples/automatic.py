"""Run the disposable five-process RTGS drill on macOS or Linux."""
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import ssl
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[3]


def build(release=False):
    cmd = ["cargo", "build", "--offline", "--locked", "-p", "shanraq-recovery",
           "--features", "mtls", "--example", "automatic", "--message-format=json"]
    if release:
        cmd.extend(["--release", "-j", "2"])
    out = subprocess.check_output(cmd, cwd=ROOT, text=True)
    return next(item["executable"] for item in map(json.loads, out.splitlines())
                if item.get("executable") and item["target"]["name"] == "automatic")


def credentials(folder):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=folder, check=True, capture_output=True)

    openssl("req", "-new", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
            "-nodes", "-days", "1", "-subj", "/CN=Shanraq local drill", "-keyout", "ca.key",
            "-out", "ca.pem", "-addext", "basicConstraints=critical,CA:TRUE",
            "-addext", "keyUsage=critical,keyCertSign")
    openssl("x509", "-in", "ca.pem", "-outform", "DER", "-out", "ca.der")
    for name in [f"{role}-{i}" for role in ("voter", "candidate") for i in range(3)] + ["outsider"]:
        usage = "serverAuth" if name.startswith("voter") else "clientAuth"
        (folder / "extensions").write_text(
            "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n"
            f"extendedKeyUsage={usage}\nsubjectAltName=DNS:{name}.shanraq.test\n")
        openssl("req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
                "-nodes", "-subj", f"/CN={name}", "-keyout", name+".pemkey", "-out", "req")
        openssl("x509", "-req", "-in", "req", "-CA", "ca.pem", "-CAkey", "ca.key",
                "-CAcreateserial", "-days", "1", "-extfile", "extensions", "-out", name+".pem")
        openssl("x509", "-in", name+".pem", "-outform", "DER", "-out", name+".der")
        openssl("pkcs8", "-topk8", "-nocrypt", "-in", name+".pemkey", "-outform", "DER",
                "-out", name+".key")
    (folder / "ca.key").unlink()


def check_access(folder, address, session=False):
    seed = hashlib.sha256(b"shanraq-rtgs-v1\0" + (b"cluster-benchmark\0" if session else b"private-drill\0") + (2048 if session else 16).to_bytes(8, "big")
                          + b"A\0USD" + (10000).to_bytes(8, "big")
                          + b"B\0USD" + (5000).to_bytes(8, "big")).digest()
    probe = bytes([4, 0]) + seed + bytes(220)
    wrong_owner = bytes([1, 0]) + seed + (5).to_bytes(8, "big") + bytes(212)

    def request(name, data, followup=None):
        ctx = ssl.create_default_context(cafile=str(folder / "ca.pem"))
        ctx.set_alpn_protocols(["shanraq-rtgs/1"])
        if name:
            ctx.load_cert_chain(folder / (name+".pem"), folder / (name+".pemkey"))
        with socket.create_connection(("127.0.0.1", int(address.split(":")[1])), 3) as s:
            try:
                with ctx.wrap_socket(s, server_hostname="voter-0.shanraq.test") as conn:
                    assert conn.version() == "TLSv1.3"
                    conn.sendall(data)
                    reply = conn.recv(244)
                    if followup:
                        assert len(reply) == 244
                        conn.sendall(followup)
                        return conn.recv(244)
                    return reply
            except (ssl.SSLError, ConnectionError):
                return b""

    if session:
        assert request("candidate-0", probe, probe)
        assert not request("candidate-0", probe, wrong_owner)
        return
    assert request("candidate-0", probe)
    assert not request(None, probe)
    assert not request("outsider", probe)
    assert not request("candidate-0", wrong_owner)
    assert (folder / "voter-0.journal").stat().st_size == 32
    print("TLS 1.3: refused missing and unlisted certificates and incorrect ballot owner.")


def line(child, skip_wait=False):
    end = time.monotonic() + 15
    while time.monotonic() < end:
        if not select.select([child.stdout], [], [], max(0, end-time.monotonic()))[0]:
            break
        text = child.stdout.readline().decode().strip()
        if not text:
            raise RuntimeError(f"child {child.pid} exited prematurely")
        if not skip_wait or text != "waiting":
            return text
    raise TimeoutError(f"child {child.pid} did not report its role")


def stop(child):
    if child.poll() is None:
        child.kill()
    child.wait(timeout=5)
    child.stdout.close()


def exercise(exe, folder):
    children = []

    def spawn(role, idx, *args):
        p = subprocess.Popen([exe, role, str(idx), *args], cwd=folder,
                             stdout=subprocess.PIPE, bufsize=0)
        children.append(p)
        return p

    def elected(child, after, count):
        event = line(child, True)
        parts = event.split()
        assert parts[0] == "leader" and int(parts[1]) > after, event
        assert parts[2:] == ["recovered", str(count), "postings", "2" if count else "1"], event
        print(event)
        return int(parts[1])

    try:
        persistent = spawn("voter", 0, "new", "reuse")
        check_access(folder, line(persistent), session=True)
        stop(persistent)
        (folder / "voter-0.journal").unlink()
        voters = [spawn("voter", i, "new") for i in range(3)]
        addresses = list(map(line, voters))
        check_access(folder, addresses[0])
        first = spawn("candidate", 0, *addresses)
        ballot = elected(first, 0, 0)
        standby = spawn("candidate", 1, *addresses)
        assert line(standby) == "waiting"
        stop(voters[0])
        stop(first)
        ballot = elected(standby, ballot, 1)
        stop(voters[1])
        assert line(standby, True) == "demoted"
        print("Lost majority: replacement stepped down.")
        stop(standby)
        stop(voters[2])
        addresses = [line(spawn("voter", i, "restart")) for i in range(3)]
        elected(spawn("candidate", 0, *addresses), ballot, 2)
        print("Cold restart: two postings, A = USD 75.00, B = USD 75.00.")
    finally:
        for child in reversed(children):
            if not child.stdout.closed:
                stop(child)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("enable Python assertions to verify the drill")
    exe = build()
    os.umask(0o077)
    with tempfile.TemporaryDirectory(prefix="shanraq-mtls-") as tmp:
        credentials(Path(tmp))
        exercise(exe, Path(tmp))
