//! Optional HTTP/1.1 transport for the loopback sandbox. One fixed-length
//! request, one response, then close. No proxy forwarding or protocol upgrades.
use crate::api::{Reply, Route, failure};
use http_body_util::{BodyExt, Full};
use hyper::{Request, StatusCode, body::Bytes, header};
use std::{
    io::{self, Cursor, IoSlice, Write},
    time::SystemTime,
};
use tokio::{io::AsyncReadExt, net::TcpStream};

const HEAD: usize = 8192;
const BODY: usize = shanraq_iso20022::MAX_XML;
const BAD: StatusCode = StatusCode::BAD_REQUEST;

/// Return this storage to the listener only after the connection task ends.
/// Each active task owns its own storage. No shared lock or unbounded cache.
pub struct Buffer(Vec<u8>);

impl Default for Buffer {
    fn default() -> Self {
        Self(vec![0; HEAD + BODY])
    }
}

impl Buffer {
    /// Scrub credentials and payloads before reusing a buffer, including on timeout.
    pub fn clear(&mut self) {
        self.0.fill(0);
    }
}

struct Parsed<'a, 'b> {
    method: &'b str,
    path: &'b str,
    headers: &'a [httparse::Header<'b>],
    length: usize,
}

fn parse<'a, 'b>(
    head: &'b [u8],
    fields: &'a mut [httparse::Header<'b>],
) -> Result<Parsed<'a, 'b>, StatusCode> {
    if head.starts_with(b"\r\n")
        || head.iter().enumerate().any(|(i, &b)| match b {
            b'\n' => i == 0 || head[i - 1] != b'\r',
            b'\r' => head.get(i + 1) != Some(&b'\n'),
            _ => false,
        })
    {
        return Err(BAD);
    }
    let mut raw = httparse::Request::new(fields);
    match raw.parse(head) {
        Ok(httparse::Status::Complete(n)) if n == head.len() => {}
        Err(httparse::Error::TooManyHeaders) => {
            return Err(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
        }
        _ => return Err(BAD),
    }
    let method = raw.method.ok_or(BAD)?;
    let path = raw.path.ok_or(BAD)?;
    if raw.version != Some(1) || !path.starts_with('/') || path.contains('#') {
        return Err(BAD);
    }
    let mut length = None;
    let mut host = false;
    for field in raw.headers.iter() {
        let name = field.name;
        if name.eq_ignore_ascii_case("host") {
            if host || field.value.is_empty() {
                return Err(BAD);
            }
            host = true;
        } else if name.eq_ignore_ascii_case("content-length") {
            if length.is_some()
                || field.value.is_empty()
                || !field.value.iter().all(u8::is_ascii_digit)
            {
                return Err(BAD);
            }
            let size = std::str::from_utf8(field.value)
                .map_err(|_| BAD)?
                .parse::<usize>()
                .map_err(|_| BAD)?;
            length = Some(size);
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("upgrade")
            || name.eq_ignore_ascii_case("trailer")
        {
            return Err(BAD);
        } else if name.eq_ignore_ascii_case("expect") {
            return Err(StatusCode::EXPECTATION_FAILED);
        }
    }
    if !host {
        return Err(BAD);
    }
    Ok(Parsed {
        method,
        path,
        headers: raw.headers,
        length: length.unwrap_or(0),
    })
}

type Incoming = Request<Full<Bytes>>;

async fn receive(
    socket: &mut TcpStream,
    space: &mut [u8],
) -> Result<(Route, Incoming), StatusCode> {
    let mut used = 0;
    // Re-scan only the last three bytes of each fragment for a split terminator.
    let end = loop {
        if used == HEAD {
            return Err(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
        }
        let n = socket.read(&mut space[used..HEAD]).await.map_err(|_| BAD)?;
        if n == 0 {
            return Err(BAD);
        }
        let start = used.saturating_sub(3);
        used += n;
        if let Some(i) = space[start..used].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + i + 4;
        }
    };
    let (head, body) = space.split_at_mut(end);
    let mut fields = [httparse::EMPTY_HEADER; 32];
    let parsed = parse(head, &mut fields)?;
    let n = parsed.length;
    let mut request = Request::builder().method(parsed.method).uri(parsed.path);
    for h in parsed.headers {
        request = request.header(h.name, h.value);
    }
    let request = request.body(()).map_err(|_| BAD)?;
    let route = Route::resolve(request.uri().path());
    // Keep oversized posts on the same authorization/audit path. The service
    // checks the declared length before decoding. Never allocate that length.
    if n > BODY {
        if request.method() == hyper::Method::POST && matches!(route, Route::Transfer | Route::Xml)
        {
            return Ok((route, request.map(|_| Full::new(Bytes::new()))));
        }
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let have = used - end;
    if have > n {
        return Err(BAD);
    }
    socket
        .read_exact(&mut body[have..n])
        .await
        .map_err(|_| BAD)?;
    Ok((
        route,
        request.map(|_| Full::new(Bytes::copy_from_slice(&body[..n]))),
    ))
}

fn encode(
    space: &mut [u8],
    status: StatusCode,
    headers: &hyper::HeaderMap,
    size: usize,
) -> io::Result<usize> {
    let mut out = Cursor::new(space);
    let date = httpdate::HttpDate::from(SystemTime::now());
    write!(
        out,
        "HTTP/1.1 {status}\r\ndate: {date}\r\nconnection: close\r\ncontent-length: {size}\r\n"
    )?;
    for (name, value) in headers {
        if matches!(
            *name,
            header::CONTENT_LENGTH | header::TRANSFER_ENCODING | header::CONNECTION | header::DATE
        ) {
            continue;
        }
        out.write_all(name.as_str().as_bytes())?;
        out.write_all(b": ")?;
        out.write_all(value.as_bytes())?;
        out.write_all(b"\r\n")?;
    }
    out.write_all(b"\r\n")?;
    Ok(out.position() as usize)
}

async fn deliver(socket: &mut TcpStream, head: &[u8], body: &[u8]) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut slices = [IoSlice::new(head), IoSlice::new(body)];
    let mut rest = &mut slices[..];
    while !rest.is_empty() {
        let n = socket.write_vectored(rest).await?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        IoSlice::advance_slices(&mut rest, n);
    }
    socket.shutdown().await
}

/// The caller bounds the whole exchange with the same deadline as Hyper.
pub async fn serve<F: Future<Output = Reply>>(
    mut socket: TcpStream,
    buffer: &mut Buffer,
    handler: impl FnOnce(Route, Incoming) -> F,
) -> io::Result<()> {
    if !socket.local_addr()?.ip().is_loopback() || !socket.peer_addr()?.ip().is_loopback() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let (reply, head_only) = match receive(&mut socket, &mut buffer.0).await {
        Ok((route, req)) => {
            let head_only = req.method() == hyper::Method::HEAD;
            (handler(route, req).await, head_only)
        }
        Err(status) => (failure(status, "invalid HTTP request"), false),
    };
    let (parts, body) = reply.into_parts();
    let bytes = body.collect().await.unwrap().to_bytes();
    let end = encode(
        &mut buffer.0[..HEAD],
        parts.status,
        &parts.headers,
        bytes.len(),
    )?;
    deliver(
        &mut socket,
        &buffer.0[..end],
        if head_only { &[] } else { &bytes },
    )
    .await?;
    // Closing with unread bytes may reset the connection before the peer
    // sees the rejection. After the FIN, discard at most one buffer, briefly.
    if parts.status.is_client_error() {
        let drain = async {
            let mut used = 0;
            while used < buffer.0.len() {
                match socket.read(&mut buffer.0[used..]).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => used += n,
                }
            }
        };
        let _ = tokio::time::timeout(std::time::Duration::from_millis(25), drain).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;

    #[test]
    fn rejects_ambiguous_or_unsupported_heads() {
        for head in [
            "GET /healthz HTTP/1.0\r\nHost: a\r\n\r\n",
            "GET / HTTP/1.1\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n",
            "GET http://a/ HTTP/1.1\r\nHost: a\r\n\r\n",
            "GET / HTTP/1.1\nHost: a\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\r\n X: a\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a\r\nUpgrade: h2c\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1\r\ncOnTent-Length: 1\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: a\r\nTransfer-Encoding: chunked\r\nContent-Length: 1\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: +1\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 1, 1\r\n\r\n",
            "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 18446744073709551616\r\n\r\n",
        ] {
            assert!(
                matches!(
                    parse(head.as_bytes(), &mut [httparse::EMPTY_HEADER; 32]),
                    Err(BAD)
                ),
                "{head:?}"
            );
        }
        for (extra, expected) in [
            ("Expect: 100-continue\r\n".to_owned(), 417),
            ("X: v\r\n".repeat(32), 431),
        ] {
            let head = format!("POST / HTTP/1.1\r\nHost: a\r\n{extra}\r\n");
            assert_eq!(
                parse(head.as_bytes(), &mut [httparse::EMPTY_HEADER; 32])
                    .err()
                    .unwrap()
                    .as_u16(),
                expected
            );
        }
    }

    #[test]
    fn borrowed_parse_route_and_head_encoding_allocate_nothing() {
        let mut output = [0; 512];
        let mut headers = hyper::HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static("application/json"),
        );
        let raw=b"POST /v1/transfers HTTP/1.1\r\nHost: 127.0.0.1:8100\r\nAuthorization: Bearer abc\r\nContent-Length: 42\r\n\r\n";
        let stats = allocation_counter::measure(|| {
            for _ in 0..1000 {
                let mut fields = [httparse::EMPTY_HEADER; 32];
                let parsed = parse(black_box(raw), &mut fields).unwrap();
                assert!(matches!(Route::resolve(parsed.path), Route::Transfer));
                assert_eq!(parsed.length, 42);
                let n = encode(&mut output, StatusCode::CREATED, &headers, black_box(42)).unwrap();
                black_box(&output[..n]);
            }
        });
        assert_eq!(stats.count_total, 0);
        let text = std::str::from_utf8(&output).unwrap();
        assert!(text.starts_with("HTTP/1.1 201 Created\r\n"));
        assert!(text.contains("\r\ncontent-length: 42\r\n"));
        assert!(encode(&mut output[..20], StatusCode::OK, &headers, 0).is_err());
    }
}
