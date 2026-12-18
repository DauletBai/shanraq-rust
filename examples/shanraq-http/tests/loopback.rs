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
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_shanraq-http"))
            .env("SHANRAQ_OPERATOR_TOKEN", OP)
            .env("SHANRAQ_READER_TOKEN", READER)
            .env("SHANRAQ_AUDITOR_TOKEN", AUDIT)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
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
