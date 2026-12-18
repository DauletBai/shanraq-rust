//! Optional HTTP/1.1 transport for the loopback sandbox. Bounded, fixed-length
//! requests with ordered responses. No proxy forwarding or protocol upgrades.
use crate::api::{Reply, Route, failure};
use http_body_util::{BodyExt, Full};
use hyper::{Request, StatusCode, body::Bytes, header};
use std::{
    io::{self, IoSlice, Write},
    time::{SystemTime, UNIX_EPOCH},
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

struct Frame {
    route: Route,
    request: Incoming,
    close: bool,
}

fn wants_close(headers: &hyper::HeaderMap) -> bool {
    headers.get_all(header::CONNECTION).iter().any(|v| {
        v.to_str().map_or(true, |value| {
            value
                .split(',')
                .any(|s| s.trim().eq_ignore_ascii_case("close"))
        })
    })
}

async fn receive(
    socket: &mut TcpStream,
    space: &mut [u8],
    queued: &mut std::ops::Range<usize>,
    persistent: bool,
) -> Result<Option<Frame>, StatusCode> {
    // A single socket read can contain the next request or a prefix of it.
    let unread = std::mem::take(queued);
    let mut first = unread.start;
    let mut used = unread.end;
    let mut start = first;
    let end = loop {
        if let Some(i) = space[start..used].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + i + 4;
        }
        // Compact only a partial head that needs another read. A burst of
        // complete frames advances through the original buffer in place.
        if first != 0 {
            space.copy_within(first..used, 0);
            used -= first;
            first = 0;
        }
        if used == HEAD {
            return Err(StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE);
        }
        start = used.saturating_sub(3);
        let n = socket.read(&mut space[used..HEAD]).await.map_err(|_| BAD)?;
        if n == 0 {
            return if used == 0 { Ok(None) } else { Err(BAD) };
        }
        used += n;
    };
    let (head, body) = space.split_at_mut(end);
    let mut fields = [httparse::EMPTY_HEADER; 32];
    let parsed = parse(&head[first..], &mut fields)?;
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
            return Ok(Some(Frame {
                route,
                request: request.map(|_| Full::new(Bytes::new())),
                close: true,
            }));
        }
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let have = used - end;
    let close = !persistent || wants_close(request.headers());
    if have > n && !persistent {
        return Err(BAD);
    }
    if have < n {
        socket
            .read_exact(&mut body[have..n])
            .await
            .map_err(|_| BAD)?;
    }
    let request = request.map(|_| Full::new(Bytes::copy_from_slice(&body[..n])));
    if have > n && !close {
        *queued = end + n..used;
    }
    Ok(Some(Frame {
        route,
        request,
        close,
    }))
}

// HTTP dates have second precision. Cache only the public timestamp, per
// connection. A clock adjustment in either direction invalidates the entry.
#[derive(Default)]
struct Date {
    second: Option<u64>,
    text: [u8; 29],
}

impl Date {
    fn at(&mut self, now: SystemTime) -> io::Result<&[u8]> {
        let second = now
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        // httpdate requires the year to fit in four digits.
        if second >= 253_402_300_800 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if self.second != Some(second) {
            write!(&mut self.text[..], "{}", httpdate::HttpDate::from(now))?;
            self.second = Some(second);
        }
        Ok(&self.text)
    }
}

// Reply is Full<Bytes>: zero frames or exactly one data frame. Move its
// original storage to the writer, without a general-purpose body collector.
async fn payload(mut body: Full<Bytes>) -> Bytes {
    match body.frame().await {
        Some(Ok(frame)) => frame.into_data().expect("Full only yields data"),
        Some(Err(never)) => match never {},
        None => Bytes::new(),
    }
}

