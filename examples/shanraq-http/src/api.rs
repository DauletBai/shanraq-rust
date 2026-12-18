use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Body, Bytes, Incoming},
    header::{self, HeaderValue},
};
use serde::Deserialize;
use serde_json::json;
use shanraq_iso20022::{Engine, MAX_XML};
use shanraq_ledger::LedgerError;
use shanraq_money::{Currency, Money};
use shanraq_runtime::Error as RuntimeError;
use shanraq_security::{Error, Grant, Instruction, Role, Service};
use std::sync::{Arc, Mutex};
use std::{convert::Infallible, net::SocketAddr};

const MAX_BODY: usize = 1024;
const MAX_POSTINGS: usize = 1024;
const A: &str = "BANK-A";
const B: &str = "BANK-B";
type Reply = Response<Full<Bytes>>;

#[derive(Clone)]
pub struct Sandbox {
    host: HeaderValue,
    service: Arc<Mutex<Engine>>,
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

fn failure(status: StatusCode, error: &str) -> Reply {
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

impl Sandbox {
    pub fn new(address: SocketAddr) -> Result<Self, Error> {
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
        let service = Service::new(
            &[(A, kzt(100_000)), (B, kzt(50_000))],
            MAX_POSTINGS,
            grants,
            1024,
        )?;
        let service = Engine::new(service, &[("SNAAKZK0", A), ("SNBBKZK0", B)])?;
        eprintln!(
            "Audit public key: {}",
            serde_json::to_string(&service.public_key()).expect("key bytes")
        );
        Ok(Self {
            host: HeaderValue::from_str(&address.to_string()).expect("numeric socket address"),
            service: Arc::new(Mutex::new(service)),
        })
    }

    fn access<T>(&self, f: impl FnOnce(&mut Engine) -> Result<T, Error>) -> Result<T, Error> {
        let mut service = self.service.lock().map_err(|_| Error::Unavailable)?;
        f(&mut service)
    }

    pub async fn handle(&self, req: Request<Incoming>) -> Result<Reply, Infallible> {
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
        let response = match req.uri().path() {
            "/healthz" if req.method() == Method::GET => {
                reply(StatusCode::OK, json!({"status":"ok","synthetic":true}))
            }
            "/v1/balances" if req.method() == Method::GET => {
                match self.access(|s| s.balances(bearer(headers), A, B)) {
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
            "/v1/audit" if req.method() == Method::GET => {
                match self.access(|s| s.export(bearer(headers))) {
                    Ok(report) => reply(StatusCode::OK, report),
                    Err(error) => rejected(error),
                }
            }
            "/v1/iso20022" if req.method() == Method::POST => {
                let (parts, body) = req.into_parts();
                let token = bearer(&parts.headers);
                let parsed = read_body(&parts.headers, body, "application/xml", MAX_XML).await;
                // Malformed transport bodies still pass through access control and audit.
                let bytes = parsed.as_deref().unwrap_or_default();
                match self.access(|s| s.submit(token, bytes)) {
                    Ok(report) => response(StatusCode::OK, "application/xml", report.xml),
                    Err(Error::Invalid) => parsed
                        .err()
                        .map(|(code, message)| failure(code, &message))
                        .unwrap_or_else(|| {
                            failure(
                                StatusCode::BAD_REQUEST,
                                "invalid pacs.009 profile or unknown institution",
                            )
                        }),
                    Err(e) => rejected(e),
                }
            }
            "/v1/transfers" if req.method() == Method::POST => {
                let (parts, body) = req.into_parts();
                let token = bearer(&parts.headers);
                let parsed = read_body(&parts.headers, body, "application/json", MAX_BODY).await;
                let payment = parsed
                    .as_ref()
                    .ok()
                    .and_then(|data| serde_json::from_slice::<Payment>(data).ok());
                let instruction =
                    payment
                        .as_ref()
                        .filter(|p| p.currency == "KZT")
                        .map(|p| Instruction {
                            id: p.id,
                            from: p.from,
                            to: p.to,
                            amount: kzt(p.amount_minor),
                        });
                match self.access(|s| s.transfer(token, instruction)) {
                    Ok(receipt) => reply(
                        if receipt.replayed {
                            StatusCode::OK
                        } else {
                            StatusCode::CREATED
                        },
                        json!({
                            "id":payment.expect("validated instruction").id,"sequence":receipt.sequence,"replayed":receipt.replayed,
                            "currency":"KZT","from_after_minor":receipt.from_after.minor_units(),
                            "to_after_minor":receipt.to_after.minor_units()
                        }),
                    ),
                    Err(Error::Invalid) => match parsed {
                        Err((code, message)) => failure(code, &message),
                        Ok(_) if payment.is_some() => {
                            failure(StatusCode::UNPROCESSABLE_ENTITY, "expected KZT")
                        }
                        Ok(_) => failure(StatusCode::BAD_REQUEST, "invalid transfer"),
                    },
                    Err(error) => rejected(error),
                }
            }
            path @ ("/v1/iso20022" | "/v1/transfers" | "/v1/balances" | "/v1/audit"
            | "/healthz") => {
                let mut response = failure(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
                let allowed = if matches!(path, "/v1/transfers" | "/v1/iso20022") {
                    "POST"
                } else {
                    "GET"
                };
                response
                    .headers_mut()
                    .insert(header::ALLOW, HeaderValue::from_static(allowed));
                response
            }
            _ => failure(StatusCode::NOT_FOUND, "unknown route"),
        };
        Ok(response)
    }
}

async fn read_body(
    headers: &hyper::HeaderMap,
    body: Incoming,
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
    if body
        .size_hint()
        .upper()
        .is_none_or(|size| size > limit as u64)
    {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("body exceeds {limit} bytes"),
        ));
    }
    Limited::new(body, limit)
        .collect()
        .await
        .map(|data| data.to_bytes())
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid request body".into()))
}
