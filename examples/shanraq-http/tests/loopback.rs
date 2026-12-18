use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    process::{Child, Command, Stdio},
    time::Duration,
};

const OP: &str = "abababababababababababababababababababababababababababababababab";
const READER: &str = "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd";
const AUDIT: &str = "1212121212121212121212121212121212121212121212121212121212121212";
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start() -> (Server, SocketAddr) {
    start_with(&[])
}

fn configured(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_shanraq-http"));
    cmd.args(args)
        .env_remove("SHANRAQ_HTTP_MAX_SESSIONS")
        .env("SHANRAQ_OPERATOR_TOKEN", OP)
        .env("SHANRAQ_READER_TOKEN", READER)
        .env("SHANRAQ_AUDITOR_TOKEN", AUDIT)
        .stdout(Stdio::piped());
    cmd
}

fn start_with(args: &[&str]) -> (Server, SocketAddr) {
    start_cmd(&mut configured(args))
}

fn start_cmd(cmd: &mut Command) -> (Server, SocketAddr) {
    let mut server = Server(cmd.spawn().unwrap());
    let mut address = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let addr: SocketAddr = address
        .trim()
        .strip_prefix("http://")
        .unwrap()
        .parse()
        .unwrap();
    assert!(addr.ip().is_loopback());
    (server, addr)
}

fn send(addr: SocketAddr, route: &str, extra: &str, body: &str) -> (u16, Value) {
    let token = match route {
        POST => OP,
        "GET /v1/balances" => READER,
        "GET /v1/audit" => AUDIT,
        _ => return request(addr, route, extra, body),
    };
    request(
        addr,
        route,
        &format!("Authorization: Bearer {token}\r\n{extra}"),
        body,
    )
}

