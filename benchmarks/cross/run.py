"""Matched HTTP and payment adapters. Launch only disposable loopback services."""
import argparse
import datetime
import hashlib
import http.client
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent))
from engine import Sandbox, power, require, source, timings

ADAPTERS = ['shanraq', 'hyper', 'axum', 'laravel', 'actix']


def fingerprint():
    digest = hashlib.sha256(bytes.fromhex(source()))
    digest.update((HERE.parent/'distributed.py').read_bytes())
    for path in sorted([HERE / 'Cargo.toml', HERE / 'Cargo.lock', Path(__file__), *HERE.glob('src/**/*.rs')]):
        digest.update(path.read_bytes())
    return digest.hexdigest()


def build():
    args = ['cargo', 'build', '--locked', '--offline', '--release', '--bins', '-j2', '--message-format=json']
    records = subprocess.check_output(args, cwd=HERE, text=True)
    bins = {e['target']['name']: e['executable'] for e in map(json.loads, records.splitlines())
            if e.get('executable')}
    return {'shanraq-http': bins['shanraq-cross'], 'load': bins['load']}


def post(api, expected, role, amount=1):
    body = json.dumps(dict(id="PAY-1", currency="KZT", amount_minor=amount, to="BANK-B",
                           **{"from": "BANK-A"})) if amount else '{}'
    conn = http.client.HTTPConnection(api.addr, timeout=5)
    headers = {"Content-Type": "application/json", "Connection": "close"}
    if role:
        headers["Authorization"] = "Bearer " + api.env[f"SHANRAQ_{role}_TOKEN"]
    try:
        conn.request("POST", "/v1/transfers", body, headers)
        reply = conn.getresponse()
        data = json.load(reply)
        require(reply.status == expected, f"{reply.status} != {expected}: {data}")
        return data
    finally:
        conn.close()


def load(api, profile, clients, offset, count):
    return json.loads(subprocess.check_output([api.binaries['load'], api.addr, profile, str(clients),
                                              str(offset), str(count)], cwd=api.folder,
                                             env=api.env, timeout=60))


