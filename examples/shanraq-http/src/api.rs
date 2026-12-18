use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response, StatusCode,
    body::{Body, Bytes, Incoming},
    header::{self, HeaderValue},
};
use serde::Deserialize;
use serde_json::json;
use shanraq_iso20022::{Answer, Engine, Input, MAX_XML};
use shanraq_ledger::LedgerError;
use shanraq_money::{Currency, Money};
use shanraq_runtime::Error as RuntimeError;
use shanraq_security::{Error, Grant, Instruction, Role};
use std::{convert::Infallible, net::SocketAddr};
use tokio::sync::{mpsc, oneshot};

const MAX_BODY: usize = 1024;
pub(crate) const MAX_POSTINGS: usize = 1024;
const A: &str = "BANK-A";
const B: &str = "BANK-B";
pub type Reply = Response<Full<Bytes>>;

#[derive(Clone)]
pub struct Sandbox {
    host: HeaderValue,
    writer: mpsc::Sender<Job>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payment<'a> {
    id: &'a str,
    from: &'a str,
    to: &'a str,
    currency: &'a str,
    amount_minor: u64,
}

pub(crate) fn opening() -> [(&'static str, Money); 2] {
    [(A, kzt(100_000)), (B, kzt(50_000))]
}

fn kzt(n: u64) -> Money {
    Money::from_minor(Currency::Kzt, n)
}

fn reply(status: StatusCode, data: impl serde::Serialize) -> Reply {
    response(
        status,
        "application/json",
        serde_json::to_vec(&data).expect("typed response"),
    )
}

fn response(status: StatusCode, content_type: &'static str, data: impl Into<Bytes>) -> Reply {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Full::new(data.into()))
        .expect("fixed response headers")
}

pub(crate) fn failure(status: StatusCode, error: &str) -> Reply {
    reply(status, json!({"error":error}))
}

fn rejected(error: Error) -> Reply {
    let status = match error {
        Error::Unauthenticated => {
            let mut r = failure(StatusCode::UNAUTHORIZED, "authentication required");
            r.headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            return r;
        }
        Error::Forbidden => StatusCode::FORBIDDEN,
        Error::Invalid => StatusCode::BAD_REQUEST,
        Error::Operation(RuntimeError::Ledger(LedgerError::IdConflict)) => StatusCode::CONFLICT,
        Error::Operation(
            RuntimeError::Unavailable | RuntimeError::Ledger(LedgerError::JournalFull),
        )
        | Error::Unavailable
        | Error::Configuration => StatusCode::SERVICE_UNAVAILABLE,
        Error::Operation(_) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    failure(status, &error.to_string())
}

fn bearer(headers: &hyper::HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, token) = values.next()?.to_str().ok()?.split_once(' ')?;
    (values.next().is_none() && scheme.eq_ignore_ascii_case("Bearer")).then_some(token)
}

#[derive(Clone, Copy)]
pub enum Route {
    Health,
    Balances,
    Receipt,
    Audit,
    Xml,
    Transfer,
    Unknown,
}
impl Route {
    pub fn resolve(path: &str) -> Self {
        match path {
            "/healthz" => Self::Health,
            "/v1/balances" => Self::Balances,
            path if path.starts_with("/v1/receipts/") => Self::Receipt,
            "/v1/audit" => Self::Audit,
            "/v1/iso20022" => Self::Xml,
            "/v1/transfers" => Self::Transfer,
            _ => Self::Unknown,
        }
    }
}

fn canonical_sequence(segment: &str) -> usize {
    if matches!(segment.as_bytes().first(), Some(b'1'..=b'9')) {
        segment.parse().unwrap_or(0)
    } else {
        0
    }
}

impl Sandbox {
    pub fn new(address: SocketAddr) -> Result<Self, Error> {
        Self::with_sessions(address, false)
    }

    /// Keep a bounded channel independent of client input. Reserve a
    /// scheduling boundary even when every persistent socket posts at once.
    pub fn with_sessions(address: SocketAddr, sessions: bool) -> Result<Self, Error> {
        let limit = if sessions {
            crate::SESSION_LIMIT - crate::CONNECTIONS
        } else {
            crate::CONNECTIONS
        };
        let grant = |name, role, var| {
            let token = std::env::var(var).map_err(|_| Error::Configuration)?;
            Grant::new(name, role, &token)
        };
        let grants = vec![
            grant(
                "operator-a",
                Role::Operator {
                    from: A.into(),
                    to: B.into(),
                },
                "SHANRAQ_OPERATOR_TOKEN",
            )?,
            grant("observer", Role::Reader, "SHANRAQ_READER_TOKEN")?,
            grant("audit", Role::Auditor, "SHANRAQ_AUDITOR_TOKEN")?,
        ];
        let service = crate::local::service(&opening(), MAX_POSTINGS, grants)?;
        let service = Engine::new(service, &[("SNAAKZK0", A), ("SNBBKZK0", B)])?;
        eprintln!(
            "Audit public key: {}",
            serde_json::to_string(&service.public_key()).expect("key bytes")
        );
        let (writer, queue) = mpsc::channel(limit);
        tokio::task::spawn_blocking(move || run_writer(service, queue));
        Ok(Self {
            host: HeaderValue::from_str(&address.to_string()).expect("numeric socket address"),
            writer,
        })
    }

    async fn access(&self, token: Option<String>, action: Action) -> Reply {
        let (tx, rx) = oneshot::channel();
        if self
            .writer
            .send(Job {
                #[cfg(feature = "latency-profile")]
                submitted: std::time::Instant::now(),
                token,
                action,
                tx,
            })
            .await
            .is_err()
        {
            return rejected(Error::Unavailable);
        }
        rx.await.unwrap_or_else(|_| rejected(Error::Unavailable))
    }

    pub async fn handle(&self, req: Request<Incoming>) -> Result<Reply, Infallible> {
        let route = Route::resolve(req.uri().path());
        self.dispatch(route, req).await
    }

    /// Accept a route selected by a transport. Authorization, content limits
    /// and the writer are shared across all adapters.
    pub async fn dispatch<
        B: Body<Data = Bytes, Error: Into<Box<dyn std::error::Error + Send + Sync>>>,
    >(
        &self,
        route: Route,
        req: Request<B>,
    ) -> Result<Reply, Infallible> {
        let headers = req.headers();
        if headers.get_all(header::HOST).iter().ne([&self.host])
            || headers.contains_key(header::ORIGIN)
            || req.uri().authority().is_some()
        {
            return Ok(failure(StatusCode::FORBIDDEN, "local CLI requests only"));
        }
        if req.uri().query().is_some() {
            return Ok(failure(StatusCode::BAD_REQUEST, "unexpected query string"));
        }
        let token = bearer(headers).map(str::to_owned);
        let allowed = match route {
            Route::Unknown => return Ok(failure(StatusCode::NOT_FOUND, "unknown route")),
            Route::Xml | Route::Transfer => "POST",
            _ => "GET",
        };
        if req.method().as_str() != allowed {
            let mut response = failure(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
            response
                .headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static(allowed));
            return Ok(response);
        }
        let response = match route {
            Route::Health => response(
                StatusCode::OK,
                "application/json",
                Bytes::from_static(br#"{"status":"ok","synthetic":true}"#),
            ),
            Route::Balances => self.access(token, Action::Balances).await,
            Route::Receipt => {
                let segment = req
                    .uri()
                    .path()
                    .strip_prefix("/v1/receipts/")
                    .unwrap_or_default();
                let sequence = canonical_sequence(segment);
                self.access(token, Action::Lookup(sequence)).await
            }
            Route::Audit => self.access(token, Action::Export).await,
            Route::Xml | Route::Transfer => {
                let xml = matches!(route, Route::Xml);
                let (parts, body) = req.into_parts();
                let (media, limit) = if xml {
                    ("application/xml", MAX_XML)
                } else {
                    ("application/json", MAX_BODY)
                };
                let parsed = read_body(&parts.headers, body, media, limit).await;
                self.access(token, Action::Post { xml, body: parsed }).await
            }
            Route::Unknown => unreachable!(),
        };
        Ok(response)
    }
}

fn balances(s: &mut Engine, token: Option<&str>) -> Reply {
    match s.balances(token, A, B) {
        Ok(snapshot) => reply(
            StatusCode::OK,
            json!({
                "currency":"KZT","balances_minor":{(A):snapshot.first.minor_units(), (B):snapshot.second.minor_units()},
                "postings":snapshot.postings,"limit":MAX_POSTINGS
            }),
        ),
        Err(error) => rejected(error),
    }
}

fn lookup(s: &mut Engine, token: Option<&str>, sequence: usize) -> Reply {
    match s.posting(token, sequence) {
        Ok(Some(e)) => reply(
            StatusCode::OK,
            json!({
                "sequence":e.sequence, "id":e.transfer.id,"from":e.transfer.from,"to":e.transfer.to,
                "currency":e.transfer.amount.currency().code(),"amount_minor":e.transfer.amount.minor_units(),
                "from_after_minor":e.from_after.minor_units(),"to_after_minor":e.to_after.minor_units()
            }),
        ),
        Ok(None) => failure(StatusCode::NOT_FOUND, "receipt not found"),
        Err(error) => rejected(error),
    }
}

type BodyResult = Result<Bytes, (StatusCode, String)>;
enum Action {
    Balances,
    Lookup(usize),
    Export,
    Post { xml: bool, body: BodyResult },
}
struct Job {
    #[cfg(feature = "latency-profile")]
    submitted: std::time::Instant,
    token: Option<String>,
    action: Action,
    tx: oneshot::Sender<Reply>,
}

// Only sample backlog once per drain. The first request never waits for
// a peer. Round up to a small budget so simultaneous arrivals can still
// share a commit. try_recv stops immediately when the queue is empty.
fn drain_budget(ready: usize, capacity: usize) -> usize {
    let budget = match ready {
        0..=8 => 8,
        9..=16 => 16,
        17..=32 => 32,
        _ => capacity,
    };
    budget.min(capacity).min(shanraq_recovery::MAX_GROUP)
}

fn run_writer(mut engine: Engine, mut queue: mpsc::Receiver<Job>) {
    let limit = queue.max_capacity();
    let mut pending = Vec::with_capacity(limit);
    while let Some(first) = queue.blocking_recv() {
        // Drain only ready work. Reads fence adjacent groups. A cancelled
        // waiter can be skipped until admission, never after submission.
        let budget = drain_budget(1 + queue.len(), limit);
        let mut next = Some(first);
        for _ in 0..budget {
            let Some(job) = next.take().or_else(|| queue.try_recv().ok()) else {
                break;
            };
            if job.tx.is_closed() {
                continue;
            }
            if matches!(job.action, Action::Post { .. }) {
                pending.push(job);
                continue;
            }
            flush(&mut engine, &mut pending);
            if job.tx.is_closed() {
                continue;
            }
            let token = job.token.as_deref();
            let r = match job.action {
                Action::Balances => balances(&mut engine, token),
                Action::Lookup(n) => lookup(&mut engine, token, n),
                Action::Export => match engine.export(token) {
                    Ok(report) => reply(StatusCode::OK, report),
                    Err(e) => rejected(e),
                },
                _ => unreachable!(),
            };
            let _ = job.tx.send(r);
        }
        flush(&mut engine, &mut pending);
    }
}

fn flush(engine: &mut Engine, pending: &mut Vec<Job>) {
    if pending.is_empty() {
        return;
    }
    #[cfg(feature = "latency-profile")]
    {
        let now = std::time::Instant::now();
        crate::latency::GROUP.record(pending.len() as u64);
        for job in pending.iter() {
            crate::latency::WAIT.record(now.duration_since(job.submitted).as_nanos() as u64);
        }
    }
    // Invalid transport bodies still pass through the role and audit checks.
    let mut payments = Vec::with_capacity(pending.len());
    let inputs: Vec<_> = pending
        .iter()
        .map(|job| {
            let Action::Post { xml, body } = &job.action else {
                unreachable!()
            };
            let bytes = body.as_deref().unwrap_or_default();
            let payment = if *xml {
                None
            } else {
                serde_json::from_slice::<Payment>(bytes).ok()
            };
            let input =
                if *xml {
                    Input::Xml(bytes)
                } else {
                    Input::Json(payment.as_ref().filter(|p| p.currency == "KZT").map(|p| {
                        Instruction {
                            id: p.id,
                            from: p.from,
                            to: p.to,
                            amount: kzt(p.amount_minor),
                        }
                    }))
                };
            payments.push(payment);
            (job.token.as_deref(), input)
        })
        .collect();
    #[cfg(feature = "latency-profile")]
    let started = std::time::Instant::now();
    let answers = engine.submit_group(&inputs);
    #[cfg(feature = "latency-profile")]
    crate::latency::SUBMIT.elapsed(started);
    let replies: Vec<_> = pending
        .iter()
        .zip(payments)
        .zip(answers)
        .map(|((job, payment), answer)| post_reply(job, payment, answer))
        .collect();
    for (job, reply) in pending.drain(..).zip(replies) {
        let _ = job.tx.send(reply);
    }
}

// Preserve the sorted JSON wire order without allocating a Value tree.
#[derive(serde::Serialize)]
struct TransferReply<'a> {
    currency: &'static str,
    from_after_minor: u64,
    id: &'a str,
    replayed: bool,
    sequence: usize,
    to_after_minor: u64,
}

fn post_reply(job: &Job, payment: Option<Payment<'_>>, answer: Result<Answer, Error>) -> Reply {
    let Action::Post { xml, body } = &job.action else {
        unreachable!()
    };
    match answer {
        Ok(Answer::Xml(report)) => response(StatusCode::OK, "application/xml", report.xml),
        Ok(Answer::Json(receipt)) => reply(
            if receipt.replayed {
                StatusCode::OK
            } else {
                StatusCode::CREATED
            },
            TransferReply {
                currency: "KZT",
                from_after_minor: receipt.from_after.minor_units(),
                id: payment.expect("validated instruction").id,
                replayed: receipt.replayed,
                sequence: receipt.sequence,
                to_after_minor: receipt.to_after.minor_units(),
            },
        ),
        Err(Error::Invalid) => match body {
            Err((code, message)) => failure(*code, message),
            Ok(_) if *xml => failure(
                StatusCode::BAD_REQUEST,
                "invalid pacs.009 profile or unknown institution",
            ),
            Ok(_) if payment.is_some() => failure(StatusCode::UNPROCESSABLE_ENTITY, "expected KZT"),
            Ok(_) => failure(StatusCode::BAD_REQUEST, "invalid transfer"),
        },
        Err(e) => rejected(e),
    }
}

async fn read_body(
    headers: &hyper::HeaderMap,
    body: impl Body<Data = Bytes, Error: Into<Box<dyn std::error::Error + Send + Sync>>>,
    media: &'static str,
    limit: usize,
) -> Result<Bytes, (StatusCode, String)> {
    if headers
        .get_all(header::CONTENT_TYPE)
        .iter()
        .ne([&HeaderValue::from_static(media)])
        || headers.contains_key(header::CONTENT_ENCODING)
    {
        return Err((
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("expected {media}"),
        ));
    }
    if headers.contains_key(header::TRANSFER_ENCODING)
        || !headers.contains_key(header::CONTENT_LENGTH)
    {
        return Err((
            StatusCode::LENGTH_REQUIRED,
            "send a fixed-length body".into(),
        ));
    }
    let declared = headers[header::CONTENT_LENGTH]
        .to_str()
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "invalid body length".to_owned()))?;
    if declared > limit as u64
        || body
            .size_hint()
            .upper()
            .is_none_or(|size| size > limit as u64)
    {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("body exceeds {limit} bytes"),
        ));
    }
    let bytes = Limited::new(body, limit)
        .collect()
        .await
        .map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                String::from("invalid request body"),
            )
        })?
        .to_bytes();
    if bytes.len() as u64 != declared {
        return Err((StatusCode::BAD_REQUEST, "incorrect body length".into()));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backlog_adjusts_the_drain_without_exceeding_capacity() {
        for (ready, expected) in [
            (1, 8),
            (8, 8),
            (9, 16),
            (16, 16),
            (17, 32),
            (32, 32),
            (33, 48),
            (49, 48),
        ] {
            assert_eq!(drain_budget(ready, 48), expected);
            assert_eq!(drain_budget(ready, 16), expected.min(16));
        }
        assert_eq!(drain_budget(5, 2), 2);
        assert_eq!(drain_budget(200, 200), shanraq_recovery::MAX_GROUP);
    }

    #[test]
    fn sequence_is_canonical_and_does_not_allocate() {
        let stats = allocation_counter::measure(|| {
            for text in [
                "0",
                "01",
                "+1",
                "-1",
                "1/",
                " 1",
                "１",
                "18446744073709551616",
                "",
            ] {
                assert_eq!(canonical_sequence(text), 0);
            }
            assert_eq!(canonical_sequence(std::hint::black_box("42")), 42);
        });
        assert_eq!(stats.count_total, 0);
    }

    #[test]
    fn typed_receipt_preserves_wire_format_with_fewer_allocations() {
        let id = std::hint::black_box("PAY-42");
        let mut expected = Vec::new();
        let old = allocation_counter::measure(|| {
            expected = serde_json::to_vec(&json!({"id":id,"sequence":42,"replayed":false,
                "currency":"KZT","from_after_minor":99958,"to_after_minor":50042}))
            .unwrap();
        });
        let mut encoded = Vec::new();
        let new = allocation_counter::measure(|| {
            encoded = serde_json::to_vec(&TransferReply {
                currency: "KZT",
                from_after_minor: 99958,
                id,
                replayed: false,
                sequence: 42,
                to_after_minor: 50042,
            })
            .unwrap();
        });
        assert_eq!(encoded, expected);
        eprintln!(
            "receipt allocations {} -> {}, requested bytes {} -> {}",
            old.count_total, new.count_total, old.bytes_total, new.bytes_total
        );
        assert!(new.count_total < old.count_total && new.bytes_total < old.bytes_total);
    }
}
