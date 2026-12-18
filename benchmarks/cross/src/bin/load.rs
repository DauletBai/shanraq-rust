//! Separate closed-loop load client. Prepare request bytes before timing.
#![forbid(unsafe_code)]
use serde_json::{Value, json};
use std::{
    env,
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Barrier, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn connect(addr: SocketAddr) -> BufReader<TcpStream> {
    let timeout = Duration::from_secs(6);
    let conn = TcpStream::connect_timeout(&addr, timeout).unwrap();
    conn.set_read_timeout(Some(timeout)).unwrap();
    conn.set_write_timeout(Some(timeout)).unwrap();
    BufReader::with_capacity(2048, conn)
}

// Use the same end-of-message boundary for close and keep-alive. No retry on
// unexpected EOF. Limit both headers and body even for a broken test adapter.
fn read_fixed(reader: &mut BufReader<TcpStream>, data: &mut String) {
    let mut length = None;
    loop {
        let before = data.len();
        let n = reader
            .by_ref()
            .take((8192 - before) as u64)
            .read_line(data)
            .unwrap();
        assert!(n > 0 && data.ends_with("\r\n"), "incomplete response head");
        let line = &data[before..data.len() - 2];
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            assert!(!k.eq_ignore_ascii_case("transfer-encoding"));
            if k.eq_ignore_ascii_case("content-length") {
                assert!(length.is_none());
                length = Some(v.trim().parse::<usize>().unwrap());
            }
        }
    }
    let size = length.expect("fixed response required");
    assert!(size <= 1024);
    let mut body = [0; 1024];
    reader.read_exact(&mut body[..size]).unwrap();
    data.push_str(std::str::from_utf8(&body[..size]).unwrap());
    assert!(
        reader.buffer().is_empty(),
        "unexpected bytes after response"
    );
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let addr: SocketAddr = args[1].parse().unwrap();
    assert_eq!(addr.ip(), std::net::Ipv4Addr::LOCALHOST);
    let sustained = args[2] == "sustained";
    let payment = match args[2].as_str() {
        "json" => false,
        "payment" | "sustained" => true,
        _ => panic!(),
    };
    let clients: usize = args[3].parse().unwrap();
    let offset: usize = args[4].parse().unwrap();
    let count: usize = args[5].parse().unwrap();
    let mode = env::var("CROSS_MODE").unwrap_or_default();
    let sessions = matches!(mode.as_str(), "keep" | "close");
    let keep = mode == "keep";
    assert!(!sustained || keep);
    let payment_limit = if sustained { 65_536 } else { 1024 };
    let first = if sessions { 0 } else { offset };
    let total = offset.checked_add(count).unwrap();
    assert!(
        (1..=if sustained { 128 } else { 64 }).contains(&clients)
            && clients <= count
            && total <= if payment { payment_limit } else { 8192 }
    );
    assert!(!sessions || (offset.is_multiple_of(clients) && count.is_multiple_of(clients)));
    let connection = if keep { "keep-alive" } else { "close" };
    let sockets = AtomicUsize::new(0);
    let token = env::var("SHANRAQ_OPERATOR_TOKEN").unwrap();
    assert!(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()));
    let requests:Vec<_>=(first+1..=total).map(|id|{
 let wire=if payment{
 let data=json!({"id":format!("PAY-{id}"),"from":"BANK-A","to":"BANK-B","currency":"KZT","amount_minor":1}).to_string();
 format!("POST /v1/transfers HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {connection}\r\n\r\n{data}",data.len())
 }else{format!("GET /v1/receipts/{id} HTTP/1.1\r\nHost: {addr}\r\nConnection: {connection}\r\n\r\n")};
 (id,wire)
 }).collect();
    let ready = Barrier::new(clients);
    let start = OnceLock::new();
    let mut rows = thread::scope(|s| {
        let mut handles = vec![];
        for lane in 0..clients {
            let (requests, ready, start, sockets) = (&requests, &ready, &start, &sockets);
            handles.push(s.spawn(move || {
                let mut rows = Vec::with_capacity(requests.len().div_ceil(clients));
                let mut socket = None;
                for (id, wire) in requests.iter().skip(lane).step_by(clients) {
                    if *id == offset + lane + 1 {
                        // Every warm connection must finish warming before timing starts.
                        ready.wait();
                        start.get_or_init(Instant::now);
                    }
                    let mut data = String::with_capacity(1024);
                    let begin = Instant::now();
                    let conn = socket.get_or_insert_with(|| {
                        sockets.fetch_add(1, Ordering::Relaxed);
                        connect(addr)
                    });
                    conn.get_mut().write_all(wire.as_bytes()).unwrap();
                    if sessions {
                        read_fixed(conn, &mut data)
                    } else {
                        conn.read_to_string(&mut data).unwrap();
                    }
                    let end = Instant::now();
                    rows.push((*id, end, (end - begin).as_nanos(), data));
                    if !keep {
                        socket = None;
                    }
                }
                rows
            }));
        }
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    rows.sort_by_key(|r| r.0);
    let elapsed = rows.iter().map(|r| r.1).max().unwrap() - *start.get().unwrap();
    let mut sequences = vec![];
    for (id, _, _, raw) in &rows {
        let (head, body) = raw.split_once("\r\n\r\n").expect("missing HTTP response");
        assert_eq!(
            head.split_whitespace().nth(1),
            Some(if payment { "201" } else { "200" }),
            "{raw}"
        );
        let headers = head.to_ascii_lowercase();
        for pair in [
            "content-type: application/json",
            "cache-control: no-store",
            "x-content-type-options: nosniff",
        ] {
            assert!(headers.lines().any(|l| l == pair), "{head}");
        }
        let expected = if payment {
            let row: Value = serde_json::from_str(body).unwrap();
            let n = row["sequence"].as_u64().unwrap();
            assert!((1..=payment_limit as u64).contains(&n));
            sequences.push(n);
            // Match the stable wire order of the sandbox's typed response.
            json!({"currency":"KZT","from_after_minor":100000-n,"id":format!("PAY-{id}"),
                "replayed":false,"sequence":n,"to_after_minor":50000+n})
        } else {
            json!({"sequence":id,"amount_minor":id%100,"currency":"KZT"})
        };
        assert_eq!(body, expected.to_string());
    }
    if payment {
        let mut sorted = sequences.clone();
        sorted.sort_unstable();
        assert!(sorted.into_iter().eq((first + 1..=total).map(|n| n as u64)));
    }
    let mut result = json!({
        "elapsed_ns":elapsed.as_nanos(),
        "connections":sockets.load(Ordering::Relaxed),
        "samples_ns":rows.iter().filter(|r|r.0>offset).map(|r|r.2).collect::<Vec<_>>(),
        "sequences":sequences
    });
    if sustained {
        result["finished_ns"] = json!(
            rows.iter()
                .skip(offset)
                .map(|row| (row.1 - *start.get().unwrap()).as_nanos())
                .collect::<Vec<_>>()
        );
    }
    println!("{result}");
}
