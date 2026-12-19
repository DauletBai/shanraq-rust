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

    /// Only the grouped, file-backed local service coalesces persistent requests.
    pub fn with_sessions(address: SocketAddr, sessions: bool) -> Result<Self, Error> {
        Self::with_connection_limit(
            address,
            if sessions {
                crate::SESSION_LIMIT
            } else {
                crate::CONNECTIONS
            },
        )
    }

    /// Match the writer to the listener. Only a grouped local backend grows
    /// its queue in the 128-session experiment. Other backends retain backpressure.
    pub fn with_connection_limit(address: SocketAddr, connections: usize) -> Result<Self, Error> {
        if !matches!(
            connections,
            crate::CONNECTIONS | crate::SESSION_LIMIT | crate::BURST_LIMIT
        ) {
            return Err(Error::Configuration);
        }
        let sessions = connections != crate::CONNECTIONS;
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
        let (service, grouped_local) = crate::local::configured(&opening(), MAX_POSTINGS, grants)?;
        let service = Engine::new(service, &[("SNAAKZK0", A), ("SNBBKZK0", B)])?;
        eprintln!(
            "Audit public key: {}",
            serde_json::to_string(&service.public_key()).expect("key bytes")
        );
        let limit = match (sessions, grouped_local) {
            (false, _) => crate::CONNECTIONS,
            (true, false) => crate::SESSION_LIMIT - crate::CONNECTIONS,
            (true, true) => connections,
        };
        let (writer, queue) = mpsc::channel(limit);
        tokio::task::spawn_blocking(move || run_writer(service, queue, sessions && grouped_local));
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

// Round up a recent burst to leave room for adjacent arrivals.
fn drain_budget(ready: usize, capacity: usize) -> usize {
    let budget = match ready {
        0..=8 => 8,
        9..=16 => 16,
        17..=32 => 32,
        33..=64 => 64,
        _ => capacity,
    };
    budget.min(capacity).min(shanraq_recovery::MAX_GROUP)
}

const WINDOW: std::time::Duration = std::time::Duration::from_millis(2);

// Under a large burst a split group can cost a second journal sync.
// Keep the short window for ordinary sessions and for learning new demand.
fn collection_window(target: usize) -> std::time::Duration {
    if target > crate::SESSION_LIMIT {
        WINDOW * 2
    } else {
        WINDOW
    }
}

// Follow recent demand, including non-power-of-two bursts.
// The optional startup probe has its own bounded collection policy.
fn gather_target(recent: usize, ready: usize, limit: usize) -> usize {
    if recent >= 4 && ready <= recent {
        recent.min(limit)
    } else if ready >= 4 {
        drain_budget(ready, limit)
    } else {
        0
    }
}

// Probe once at startup, then re-arm only after actual grouped demand.
// A sparse stream should not pay the probe cost again on every payment.
#[derive(Clone, Copy)]
struct BurstProbe {
    armed: bool,
    enabled: bool,
}

impl BurstProbe {
    fn new(enabled: bool) -> Self {
        Self {
            armed: enabled,
            enabled,
        }
    }

    fn for_writer(coalesce: bool, limit: usize) -> Self {
        Self::new(cfg!(feature = "burst-start") && coalesce && limit == crate::BURST_LIMIT)
    }

    fn begin(self, recent: usize, post: bool) -> bool {
        self.armed && recent == 0 && post
    }

    fn observe(&mut self, post: bool, demand: usize) {
        if post {
            self.armed = self.enabled && demand >= 4;
        }
    }
}

// Only actual pending posts can earn a longer collection window. All
// thresholds refer to one start time, even when demand grows quickly.
fn collection_wait(
    learning: bool,
    pending: usize,
    target: usize,
    limit: usize,
) -> Option<std::time::Duration> {
    if pending == 0 || pending >= limit {
        return None;
    }
    if learning {
        return Some(match pending {
            1 => std::time::Duration::from_micros(750),
            2..=15 => WINDOW * 2,
            _ => collection_window(limit) * 2,
        });
    }
    (pending < target).then(|| collection_window(target))
}

// Called on the dedicated blocking writer. Reads wake it immediately.
// Every deadline is relative to the first dequeue, never the last arrival.
fn receive_until(queue: &mut mpsc::Receiver<Job>, deadline: tokio::time::Instant) -> Option<Job> {
    if tokio::time::Instant::now() >= deadline {
        return None;
    }
    tokio::runtime::Handle::current().block_on(async {
        tokio::time::timeout_at(deadline, queue.recv())
            .await
            .ok()
            .flatten()
    })
}

fn run_writer(mut engine: Engine, mut queue: mpsc::Receiver<Job>, coalesce: bool) {
    let limit = queue.max_capacity().min(shanraq_recovery::MAX_GROUP);
    let mut pending = Vec::with_capacity(limit);
    let mut previous: Option<(tokio::time::Instant, usize)> = None;
    let mut probe = BurstProbe::for_writer(coalesce, limit);
    while let Some(first) = queue.blocking_recv() {
        let ready = 1 + queue.len();
        let recent = previous
            .filter(|(stamp, _)| stamp.elapsed() < WINDOW)
            .map_or(0, |(_, size)| size);
        let target = if coalesce {
            gather_target(recent, ready, limit)
        } else {
            0
        };
        let post = matches!(first.action, Action::Post { .. });
        let learning = probe.begin(recent, post);
        let started = (target > 0 || learning).then(tokio::time::Instant::now);
        let budget = if coalesce {
            limit
        } else {
            drain_budget(ready, limit)
        };
        let mut next = Some(first);
        for _ in 0..budget {
            let Some(job) = next.take().or_else(|| queue.try_recv().ok()).or_else(|| {
                let wait = collection_wait(learning, pending.len(), target, limit)?;
                receive_until(&mut queue, started? + wait)
            }) else {
                break;
            };
            if job.tx.is_closed() {
                continue;
            }
            if matches!(job.action, Action::Post { .. }) {
                pending.push(job);
                continue;
            }
            flush(&mut engine, &mut pending, &queue);
            if job.tx.is_closed() {
                break;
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
            break;
        }
        let demand = flush(&mut engine, &mut pending, &queue);
        probe.observe(post, demand);
        previous = (coalesce && demand >= 4).then(|| (tokio::time::Instant::now(), demand));
    }
}

// Sample before waking the clients. A closed-loop client cannot yet have
// enqueued its next payment, so a backlog here represents additional demand.
// Never wait on a tiny group just because another job is queued.
fn burst_demand(group: usize, queued: usize, limit: usize) -> usize {
    if group < 4 {
        0
    } else {
        (group + queued).min(limit)
    }
}

fn flush(engine: &mut Engine, pending: &mut Vec<Job>, queue: &mpsc::Receiver<Job>) -> usize {
    // Cancellation during collection is still before admission. Once we
    // enter submit_group every result must be resolved, even on disconnect.
    pending.retain(|job| !job.tx.is_closed());
    if pending.is_empty() {
        return 0;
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
    let demand = burst_demand(pending.len(), queue.len(), queue.max_capacity());
    for (job, reply) in pending.drain(..).zip(replies) {
        let _ = job.tx.send(reply);
    }
    demand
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
    fn collection_wait_is_bounded_and_requires_live_posts() {
        for limit in [64, 128] {
            assert_eq!(collection_wait(true, 0, 0, limit), None);
            assert_eq!(collection_wait(false, 1, 0, limit), None);
            assert_eq!(collection_wait(false, 4, 4, limit), None);
            assert_eq!(collection_wait(false, 3, 64, limit), Some(WINDOW));
            assert_eq!(collection_wait(true, 1, 0, limit).unwrap().as_micros(), 750);
            assert_eq!(collection_wait(true, 2, 0, limit), Some(WINDOW * 2));
            assert_eq!(collection_wait(true, 15, 0, limit), Some(WINDOW * 2));
            assert_eq!(
                collection_wait(true, 16, 0, limit),
                Some(collection_window(limit) * 2)
            );
            assert_eq!(collection_wait(true, limit, 0, limit), None);
        }
    }

    #[test]
    fn probes_require_a_grouped_128_session_writer_and_explicit_opt_in() {
        for (grouped, limit) in [(false, 64), (true, 64), (false, 128), (true, 128)] {
            let mut probe = BurstProbe::for_writer(grouped, limit);
            let eligible = cfg!(feature = "burst-start") && grouped && limit == 128;
            assert_eq!(probe.begin(0, true), eligible);
            probe.observe(true, limit);
            assert_eq!(probe.begin(0, true), eligible);
        }
    }

    #[test]
    fn sparse_posts_disarm_probes_until_another_real_group() {
        let mut probe = BurstProbe::new(true);
        assert!(!probe.begin(0, false));
        probe.observe(false, 0);
        assert!(probe.begin(0, true));
        probe.observe(true, 0);
        assert!(!probe.begin(0, true));
        probe.observe(true, 4);
        assert!(probe.begin(0, true));
        assert!(!probe.begin(4, true));
        probe.observe(true, 0);
        assert!(!probe.begin(0, true));
        let mut off = BurstProbe::new(false);
        off.observe(true, 128);
        assert!(!off.begin(0, true));
    }

    #[test]
    fn only_large_recent_targets_extend_regular_collection() {
        for n in 1..=crate::BURST_LIMIT {
            let ms = if n <= 64 { 2 } else { 4 };
            assert_eq!(collection_window(n).as_millis(), ms);
            assert_eq!(collection_window(gather_target(n, 1, 64)), WINDOW);
        }
        assert_eq!(gather_target(0, 1, 128), 0);
        assert_eq!(collection_window(gather_target(82, 1, 128)), WINDOW * 2);
    }

    #[test]
    fn burst_target_includes_backlog_once_and_respects_capacity() {
        assert_eq!(burst_demand(3, 90, 128), 0);
        assert_eq!(burst_demand(82, 46, 128), 128);
        assert_eq!(burst_demand(82, 100, 128), 128);
        assert_eq!(burst_demand(52, 12, 64), 64);
        assert_eq!(burst_demand(45, 0, 128), 45);
        assert_eq!(gather_target(burst_demand(82, 46, 128), 46, 128), 128);
        assert_eq!(gather_target(burst_demand(20, 0, 128), 1, 128), 20);
    }

    #[test]
    fn coalescing_needs_a_burst_and_tracks_uneven_groups() {
        for n in 1..4 {
            assert_eq!(gather_target(0, n, 64), 0);
        }
        assert_eq!(gather_target(0, 15, 64), 16);
        assert_eq!(gather_target(11, 1, 64), 11);
        assert_eq!(gather_target(11, 17, 64), 32);
        assert_eq!(gather_target(64, 1, 64), 64);
        assert_eq!(gather_target(64, 65, 64), 64);
        assert_eq!(gather_target(0, 64, 128), 64);
        assert_eq!(gather_target(64, 65, 128), 128);
        assert_eq!(gather_target(115, 1, 128), 115);
    }

    #[tokio::test]
    async fn deadline_leaves_late_messages_for_the_next_drain() {
        let (send, mut queue) = mpsc::channel(8);
        let (tx, _rx) = oneshot::channel();
        send.try_send(Job {
            #[cfg(feature = "latency-profile")]
            submitted: std::time::Instant::now(),
            token: None,
            action: Action::Balances,
            tx,
        })
        .unwrap();
        tokio::task::spawn_blocking(move || {
            assert!(receive_until(&mut queue, tokio::time::Instant::now()).is_none());
            assert!(matches!(queue.try_recv().unwrap().action, Action::Balances));
            assert!(receive_until(&mut queue, tokio::time::Instant::now() + WINDOW).is_none());
            drop(send);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn burst_preserves_read_fences_roles_and_cancellation() {
        let operator = "ab".repeat(32);
        let reader = "cd".repeat(32);
        let grants = vec![
            Grant::new(
                "op",
                Role::Operator {
                    from: A.into(),
                    to: B.into(),
                },
                &operator,
            )
            .unwrap(),
            Grant::new("reader", Role::Reader, &reader).unwrap(),
        ];
        let service = shanraq_security::Service::new(&opening(), 64, grants, 64).unwrap();
        let engine = Engine::new(service, &[("SNAAKZK0", A), ("SNBBKZK0", B)]).unwrap();
        let (send, queue) = mpsc::channel(64);
        let add = |token: &str, action| {
            let (tx, rx) = oneshot::channel();
            send.try_send(Job {
                #[cfg(feature = "latency-profile")]
                submitted: std::time::Instant::now(),
                token: Some(token.to_owned()),
                action,
                tx,
            })
            .unwrap();
            rx
        };
        let post = |id: &str| Action::Post {
            xml: false,
            body: Ok(Bytes::from(
                serde_json::to_vec(&json!({
                    "id":id,"from":A,"to":B,"currency":"KZT","amount_minor":1
                }))
                .unwrap(),
            )),
        };
        // Exercise the same pre-delivery estimate as the real writer.
        // A cancelled caller must not contribute to the admitted group.
        let mut staged = Vec::new();
        let mut waiters = Vec::new();
        for _ in 0..5 {
            let (tx, rx) = oneshot::channel();
            waiters.push(rx);
            staged.push(Job {
                #[cfg(feature = "latency-profile")]
                submitted: std::time::Instant::now(),
                token: Some(reader.clone()),
                action: post("DENIED"),
                tx,
            });
        }
        drop(waiters.pop());
        let first = add(&operator, post("ONE"));
        drop(add(&operator, post("CANCELLED")));
        let denied = add(&reader, post("DENIED"));
        let read = add(&reader, Action::Balances);
        let retry = add(&operator, post("ONE"));
        let second = add(&operator, post("TWO"));
        let last = add(&reader, Action::Balances);
        let mut engine = engine;
        assert_eq!(flush(&mut engine, &mut staged, &queue), 4 + 7);
        for waiter in waiters {
            assert_eq!(waiter.await.unwrap().status(), StatusCode::FORBIDDEN);
        }
        drop(send);
        let writer = tokio::task::spawn_blocking(move || run_writer(engine, queue, true));
        let postings = async |response: Reply| {
            let buf = response.into_body().collect().await.unwrap().to_bytes();
            serde_json::from_slice::<serde_json::Value>(&buf).unwrap()["postings"]
                .as_u64()
                .unwrap()
        };
        assert_eq!(first.await.unwrap().status(), StatusCode::CREATED);
        assert_eq!(denied.await.unwrap().status(), StatusCode::FORBIDDEN);
        assert_eq!(postings(read.await.unwrap()).await, 1);
        assert_eq!(retry.await.unwrap().status(), StatusCode::OK);
        assert_eq!(second.await.unwrap().status(), StatusCode::CREATED);
        assert_eq!(postings(last.await.unwrap()).await, 2);
        writer.await.unwrap();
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
