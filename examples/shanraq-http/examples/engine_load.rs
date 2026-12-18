//! Closed-loop client for benchmarks/engine.py. Restricted to a local sandbox.
use serde_json::{Value, json};
use std::{
    env,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{Barrier, OnceLock},
    thread,
    time::{Duration, Instant},
};

const XML: &str = include_str!("../../../crates/shanraq-iso20022/fixtures/transfer.xml");

struct Request {
    number: usize,
    wire: String,
    xml: bool,
}

fn request(addr: SocketAddr, token: &str, number: usize, xml: bool) -> Request {
    let (route, kind, body) = if xml {
        (
            "iso20022",
            "xml",
            XML.replace("-001", &format!("-{number}"))
                .replace("250.00", "0.01"),
        )
    } else {
        (
            "transfers",
            "json",
            json!({
                "id":format!("PAY-{number}"), "from":"BANK-A", "to":"BANK-B",
                "currency":"KZT", "amount_minor":1
            })
            .to_string(),
        )
    };
    let wire = format!(
        "POST /v1/{route} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/{kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    Request { number, wire, xml }
}

fn send(addr: SocketAddr, req: &Request, replay: bool) -> (u128, Instant, Option<u64>) {
    let timeout = Duration::from_secs(6);
    let mut data = String::with_capacity(1536);
    let start = Instant::now();
    let mut socket = TcpStream::connect_timeout(&addr, timeout).unwrap();
    socket.set_read_timeout(Some(timeout)).unwrap();
    socket.set_write_timeout(Some(timeout)).unwrap();
    socket.write_all(req.wire.as_bytes()).unwrap();
    socket.read_to_string(&mut data).unwrap();
    let end = Instant::now();
    let (header, body) = data.split_once("\r\n\r\n").unwrap();
    let expected = if req.xml || replay { "200" } else { "201" };
    assert_eq!(header.split_whitespace().nth(1), Some(expected), "{body}");
    let id = req.number;
    let seq = if req.xml {
        assert!(body.contains("<TxSts>ACSC</TxSts>"), "{body}");
        assert!(body.contains(&format!("<OrgnlTxId>PAY-{id}</OrgnlTxId>")));
        assert!(body.contains(&format!("<OrgnlMsgId>MSG-{id}</OrgnlMsgId>")));
        None
    } else {
        let row: Value = serde_json::from_str(body).unwrap();
        assert_eq!(row["id"], format!("PAY-{id}"));
        assert_eq!(row["replayed"], replay);
        let n = row["sequence"].as_u64().unwrap();
        assert!((1..=1024).contains(&n));
        assert_eq!(row["from_after_minor"], 100_000 - n);
        assert_eq!(row["to_after_minor"], 50_000 + n);
        Some(n)
    };
    ((end - start).as_nanos(), end, seq)
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let addr: SocketAddr = args[1].parse().unwrap();
    assert_eq!(addr.ip(), std::net::Ipv4Addr::LOCALHOST);
    let clients: usize = args[2].parse().unwrap();
    let offset: usize = args[3].parse().unwrap();
    let count: usize = args[4].parse().unwrap();
    let replay = match args[5].as_str() {
        "post" => false,
        "retry" => true,
        _ => panic!("unknown workload"),
    };
    assert!(
        (1..=16).contains(&clients) && clients <= count && count <= 1024 && offset <= 1024 - count
    );
    let token = env::var("SHANRAQ_OPERATOR_TOKEN").unwrap();
    assert!(token.len() == 64 && token.bytes().all(|x| x.is_ascii_hexdigit()));
    // Each successive pair is one XML and one JSON. Switch formats on replay.
    let requests: Vec<_> = (offset + 1..=offset + count)
        .map(|id| request(addr, &token, id, id.is_multiple_of(2) != replay))
        .collect();
    let ready = Barrier::new(clients);
    let start = OnceLock::new();
    let mut results = thread::scope(|s| {
        let mut handles = Vec::new();
        for worker in 0..clients {
            let (requests, ready, start) = (&requests, &ready, &start);
            handles.push(s.spawn(move || {
                let mut rows = Vec::with_capacity(count.div_ceil(clients));
                ready.wait();
                start.get_or_init(Instant::now);
                for req in requests.iter().skip(worker).step_by(clients) {
                    rows.push((req.number, send(addr, req, replay)));
                }
                rows
            }));
        }
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    results.sort_unstable_by_key(|r| r.0);
    let end = results.iter().map(|(_, r)| r.1).max().unwrap();
    println!(
        "{}",
        json!({
            "elapsed_ns":(end-*start.get().unwrap()).as_nanos(),
            "samples_ns":results.iter().map(|(_,r)|r.0).collect::<Vec<_>>(),
            "sequences":results.iter().map(|(_,r)|r.2).collect::<Vec<_>>()
        })
    );
}
