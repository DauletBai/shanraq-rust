//! One process per entrant. Only the loopback benchmark client has credentials.
#![forbid(unsafe_code)]
use actix_web::{App, HttpRequest, HttpResponse, HttpServer, web};
use axum::{
    Router,
    body::Body,
    routing::{get, post},
};
use http_body_util::{BodyExt, Full};
use hyper::{Request, Response, body::Bytes, server::conn::http1, service::service_fn};
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use shanraq_http::{
    CONNECTIONS,
    api::{Reply, Route, Sandbox},
    native,
};
use std::{
    convert::Infallible,
    env, io,
    net::{Ipv4Addr, TcpListener},
    sync::OnceLock,
    time::Duration,
};
use tokio::task::JoinSet;

static SERVICE: OnceLock<Sandbox> = OnceLock::new();

async fn handle(route: Route, req: Request<Body>) -> Reply {
    if let Some(app) = SERVICE.get() {
        return app.dispatch(route, req).await.unwrap();
    }
    fixture(route, req.method().as_str(), req.uri().path())
}

fn fixture(route: Route, method: &str, path: &str) -> Reply {
    // Dynamic, public fixture only. No access to the payment service in this process.
    let id = if matches!(route, Route::Receipt) && method == "GET" {
        path.strip_prefix("/v1/receipts/")
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|n| *n > 0)
    } else {
        None
    };
    #[derive(serde::Serialize)]
    struct Receipt {
        sequence: u32,
        amount_minor: u32,
        currency: &'static str,
    }
    let (status, data) = match id {
        Some(id) => (
            200,
            Bytes::from(
                serde_json::to_vec(&Receipt {
                    sequence: id,
                    amount_minor: id % 100,
                    currency: "KZT",
                })
                .unwrap(),
            ),
        ),
        None => (400, Bytes::from_static(br#"{"error":"invalid sequence"}"#)),
    };
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("cache-control", "no-store")
        .header("x-content-type-options", "nosniff")
        .body(Full::new(data))
        .unwrap()
}

async fn receipt(req: Request<Body>) -> Reply {
    handle(Route::Receipt, req).await
}
async fn payment(req: Request<Body>) -> Reply {
    handle(Route::Transfer, req).await
}
async fn balances(req: Request<Body>) -> Reply {
    handle(Route::Balances, req).await
}

const GET: &str = "/v1/receipts/{id}";
const POST: &str = "/v1/transfers";
const BAL: &str = "/v1/balances";

fn router(kind: &str) -> Option<Router> {
    match kind {
        "laravel" => Some(
            laravel::Application::configure()
                .replace_env(laravel::config::Env::from_iter([(
                    "APP_URL",
                    "http://127.0.0.1",
                )]))
                // Matched bare routes. The shared payment handler owns authorization,
                // host checks and audit. This is not the Laravel web stack.
                .with_middleware(|m, _| m.global = laravel::http::MiddlewareGroup::new())
                .with_routing(|routing, _| {
                    routing.routes(|r| {
                        r.get(GET, receipt);
                        r.post(POST, payment);
                        r.get(BAL, balances);
                    });
                })
                .create()
                .into_router(),
        ),
        "axum" => Some(
            Router::new()
                .route(GET, get(receipt))
                .route(POST, post(payment))
                .route(BAL, get(balances)),
        ),
        "hyper" | "shanraq" | "native" => None,
        _ => panic!("unknown adapter"),
    }
}

// Actix uses a different HTTP type family. Preserve repeated headers and the
// original URI, including the query, when crossing the common service boundary.
async fn bridge(route: Route, req: HttpRequest, data: Bytes) -> HttpResponse {
    let response = if SERVICE.get().is_none() {
        fixture(route, req.method().as_str(), req.path())
    } else {
        let mut builder = Request::builder()
            .method(req.method().as_str())
            .uri(req.uri().to_string());
        for (name, value) in req.headers() {
            builder = builder.header(name.as_str(), value.as_bytes());
        }
        let Ok(request) = builder.body(Body::from(data)) else {
            return HttpResponse::BadRequest().finish();
        };
        handle(route, request).await
    };
    let (parts, body) = response.into_parts();
    let mut reply =
        HttpResponse::build(actix_web::http::StatusCode::from_u16(parts.status.as_u16()).unwrap());
    for (name, value) in &parts.headers {
        reply.append_header((name.as_str(), value.to_str().unwrap()));
    }
    reply.body(body.collect().await.unwrap().to_bytes())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let kind = env::var("CROSS_ADAPTER").unwrap();
    let mode = env::var("CROSS_MODE").unwrap_or_default();
    let persistent = mode == "keep";
    let limit = if persistent && env::var("CROSS_BURST").as_deref() == Ok("128") {
        shanraq_http::BURST_LIMIT
    } else if matches!(mode.as_str(), "keep" | "close") {
        shanraq_http::SESSION_LIMIT
    } else {
        CONNECTIONS
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    match env::var("CROSS_PROFILE").unwrap().as_str() {
        "payment" => assert!(
            SERVICE
                .set(Sandbox::with_connection_limit(addr, limit).map_err(io::Error::other)?)
                .is_ok()
        ),
        "json" => {}
        _ => panic!("unknown profile"),
    }
    if kind == "actix" {
        let server = HttpServer::new(|| {
            App::new()
                .app_data(web::PayloadConfig::new(1024))
                .route(GET, web::get().to(|r, b| bridge(Route::Receipt, r, b)))
                .route(POST, web::post().to(|r, b| bridge(Route::Transfer, r, b)))
                .route(BAL, web::get().to(|r, b| bridge(Route::Balances, r, b)))
        })
        .workers(1)
        .max_connections(limit)
        .keep_alive(if persistent {
            actix_web::http::KeepAlive::Timeout(Duration::from_secs(4))
        } else {
            actix_web::http::KeepAlive::Disabled
        })
        .disable_signals()
        .listen(listener)?
        .run();
        println!("http://{addr}");
        return server.await;
    }
    let routes = router(&kind);
    let shanraq = kind == "shanraq";
    let use_native = kind == "native";
    let mut idle = Vec::new();
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let mut tasks = JoinSet::<Option<native::Buffer>>::new();
    println!("http://{addr}");
    loop {
        tokio::select! {
            Some(done)=tasks.join_next(), if !tasks.is_empty()=>if let Some(buf)=done.map_err(io::Error::other)? {idle.push(buf)},
            client=listener.accept(),if tasks.len()<limit=>{
                let (socket,_)=client?;
                socket.set_nodelay(true)?;
                if use_native {
                    let mut buffer=idle.pop().unwrap_or_default();
                    tasks.spawn(async move{
                        let run=native::serve_session(socket,&mut buffer,persistent,|route,req|handle(route,req.map(Body::new)));
                        let _=tokio::time::timeout(Duration::from_secs(4),run).await;
                        buffer.clear();
                        Some(buffer)
                    });
                    continue;
                }
                let routes=routes.clone();
                tasks.spawn(async move{
                    let mut http=http1::Builder::new();
                    http.keep_alive(persistent).max_headers(32).max_buf_size(8192);
                    let io=TokioIo::new(socket);
                    let run=async move {
                        if let Some(routes)=routes{
                            let _=http.serve_connection(io,TowerToHyperService::new(routes)).await;
                        } else {
                            let _=http.serve_connection(io,service_fn(move |req: Request<hyper::body::Incoming>|async move{
                                let path=req.uri().path();
                                let route=if shanraq {Route::resolve(path)} else {
                                    match path {
                                        POST=>Route::Transfer,
                                        BAL=>Route::Balances,
                                        s if s.starts_with("/v1/receipts/")=>Route::Receipt,
                                        _=>Route::Unknown,
                                    }
                                };
                                Ok::<_,Infallible>(handle(route,req.map(Body::new)).await)
                            })).await;
                        }
                    };
                    let _=tokio::time::timeout(Duration::from_secs(4),run).await;
                    None
                });
            }
        }
    }
}