fn request(addr: SocketAddr, route: &str, extra: &str, body: &str) -> (u16, Value) {
    let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(6)))
        .unwrap();
    let request = format!(
        "{route} HTTP/1.1\r\nHost: {addr}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    socket.read_to_string(&mut response).unwrap();
    let (head, data) = response.split_once("\r\n\r\n").unwrap();
    if head.starts_with("HTTP/1.1 401") {
        assert!(
            head.to_ascii_lowercase()
                .contains("www-authenticate: bearer")
        );
    }
    assert!(
        head.to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    (
        head.split_whitespace().nth(1).unwrap().parse().unwrap(),
        if head
            .to_ascii_lowercase()
            .contains("content-type: application/xml")
        {
            Value::String(data.into())
        } else {
            serde_json::from_str(data).unwrap()
        },
    )
}

const JSON: &str = "Content-Type: application/json\r\n";
const POST: &str = "POST /v1/transfers";
const FIRST: &str =
    r#"{"id":"PAY-001","from":"BANK-A","to":"BANK-B","currency":"KZT","amount_minor":25000}"#;

#[test]
fn settlement_retry_conflict_and_rejection() {
    let (_server, addr) = start();
    assert_eq!(
        send(addr, "GET /healthz", "", ""),
        (200, json!({"status":"ok","synthetic":true}))
    );
    let (status, mut receipt) = send(addr, POST, JSON, FIRST);
    assert_eq!(status, 201);
    assert_eq!(
        receipt,
        json!({"id":"PAY-001","sequence":1,"replayed":false,"currency":"KZT","from_after_minor":75000,"to_after_minor":75000})
    );
    receipt["replayed"] = json!(true);
    assert_eq!(send(addr, POST, JSON, FIRST), (200, receipt));
    assert_eq!(send(addr, POST, JSON, &FIRST.replace("25000", "1")).0, 409);
    let too_much = FIRST.replace("001", "002").replace("25000", "90000");
    assert_eq!(send(addr, POST, JSON, &too_much).0, 422);
    assert_eq!(
        send(addr, "GET /v1/balances", "", ""),
        (
            200,
            json!({"currency":"KZT","balances_minor":{"BANK-A":75000,"BANK-B":75000},"postings":1,"limit":1024})
        )
    );
}

#[test]
fn invalid_inputs_cannot_post() {
    let (_server, addr) = start();
    let before = send(addr, "GET /v1/balances", "", "");
    for invalid in ["-1", "0.1", "1e2", "18446744073709551616", "null"] {
        assert_eq!(
            send(addr, POST, JSON, &FIRST.replace("25000", invalid)).0,
            400
        );
    }
    assert_eq!(
        send(
            addr,
            POST,
            JSON,
            &FIRST.replace("25000", "25000,\"id\":\"other\"")
        )
        .0,
        400
    );
    assert_eq!(send(addr, POST, JSON, &FIRST.replace("KZT", "USD")).0, 422);
    assert_eq!(send(addr, POST, JSON, &"x".repeat(1025)).0, 413);
    assert_eq!(send(addr, POST, "", FIRST).0, 415);
    assert_eq!(
        send(addr, POST, "Origin: https://example.invalid\r\n", FIRST).0,
        403
    );
    assert_eq!(send(addr, "GET /v1/transfers", "", "").0, 405);
    assert_eq!(send(addr, "GET /v1/balances", "", ""), before);
}

#[test]
fn concurrent_clients_share_one_posting() {
    let (_server, addr) = start();
    std::thread::scope(|s| {
        let requests: Vec<_> = (0..8)
            .map(|_| s.spawn(|| send(addr, POST, JSON, FIRST)))
            .collect();
        let mut statuses: Vec<_> = requests.into_iter().map(|r| r.join().unwrap().0).collect();
        statuses.sort();
        assert_eq!(statuses, [200, 200, 200, 200, 200, 200, 200, 201]);
    });
    assert_eq!(send(addr, "GET /v1/balances", "", "").1["postings"], 1);
}

#[test]
fn protected_routes_and_audited_access() {
    let (_server, addr) = start();
    let balances = "GET /v1/balances";
    let audit = "GET /v1/audit";
    let auth = |token: &str| format!("Authorization: Bearer {token}\r\n");
    for path in [POST, balances, audit] {
        for value in [
            "".into(),
            auth(&"0".repeat(64)),
            auth(OP) + &auth(OP),
            "Authorization: Basic invalid\r\n".into(),
        ] {
            assert_eq!(request(addr, path, &value, "").0, 401);
        }
    }
    for (path, token) in [
        (POST, READER),
        (POST, AUDIT),
        (audit, OP),
        (audit, READER),
        (balances, AUDIT),
        (balances, OP),
    ] {
        assert_eq!(request(addr, path, &auth(token), "").0, 403);
    }
    let reverse = FIRST
        .replace("BANK-A", "TEMP")
        .replace("BANK-B", "BANK-A")
        .replace("TEMP", "BANK-B");
    assert_eq!(send(addr, POST, JSON, &reverse).0, 403);
    assert_eq!(send(addr, balances, "", "").1["postings"], 0);
    assert_eq!(send(addr, POST, JSON, FIRST).0, 201);
    assert_eq!(send(addr, POST, JSON, FIRST).0, 200);
    let (status, report) = send(addr, audit, "", "");
    assert_eq!(status, 200);
    let events = report["events"].as_array().unwrap();
    assert_eq!(events.len(), 23);
    assert_eq!(events[0]["decision"], "unauthenticated");
    assert_eq!(events[18]["decision"], "forbidden");
    assert_eq!(events[20]["decision"], "settled");
    assert_eq!(events[21]["decision"], "replayed");
    assert_eq!(events[22]["decision"], "exported");
    for secret in [OP, READER, AUDIT, "PAY-001", "BANK-A", "amount_minor"] {
        assert!(!report.to_string().contains(secret));
    }
}

#[test]
fn absent_and_duplicate_secrets_prevent_startup() {
    for reader in [None, Some(OP)] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_shanraq-http"));
        cmd.env_remove("SHANRAQ_READER_TOKEN")
            .env("SHANRAQ_OPERATOR_TOKEN", OP)
            .env("SHANRAQ_AUDITOR_TOKEN", AUDIT);
        if let Some(r) = reader {
            cmd.env("SHANRAQ_READER_TOKEN", r);
        }
        let output = cmd.output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&output.stderr).contains(OP));
    }
}