def sample(bins, name, case, probe=False):
    profile = case['profile']
    mode = case.get("mode", "")
    pay = profile == 'payment'
    warm, count, clients = case['warmup'], case['count'], case['clients']
    with tempfile.TemporaryDirectory(prefix="cross-") as temp:
        api = Sandbox(bins, Path(temp))
        api.env.update(CROSS_ADAPTER=name, CROSS_PROFILE=profile, CROSS_MODE=mode,
                       CROSS_BURST="128" if clients == 128 else "")
        try:
            startup = api.start("--create" if pay else None)
            if probe:
                if pay:
                    responses = [post(api, 401, None), post(api, 403, "READER"),
                                 post(api, 400, "OPERATOR", 0), post(api, 201, "OPERATOR"),
                                 post(api, 200, "OPERATOR"), post(api, 409, "OPERATOR", 2)]
                    api.balances(1)
                    require(responses[4]['replayed'] and responses[4]['sequence']==1, "bad replay")
                else:
                    responses = [api.call("receipts/42"),api.call("receipts/invalid",400)]
                return responses
            prefix = load(api, profile, clients, 0, warm)['sequences'] if warm and not mode else []
            data = load(api, profile, clients, warm, count)
            result = timings(data, count)
            if mode:
                expected = clients if mode == "keep" else warm + count
                require(data["connections"] == expected, "connection count mismatch")
                result["connections"] = data["connections"]
            peak = api.stop()
            result.update(startup_ns=startup, peak_rss_bytes=peak, errors=0)
            if pay:
                # Validate three original journals before a higher ballot can repair them.
                from distributed import verify_journals
                total = warm + count
                verify_journals(api.folder / 'voters', total, 1)
                # Verification is outside timing. Use one reader socket even
                # for the close control to avoid thousands of TIME_WAIT ports.
                if mode:
                    api.env["CROSS_MODE"] = "keep"
                api.start("--open")
                api.balances(total)
                reader = http.client.HTTPConnection(api.addr, timeout=6) if mode else None
                try:
                    for i, seq in enumerate(prefix+data['sequences'], 1):
                        if reader is None:
                            row = api.call(f"receipts/{seq}")
                        else:
                            reader.request("GET", f"/v1/receipts/{seq}", headers={
                                "Authorization": "Bearer " + api.env["SHANRAQ_READER_TOKEN"]})
                            response = reader.getresponse()
                            require(response.status == 200 and not response.will_close, "reader connection closed")
                            row = json.load(response)
                        require(row["id"] == f"PAY-{i}" and row["sequence"] == seq and
                                row["from_after_minor"] == 100000-seq and row["to_after_minor"] == 50000+seq,
                                "wrong recovered receipt")
                finally:
                    if reader:
                        reader.close()
                retry = post(api,200,"OPERATOR")
                require(retry['replayed'] and retry['sequence']==(prefix+data['sequences'])[0], "bad retry")
                post(api,409,"OPERATOR",2)
                api.balances(total)
                result['checked_receipts'] = total
            return result
        finally:
            api.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--require-ac", action="store_true")
    parser.add_argument("--native", action="store_true", help="Include the experimental transport and rotate six positions")
    parser.add_argument("--reverse", action="store_true", help="Mirror the adapter rotation for a repeat series")
    parser.add_argument("--sessions", action="store_true", help="Compare persistent HTTP and fresh connections with all six adapters")
    parser.add_argument("--burst", action="store_true", help="Include 128 persistent clients in the session suite")
    args = parser.parse_args()
    if args.burst:
        args.sessions = True
    if args.sessions:
        args.native = True
    adapters = ADAPTERS + (["native"] if args.native else [])
    if args.reverse:
        adapters = adapters[::-1]
    rev = fingerprint()
    bins = build()
    rounds = 1 if args.smoke else len(adapters)
    report = dict(schema=1, suite="cross-http", rounds=rounds, smoke=args.smoke, source_sha256=rev,
                  cpu=platform.machine(), system=platform.platform(), power=[], cases=[],
                  started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  rustc=subprocess.check_output(['rustc','-V'],text=True).strip(),
                  transport="loopback HTTP/1.1, one request per TCP connection, 1 HTTP worker",
                  latency="connect to EOF, closed loop, nearest rank, ns in request ID order",
                  storage="three local voter journals, grouped writes, synthetic KZT")
    if args.native:
        report.update(suite="cross-http-native", adapters=adapters)
    if args.sessions:
        report.update(suite="cross-http-sessions", burst=args.burst,
                      transport="loopback HTTP/1.1, one HTTP worker, serial requests per lane",
                      latency="send through fixed-length response, including connect when needed, nearest rank, ns in request ID order")
    locked = tomllib.loads((HERE / 'Cargo.lock').read_text())['package']
    report['versions'] = {p['name']:p['version'] for p in locked if p['name'] in
                          ('shanraq-http','axum','actix-web','hyper','laravel-rust','tokio')}
    if sys.platform=='darwin':
        report['cpu']=subprocess.check_output(['sysctl','-n','machdep.cpu.brand_string'],text=True).strip()

    def supply():
        state = power()
        if args.require_ac:
            require("'AC Power'" in state and "lowpowermode=0" in state, "AC power required")
        report['power'].append(state)
    supply()
    for profile in ('json','payment'):
        control = None
        for name in adapters:
            print("Checking", profile, name, file=sys.stderr)
            value = sample(bins,name,dict(profile=profile, clients=1, warmup=0, count=1, mode="keep" if args.sessions else ""),True)
            if control is None:
                control = value
            require(value == control, f"mismatched responses: {name}")
    report['preflight'] = True
    groups = []
    lanes = [("keep", 1), ("keep", 16), ("close", 16), ("keep", 64)] if args.sessions else [("", 1), ("", 16)]
    if args.burst:
        lanes.append(("keep", 128))
    for profile in ("json", "payment"):
        for mode, clients in lanes:
            count = 512 if profile == "json" else 128
            if args.sessions:
                count = {1: 1024, 16: 512, 64: 4096, 128: 4096}[clients] if profile == "json" else {1: 128, 16: 128, 64: 256, 128: 896}[clients]
            if args.smoke:
                count = max(16, 2*clients) if args.sessions else 16
            for warm in (0, 16 if args.smoke and not args.sessions else max(64, clients)):
                group = [dict(profile=profile, clients=clients, warmup=warm, count=count,
                              adapter=name, runs=[]) for name in adapters]
                if mode:
                    for case in group:
                        case["mode"] = mode
                groups.append(group)
                report["cases"].extend(group)
    for r in range(rounds):
        for group in (groups if r%2==0 else reversed(groups)):
            supply()
            for position,case in enumerate(group[r:]+group[:r]):
                run = sample(bins,case['adapter'],case)
                run['position']=position
                case['runs'].append(run)
            supply()
        print(f"Verified round {r+1}/{rounds}", file=sys.stderr)
    require(fingerprint()==rev, "benchmark code changed")
    print(json.dumps(report,separators=(',',':'),allow_nan=False))

if __name__ == '__main__':
    main()