fn encode(
    space: &mut [u8],
    date: &mut Date,
    status: StatusCode,
    headers: &hyper::HeaderMap,
    size: usize,
    close: bool,
) -> io::Result<usize> {
    let capacity = space.len();
    let mut out = space;
    // Keep the common success lines contiguous. The rest of the head is
    // always derived from this reply, including challenges and repeated fields.
    match status {
        StatusCode::OK => out.write_all(b"HTTP/1.1 200 OK\r\ndate: ")?,
        StatusCode::CREATED => out.write_all(b"HTTP/1.1 201 Created\r\ndate: ")?,
        _ => {
            out.write_all(b"HTTP/1.1 ")?;
            out.write_all(status.as_str().as_bytes())?;
            out.write_all(b" ")?;
            out.write_all(
                status
                    .canonical_reason()
                    .unwrap_or("<unknown status code>")
                    .as_bytes(),
            )?;
            out.write_all(b"\r\ndate: ")?;
        }
    }
    out.write_all(date.at(SystemTime::now())?)?;
    if close {
        out.write_all(b"\r\nconnection: close\r\ncontent-length: ")?;
    } else {
        out.write_all(b"\r\ncontent-length: ")?;
    }
    out.write_all(itoa::Buffer::new().format(size).as_bytes())?;
    out.write_all(b"\r\n")?;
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
    Ok(capacity - out.len())
}

async fn deliver(
    socket: &mut (impl tokio::io::AsyncWrite + Unpin),
    head: &[u8],
    body: &[u8],
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    if body.is_empty() {
        return socket.write_all(head).await;
    }
    // The normal case needs one vectored write. Once the head is out,
    // write any remaining payload directly from its original allocation.
    let mut remaining = head;
    loop {
        let slices = [IoSlice::new(remaining), IoSlice::new(body)];
        let n = socket.write_vectored(&slices).await?;
        if n == remaining.len() + body.len() {
            return Ok(());
        }
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        if n >= remaining.len() {
            return socket.write_all(&body[n - remaining.len()..]).await;
        }
        remaining = &remaining[n..];
    }
}

/// The caller bounds the whole exchange with the same deadline as Hyper.
pub async fn serve<F: Future<Output = Reply>>(
    socket: TcpStream,
    buffer: &mut Buffer,
    handler: impl FnOnce(Route, Incoming) -> F,
) -> io::Result<()> {
    let mut once = Some(handler);
    serve_session(socket, buffer, false, move |route, req| {
        once.take().unwrap()(route, req)
    })
    .await
}