const ISO_ROUTE: &str = "POST /v1/iso20022";
const XML: &str = include_str!("../../../crates/shanraq-iso20022/fixtures/transfer.xml");

fn submit_xml(addr: SocketAddr, token: &str, body: &str) -> (u16, Value) {
    request(
        addr,
        ISO_ROUTE,
        &format!("Authorization: Bearer {token}\r\nContent-Type: application/xml\r\n"),
        body,
    )
}

#[test]
fn xml_transport_and_access_errors_cannot_post() {
    let (_server, addr) = start();
    assert_eq!(request(addr, ISO_ROUTE, "", "").0, 401);
    assert_eq!(submit_xml(addr, READER, XML).0, 403);
    assert_eq!(submit_xml(addr, OP, "<bad/>").0, 400);
    assert_eq!(submit_xml(addr, OP, &" ".repeat(8193)).0, 413);
    assert_eq!(
        request(
            addr,
            ISO_ROUTE,
            &format!("Authorization: Bearer {OP}\r\n{JSON}"),
            XML
        )
        .0,
        415
    );
    assert_eq!(request(addr, "GET /v1/iso20022", "", "").0, 405);
    assert_eq!(send(addr, "GET /v1/balances", "", "").1["postings"], 0);
}

#[test]
fn xml_and_json_share_one_posting_under_contention() {
    let (_server, addr) = start();
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        for i in 0..8 {
            let barrier = &start;
            scope.spawn(move || {
                barrier.wait();
                if i % 2 == 0 {
                    let (code, xml) = submit_xml(addr, OP, XML);
                    assert_eq!(code, 200);
                    assert!(xml.as_str().unwrap().contains("<TxSts>ACSC</TxSts>"));
                } else {
                    let (code, json) = send(addr, POST, JSON, FIRST);
                    assert!(matches!(code, 200 | 201));
                    assert_eq!(json["sequence"], 1);
                }
            });
        }
    });
    let (code, xml) = submit_xml(addr, OP, &XML.replace("250.00", "249.00"));
    assert_eq!(code, 200);
    assert!(xml.as_str().unwrap().contains("<TxSts>RJCT</TxSts>"));
    assert_eq!(
        send(addr, POST, JSON, &FIRST.replace("25000", "24900")).0,
        409
    );
    let view = send(addr, "GET /v1/balances", "", "").1;
    assert_eq!(view["postings"], 1);
    assert_eq!(
        view["balances_minor"],
        json!({"BANK-A":75000,"BANK-B":75000})
    );
}

