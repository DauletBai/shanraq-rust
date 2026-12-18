//! Separate closed-loop load client. Prepare request bytes before timing.
#![forbid(unsafe_code)]
use serde_json::{Value, json};
use std::{
    env,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{Barrier, OnceLock},
    thread,
    time::{Duration, Instant},
};

fn main() {
    let args: Vec<_> = env::args().collect();
    let addr: SocketAddr = args[1].parse().unwrap();
    assert_eq!(addr.ip(), std::net::Ipv4Addr::LOCALHOST);
    let payment = match args[2].as_str() {
        "json" => false,
        "payment" => true,
        _ => panic!(),
    };
    let clients: usize = args[3].parse().unwrap();
    let offset: usize = args[4].parse().unwrap();
    let count: usize = args[5].parse().unwrap();
    assert!(
        (1..=16).contains(&clients) && clients <= count && count <= 1024 && offset <= 1024 - count
    );
    let token = env::var("SHANRAQ_OPERATOR_TOKEN").unwrap();
    assert!(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()));
    let requests:Vec<_>=(offset+1..=offset+count).map(|id|{
 let wire=if payment{
 let data=json!({"id":format!("PAY-{id}"),"from":"BANK-A","to":"BANK-B","currency":"KZT","amount_minor":1}).to_string();
 format!("POST /v1/transfers HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",data.len())
 }else{format!("GET /v1/receipts/{id} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")};
 (id,wire)
 }).collect();
    let ready = Barrier::new(clients);
    let start = OnceLock::new();
    let mut rows = thread::scope(|s| {
        let mut handles = vec![];
        for lane in 0..clients {
            let (requests, ready, start) = (&requests, &ready, &start);
            handles.push(s.spawn(move || {
                let mut rows = Vec::with_capacity(count.div_ceil(clients));
                ready.wait();
                start.get_or_init(Instant::now);
                for (id, wire) in requests.iter().skip(lane).step_by(clients) {
                    let mut data = String::with_capacity(1024);
                    let timeout = Duration::from_secs(6);
                    let begin = Instant::now();
                    let mut conn = TcpStream::connect_timeout(&addr, timeout).unwrap();
                    conn.set_read_timeout(Some(timeout)).unwrap();
                    conn.set_write_timeout(Some(timeout)).unwrap();
                    conn.write_all(wire.as_bytes()).unwrap();
                    conn.read_to_string(&mut data).unwrap();
                    let end = Instant::now();
                    rows.push((*id, end, (end - begin).as_nanos(), data));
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
            assert!((1..=1024).contains(&n));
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
        assert!(
            sorted
                .into_iter()
                .eq((offset + 1..=offset + count).map(|n| n as u64))
        );
    }
    println!(
        "{}",
        json!({"elapsed_ns":elapsed.as_nanos(),"samples_ns":rows.iter().map(|r|r.2).collect::<Vec<_>>(),"sequences":sequences})
    );
}