/// Reuse only on complete frames. Each request gets fresh headers and a fresh
/// authorization decision. The caller enforces an absolute session deadline.
pub async fn serve_session<F: Future<Output = Reply>>(
    mut socket: TcpStream,
    buffer: &mut Buffer,
    persistent: bool,
    mut handler: impl FnMut(Route, Incoming) -> F,
) -> io::Result<()> {
    use tokio::io::AsyncWriteExt;
    if !socket.local_addr()?.ip().is_loopback() || !socket.peer_addr()?.ip().is_loopback() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut date = Date::default();
    let mut queued = 0..0;
    let mut burst = 0;
    loop {
        let (reply, head_only, close) =
            match receive(&mut socket, &mut buffer.0, &mut queued, persistent).await {
                Ok(None) => return Ok(()),
                Ok(Some(Frame {
                    route,
                    request,
                    close,
                })) => {
                    let head_only = request.method() == hyper::Method::HEAD;
                    (handler(route, request).await, head_only, close)
                }
                Err(status) => (failure(status, "invalid HTTP request"), false, true),
            };
        #[cfg(feature = "latency-profile")]
        let started = std::time::Instant::now();
        let (parts, body) = reply.into_parts();
        let status = parts.status;
        let bytes = payload(body).await;
        // Keep any read-ahead intact. At most HEAD bytes can be queued.
        let output = &mut buffer.0[queued.end..queued.end + HEAD];
        let end = encode(
            output,
            &mut date,
            status,
            &parts.headers,
            bytes.len(),
            close,
        )?;
        drop(parts);
        deliver(
            &mut socket,
            &output[..end],
            if head_only { &[] } else { &bytes },
        )
        .await?;
        #[cfg(feature = "latency-profile")]
        crate::latency::DELIVERY.elapsed(started);
        if close {
            socket.shutdown().await?;
            if !persistent && !status.is_client_error() {
                return Ok(());
            }
            break;
        }
        // A fully buffered pipeline can otherwise stay runnable through
        // many immediate writes on the single HTTP worker.
        if queued.is_empty() {
            burst = 0;
        } else {
            burst += 1;
            if burst == 8 {
                tokio::task::yield_now().await;
                burst = 0;
            }
        }
    }
    // Even a successful Connection: close can race the next pipelined
    // segment. After the FIN, briefly discard at most one buffer so unread
    // bytes do not reset the connection. Never dispatch another request.
    {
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
        let mut date = Date::default();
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
                let n = encode(
                    &mut output,
                    &mut date,
                    StatusCode::CREATED,
                    &headers,
                    black_box(42),
                    true,
                )
                .unwrap();
                black_box(&output[..n]);
            }
        });
        assert_eq!(stats.count_total, 0);
        let text = std::str::from_utf8(&output).unwrap();
        assert!(text.starts_with("HTTP/1.1 201 Created\r\n"));
        assert!(text.contains("\r\ncontent-length: 42\r\n"));
        assert!(
            encode(
                &mut output[..20],
                &mut date,
                StatusCode::OK,
                &headers,
                0,
                true
            )
            .is_err()
        );
    }

    #[test]
    fn date_tracks_whole_seconds_in_both_directions() {
        use std::time::Duration;
        let mut date = Date::default();
        for ms in [0, 999, 1_000, 1_001, 0, 1_700_000_000_000] {
            let now = UNIX_EPOCH + Duration::from_millis(ms);
            assert_eq!(
                date.at(now).unwrap(),
                httpdate::fmt_http_date(now).as_bytes()
            );
        }
        assert!(date.at(UNIX_EPOCH - Duration::from_secs(1)).is_err());
    }

    #[test]
    fn full_payload_keeps_original_storage_without_allocating() {
        use std::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        for size in [0, 1, 128, 65_536] {
            let bytes = Bytes::from(vec![7; size]);
            let original = bytes.as_ptr();
            let body = Full::new(bytes);
            let stats = allocation_counter::measure(|| {
                let Poll::Ready(data) = std::pin::pin!(payload(body)).poll(&mut cx) else {
                    panic!("Full must be immediately ready");
                };
                assert_eq!(data.len(), size);
                if size != 0 {
                    assert_eq!(data.as_ptr(), original);
                }
            });
            assert_eq!(stats.count_total, 0);
        }
    }

    #[test]
    fn vectored_delivery_borrows_the_body_even_after_a_short_write() {
        use std::{
            pin::Pin,
            task::{Context, Poll, Waker},
        };
        use tokio::io::AsyncWrite;

        struct Sink<'a> {
            header: &'a [u8],
            body: &'a [u8],
            step: usize,
            written: usize,
        }

        impl AsyncWrite for Sink<'_> {
            fn poll_write(
                mut self: Pin<&mut Self>,
                _: &mut Context<'_>,
                buf: &[u8],
            ) -> Poll<io::Result<usize>> {
                let offset = self.written - self.header.len();
                assert!(std::ptr::eq(buf, &self.body[offset..]));
                let n = self.step.min(buf.len());
                self.written += n;
                Poll::Ready(Ok(n))
            }
            fn poll_write_vectored(
                mut self: Pin<&mut Self>,
                _: &mut Context<'_>,
                bufs: &[IoSlice<'_>],
            ) -> Poll<io::Result<usize>> {
                assert_eq!(bufs.len(), 2);
                assert!(std::ptr::eq(&*bufs[0], &self.header[self.written..]));
                assert!(std::ptr::eq(&*bufs[1], self.body));
                let n = self.step.min(bufs[0].len() + bufs[1].len());
                self.written += n;
                Poll::Ready(Ok(n))
            }
            fn is_write_vectored(&self) -> bool {
                true
            }
            fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                unreachable!()
            }
            fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
                unreachable!()
            }
        }

        let header = b"HTTP/1.1 200 OK\r\ncontent-length: 128\r\n\r\n";
        let data = Bytes::from(vec![42; 128]);
        let mut cx = Context::from_waker(Waker::noop());
        for step in [
            0,
            1,
            header.len() - 1,
            header.len(),
            header.len() + 1,
            usize::MAX,
        ] {
            let mut sink = Sink {
                header,
                body: &data,
                step,
                written: 0,
            };
            let stats = allocation_counter::measure(|| {
                let Poll::Ready(result) =
                    std::pin::pin!(deliver(&mut sink, header, &data)).poll(&mut cx)
                else {
                    panic!("sink never blocks")
                };
                if step == 0 {
                    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::WriteZero);
                } else {
                    result.unwrap();
                }
            });
            assert_eq!(stats.count_total, 0);
            assert_eq!(
                sink.written,
                if step == 0 {
                    0
                } else {
                    header.len() + data.len()
                }
            );
        }
    }

    #[test]
    fn status_and_length_survive_changes_on_one_connection() {
        let mut date = Date::default();
        let mut out = [0; 512];
        let mut headers = hyper::HeaderMap::new();
        for status in [
            StatusCode::CREATED,
            StatusCode::UNAUTHORIZED,
            StatusCode::OK,
            StatusCode::from_u16(599).unwrap(),
        ] {
            headers.clear();
            if status == StatusCode::UNAUTHORIZED {
                headers.insert(
                    header::WWW_AUTHENTICATE,
                    header::HeaderValue::from_static("Bearer"),
                );
            }
            for size in [usize::MAX, 0, 9, 10, 99, 100, 999, 1000] {
                for close in [true, false] {
                    let len = encode(&mut out, &mut date, status, &headers, size, close).unwrap();
                    let reason = status.canonical_reason().unwrap_or("<unknown status code>");
                    let stamp = std::str::from_utf8(&date.text).unwrap();
                    let connection = if close { "connection: close\r\n" } else { "" };
                    let auth = if status == StatusCode::UNAUTHORIZED {
                        "www-authenticate: Bearer\r\n"
                    } else {
                        ""
                    };
                    let wire = format!(
                        "HTTP/1.1 {} {reason}\r\ndate: {stamp}\r\n{connection}content-length: {size}\r\n{auth}\r\n",
                        status.as_str()
                    );
                    assert_eq!(&out[..len], wire.as_bytes());
                }
            }
        }
    }

    #[tokio::test]
    async fn delivery_survives_short_writes_across_the_header_boundary() {
        let head = b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\n";
        for capacity in [1, head.len() - 1, head.len(), head.len() + 1, 128] {
            for body in [b"hello".as_slice(), b""] {
                let (mut writer, mut reader) = tokio::io::duplex(capacity);
                let write = async move {
                    deliver(&mut writer, head, body).await.unwrap();
                };
                let mut actual = Vec::new();
                let (_, read) = tokio::join!(write, reader.read_to_end(&mut actual));
                assert_eq!(read.unwrap(), head.len() + body.len());
                assert_eq!(actual, [head.as_slice(), body].concat());
            }
        }
    }

    #[test]
    fn encoder_owns_framing_and_preserves_repeated_headers() {
        let mut headers = hyper::HeaderMap::new();
        for key in [
            header::CONTENT_LENGTH,
            header::CONNECTION,
            header::TRANSFER_ENCODING,
            header::DATE,
        ] {
            headers.insert(key, header::HeaderValue::from_static("ignored"));
        }
        for value in ["a", "b"] {
            headers.append(header::SET_COOKIE, header::HeaderValue::from_static(value));
        }
        let mut space = [0; 512];
        let mut date = Date::default();
        for close in [false, true] {
            for size in [0, 1, usize::MAX] {
                let n =
                    encode(&mut space, &mut date, StatusCode::OK, &headers, size, close).unwrap();
                let stamp = std::str::from_utf8(&date.text).unwrap();
                let connection = if close { "connection: close\r\n" } else { "" };
                let expected = format!(
                    "HTTP/1.1 200 OK\r\ndate: {stamp}\r\n{connection}content-length: {size}\r\nset-cookie: a\r\nset-cookie: b\r\n\r\n"
                );
                assert_eq!(&space[..n], expected.as_bytes());
                assert!(
                    encode(
                        &mut space[..n - 1],
                        &mut date,
                        StatusCode::OK,
                        &headers,
                        size,
                        close
                    )
                    .is_err()
                );
            }
        }
    }
}