#[test]
fn replicated_receipts_and_xml_references_survive_process_death() {
    let dir = std::env::temp_dir().join(format!("shanraq-unified-{}", std::process::id()));
    let path = dir.to_str().unwrap();
    let create = ["--create", path, "day-a"];
    let open = ["--open", path, "day-a"];
    let (server, addr) = start_with(&create);
    let denied = |args: &[&str]| {
        let mut child = configured(args).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        if !line.is_empty() {
            let _ = child.kill();
        }
        assert!(!child.wait().unwrap().success() && line.is_empty());
    };
    denied(&create);
    denied(&open);
    let receipt = |a, token: &str, n| {
        request(
            a,
            &format!("GET /v1/receipts/{n}"),
            &format!("Authorization: Bearer {token}\r\n"),
            "",
        )
    };
    assert_eq!(receipt(addr, READER, 1).0, 404);
    assert_eq!(submit_xml(addr, READER, XML).0, 403);
    assert_eq!(
        send(addr, POST, JSON, &FIRST.replace("25000", "100001")).0,
        422
    );
    assert_eq!(send(addr, POST, JSON, FIRST).0, 201);
    assert_eq!(receipt(addr, OP, 1).0, 403);
    let original = receipt(addr, READER, 1);
    assert_eq!(original.0, 200);
    assert_eq!(original.1["from_after_minor"], 75000);
    drop(server);
    let (server, addr) = start_with(&open);
    assert_eq!(send(addr, POST, JSON, FIRST).0, 200);
    assert!(
        submit_xml(addr, OP, XML)
            .1
            .as_str()
            .unwrap()
            .contains("ACSC")
    );
    let second = XML
        .replace("MSG-001", "MSG-002")
        .replace("PAY-001", "PAY-002");
    assert!(
        submit_xml(addr, OP, &second)
            .1
            .as_str()
            .unwrap()
            .contains("ACSC")
    );
    drop(server);
    denied(&["--open", path, "wrong-day"]);
    let (server, addr) = start_with(&open);
    let size = || dir.join("voter-0.journal").metadata().unwrap().len();
    let before = size();
    assert_eq!(receipt(addr, READER, 1), original);
    assert_eq!(receipt(addr, READER, 2).1["id"], "PAY-002");
    assert_eq!(receipt(addr, READER, 3).0, 404);
    for changed in [
        XML.replace("MSG-001", "MSG-003"),
        XML.replace("E2E-001", "changed"),
        XML.replace("PAY-001", "PAY-003"),
    ] {
        assert!(
            submit_xml(addr, OP, &changed)
                .1
                .as_str()
                .unwrap()
                .contains("AM05")
        );
    }
    assert_eq!(send(addr, POST, JSON, &FIRST.replace("25000", "2")).0, 409);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                assert!(
                    submit_xml(addr, OP, XML)
                        .1
                        .as_str()
                        .unwrap()
                        .contains("ACSC")
                )
            });
            s.spawn(|| assert_eq!(send(addr, POST, JSON, &FIRST.replace("001", "002")).0, 200));
        }
    });
    assert_eq!(size(), before);
    let balances = send(addr, "GET /v1/balances", "", "").1;
    assert_eq!(balances["postings"], 2);
    assert_eq!(balances["balances_minor"]["BANK-A"], 50000);
    drop(server);
    std::fs::remove_file(dir.join("voter-2.journal")).unwrap();
    denied(&open);
    assert!(!dir.join("voter-2.journal").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn interrupted_burst_recovers_every_ack_and_retries_uncertain_ids() {
    interrupted_burst(16, false);
}

#[test]
fn full_session_burst_recovers_after_interruption() {
    interrupted_burst(64, true);
}

#[test]
fn explicit_burst_limit_recovers_after_interruption() {
    interrupted_burst(128, true);
}

#[test]
fn rejects_invalid_session_limits() {
    for (keep, limit) in [("0", "128"), ("1", "129"), ("1", "0")] {
        let result = configured(&[])
            .env("SHANRAQ_HTTP_KEEP_ALIVE", keep)
            .env("SHANRAQ_HTTP_MAX_SESSIONS", limit)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("SHANRAQ_HTTP_MAX_SESSIONS"));
    }
}

fn interrupted_burst(count: usize, sessions: bool) {
    let dir = std::env::temp_dir().join(format!("shanraq-burst-{count}-{}", std::process::id()));
    let path = dir.to_str().unwrap();
    let mut cmd = configured(&["--create", path, "burst"]);
    cmd.env("SHANRAQ_HTTP_KEEP_ALIVE", if sessions { "1" } else { "0" });
    if count == 128 {
        cmd.env("SHANRAQ_HTTP_MAX_SESSIONS", "128");
    }
    let (server, addr) = start_cmd(&mut cmd);
    let payment = |i: usize| {
        FIRST
            .replace("PAY-001", &format!("PAY-{i}"))
            .replace("25000", "1")
    };
    // Submit all requests before reading a single response. The other
    // requests may be absent, partly accepted, or committed on restart.
    let mut sockets = Vec::new();
    for i in 1..=count {
        let mut socket = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        let body = payment(i);
        write!(socket,"{POST} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {OP}\r\n{JSON}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        sockets.push(socket);
    }
    let mut response = String::new();
    sockets[0].read_to_string(&mut response).unwrap();
    drop(server);
    drop(sockets);
    assert!(response.starts_with("HTTP/1.1 201"));
    let ack: Value = serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(ack["id"], "PAY-1");
    let (server, addr) = start_with(&["--open", path, "burst"]);
    let mut seen = std::collections::BTreeSet::new();
    for i in 1..=count {
        let xml = XML
            .replace("-001", &format!("-{i}"))
            .replace("250.00", "0.01");
        let (code, report) = submit_xml(addr, OP, &xml);
        assert_eq!(code, 200);
        assert!(report.as_str().unwrap().contains("<TxSts>ACSC</TxSts>"));
        let (code, receipt) = send(addr, POST, JSON, &payment(i));
        assert_eq!(code, 200);
        assert_eq!(receipt["replayed"], true);
        if i == 1 {
            assert_eq!(receipt["sequence"], ack["sequence"]);
        }
        let sequence = receipt["sequence"].as_u64().unwrap();
        assert!(seen.insert(sequence));
        assert_eq!(receipt["from_after_minor"], 100000 - sequence);
        assert_eq!(receipt["to_after_minor"], 50000 + sequence);
    }
    assert!(seen.into_iter().eq(1..=count as u64));
    let balances = send(addr, "GET /v1/balances", "", "").1;
    assert_eq!(balances["postings"], count);
    assert_eq!(
        balances["balances_minor"],
        json!({"BANK-A":100000-count,"BANK-B":50000+count})
    );
    drop(server);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn anchored_http_restart_checks_file_before_voting_and_recovers_tail() {
    let dir = std::env::temp_dir().join(format!("shanraq-http-snapshot-{}", std::process::id()));
    let path = dir.to_str().unwrap();
    let image = dir.join("prefix.img");
    let file = image.to_str().unwrap();
    let export = ["--snapshot", path, "day", file];
    let (server, addr) = start_with(&["--create", path, "day"]);
    assert_eq!(send(addr, POST, JSON, FIRST).0, 201);
    assert!(
        submit_xml(addr, OP, XML)
            .1
            .as_str()
            .unwrap()
            .contains("ACSC")
    );
    assert!(!configured(&export).output().unwrap().status.success());
    drop(server);
    let out = configured(&export).output().unwrap();
    assert!(out.status.success());
    let anchor = String::from_utf8(out.stdout).unwrap();
    let (slots, hash) = anchor.trim().split_once(' ').unwrap();
    assert_eq!(slots, "2"); // one posting and an XML binding
    let original = std::fs::read(&image).unwrap();
    assert!(!configured(&export).output().unwrap().status.success());
    assert_eq!(std::fs::read(&image).unwrap(), original);
    let (server, addr) = start_with(&["--open", path, "day"]);
    let second = FIRST.replace("001", "002");
    assert_eq!(send(addr, POST, JSON, &second).0, 201);
    drop(server);
    let sizes = || {
        (0..3)
            .map(|i| {
                dir.join(format!("voter-{i}.journal"))
                    .metadata()
                    .unwrap()
                    .len()
            })
            .collect::<Vec<_>>()
    };
    let before = sizes();
    let reject = |slots: &str, hash: &str| {
        let mut server = Server(
            configured(&["--restore", path, "day", file, slots, hash])
                .spawn()
                .unwrap(),
        );
        let mut line = String::new();
        BufReader::new(server.0.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert!(line.is_empty() && !server.0.wait().unwrap().success());
        assert_eq!(before, sizes());
    };
    reject("1", hash);
    reject(slots, "0");
    reject(slots, &"0".repeat(64));
    std::fs::write(&image, &original[..original.len() - 1]).unwrap();
    reject(slots, hash);
    let mut damaged = original.clone();
    damaged[48] ^= 1;
    std::fs::write(&image, damaged).unwrap();
    reject(slots, hash);
    std::fs::write(&image, original).unwrap();
    let (server, addr) = start_with(&["--restore", path, "day", file, slots, hash]);
    assert_eq!(send(addr, POST, JSON, FIRST).1["sequence"], 1);
    assert_eq!(send(addr, POST, JSON, &second).1["sequence"], 2);
    assert!(
        submit_xml(addr, OP, &XML.replace("MSG-001", "MSG-002"))
            .1
            .as_str()
            .unwrap()
            .contains("AM05")
    );
    assert_eq!(send(addr, "GET /v1/balances", "", "").1["postings"], 2);
    drop(server);
    for (a, b) in before.iter().zip(sizes()) {
        assert_eq!(b - a, 2 * 286);
    }
    let (server, addr) = start_with(&["--full-replay", path, "day"]);
    assert_eq!(send(addr, POST, JSON, &second).1["sequence"], 2);
    drop(server);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_frames_split_headers_and_bodies_before_posting() {
    let mut cmd = configured(&[]);
    cmd.env("SHANRAQ_HTTP_ENGINE", "native");
    let mut server = Server(cmd.spawn().unwrap());
    let mut address = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let addr: SocketAddr = address
        .trim()
        .strip_prefix("http://")
        .unwrap()
        .parse()
        .unwrap();
    let exchange = |chunks: &[&str]| {
        let mut conn = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        for c in chunks {
            conn.write_all(c.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = conn.shutdown(std::net::Shutdown::Write);
        let mut raw = String::new();
        conn.read_to_string(&mut raw).unwrap();
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        assert!(head.contains("\r\nconnection: close\r\n"));
        assert!(head.contains(&format!("\r\ncontent-length: {}\r\n", body.len())));
        head.split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u16>()
            .unwrap()
    };
    let large = " ".repeat(8193);
    assert_eq!(submit_xml(addr, READER, &large).0, 403);
    assert_eq!(submit_xml(addr, OP, &large).0, 413);
    let events = send(addr, "GET /v1/audit", "", "").1;
    assert_eq!(events["events"][0]["decision"], "forbidden");
    assert_eq!(events["events"].as_array().unwrap().len(), 3);
    let head = format!(
        "{POST} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {OP}\r\n{JSON}Content-Length: {}\r\n",
        FIRST.len()
    );
    assert_eq!(
        exchange(&[&format!(
            "{head}Content-Length: {}\r\n\r\n{FIRST}",
            FIRST.len()
        )]),
        400
    );
    assert_eq!(exchange(&[&format!("{head}\r\n{}", &FIRST[..12])]), 400);
    assert_eq!(send(addr, "GET /v1/balances", "", "").1["postings"], 0);
    assert_eq!(
        exchange(&[&head, "\r", "\n", &FIRST[..12], &FIRST[12..]]),
        201
    );
    assert_eq!(send(addr, POST, JSON, FIRST).0, 200);
    assert_eq!(send(addr, "GET /v1/balances", "", "").1["postings"], 1);
}

fn persistent(engine: &str) -> (Server, SocketAddr, BufReader<TcpStream>) {
    let (server, addr) = start_cmd(
        configured(&[])
            .env("SHANRAQ_HTTP_ENGINE", engine)
            .env("SHANRAQ_HTTP_KEEP_ALIVE", "1"),
    );
    let conn = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    (server, addr, BufReader::new(conn))
}

fn read_reply(socket: &mut BufReader<TcpStream>, status: u16) -> Value {
    let mut line = String::new();
    socket.read_line(&mut line).unwrap();
    assert!(line.starts_with(&format!("HTTP/1.1 {status} ")), "{line}");
    let mut size = None;
    loop {
        line.clear();
        assert!(socket.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            assert!(size.is_none());
            size = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    let mut body = vec![0; size.unwrap()];
    socket.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn keep_alive_rechecks_grants_and_orders_retries() {
    for engine in ["native", "hyper"] {
        let (_server, addr, mut socket) = persistent(engine);
        let pay = format!(
            "{POST} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {OP}\r\n{JSON}Content-Length: {}\r\n\r\n{FIRST}",
            FIRST.len()
        );
        let denied = format!("GET /v1/balances HTTP/1.1\r\nHost: {addr}\r\n\r\n");
        let reader = format!(
            "GET /v1/balances HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {READER}\r\nConnection: close\r\n\r\n"
        );
        // A body and part of the next head can be read in one syscall.
        write!(socket.get_mut(), "{pay}{}", &denied[..9]).unwrap();
        assert_eq!(read_reply(&mut socket, 201)["sequence"], 1);
        write!(socket.get_mut(), "{}{pay}{reader}", &denied[9..]).unwrap();
        read_reply(&mut socket, 401);
        assert_eq!(read_reply(&mut socket, 200)["replayed"], true);
        assert_eq!(read_reply(&mut socket, 200)["postings"], 1);
        assert!(socket.fill_buf().unwrap().is_empty());
    }
}

#[test]
fn native_close_token_and_bad_frames_stop_dispatch() {
    for (extra, status) in [
        ("Connection: keep-alive\r\nConnection: foo, ClOsE\r\n", 200),
        ("Content-Length: 0\r\nContent-Length: 0\r\n", 400),
        ("Content-Length: 0\r\nTransfer-Encoding: chunked\r\n", 400),
    ] {
        let (_server, addr, mut socket) = persistent("native");
        let pay = format!(
            "{POST} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {OP}\r\n{JSON}Content-Length: {}\r\n\r\n{FIRST}",
            FIRST.len()
        );
        write!(
            socket.get_mut(),
            "GET /healthz HTTP/1.1\r\nHost: {addr}\r\n{extra}\r\n{pay}"
        )
        .unwrap();
        read_reply(&mut socket, status);
        assert!(socket.fill_buf().unwrap().is_empty());
        assert_eq!(send(addr, "GET /v1/balances", "", "").1["postings"], 0);
    }
}

#[test]
fn keep_alive_idle_sockets_expire() {
    let (_native, _, mut n) = persistent("native");
    let (_hyper, _, mut h) = persistent("hyper");
    for socket in [&mut n, &mut h] {
        assert!(socket.fill_buf().unwrap().is_empty());
    }
}

#[test]
fn native_head_does_not_leak_a_body_into_the_next_response() {
    let (_server, addr, mut socket) = persistent("native");
    write!(socket.get_mut(),
        "HEAD /healthz HTTP/1.1\r\nHost: {addr}\r\n\r\nGET /healthz HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    ).unwrap();
    let mut first = String::new();
    socket.read_line(&mut first).unwrap();
    // The application permits GET only, even though the transport understands HEAD.
    assert!(first.starts_with("HTTP/1.1 405 "));
    let mut length = None;
    loop {
        let mut line = String::new();
        assert!(socket.read_line(&mut line).unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length: ") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    assert!(length.is_some_and(|n| n > 0));
    assert_eq!(read_reply(&mut socket, 200)["status"], "ok");
    assert!(socket.fill_buf().unwrap().is_empty());
}

#[test]
fn native_pipelined_burst_preserves_order_across_buffer_boundaries() {
    let (_server, addr, mut socket) = persistent("native");
    let health = format!("GET /healthz HTTP/1.1\r\nHost: {addr}\r\n\r\n");
    let denied = format!("GET /v1/balances HTTP/1.1\r\nHost: {addr}\r\n\r\n");
    let mut burst = String::new();
    for _ in 0..96 {
        burst.push_str(&health);
        burst.push_str(&denied);
    }
    assert!(burst.len() > 8192);
    let last = format!(
        "GET /healthz HTTP/1.1\r\nHost: {addr}\r\nX-Padding: {}\r\nConnection: close\r\n\r\n",
        "x".repeat(8000)
    );
    burst.push_str(&last[..32]);
    socket.get_mut().write_all(burst.as_bytes()).unwrap();
    for _ in 0..96 {
        assert_eq!(read_reply(&mut socket, 200)["status"], "ok");
        read_reply(&mut socket, 401);
    }
    socket.get_mut().write_all(&last.as_bytes()[32..]).unwrap();
    assert_eq!(read_reply(&mut socket, 200)["status"], "ok");
    assert!(socket.fill_buf().unwrap().is_empty());
}
