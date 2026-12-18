//! Loopback-only synthetic settlement service with optional file-backed voters.
#[cfg(feature = "cluster")]
use shanraq_http::cluster;
use shanraq_http::{CONNECTIONS, api, local, native};

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use std::{io, net::Ipv4Addr, time::Duration};
use tokio::{net::TcpListener, task::JoinSet, time::timeout};

const LIFETIME: Duration = Duration::from_secs(4);

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    #[cfg(feature = "cluster")]
    if std::env::args_os().nth(1).is_some_and(|s| s == "--voter") {
        return cluster::serve().map_err(io::Error::other);
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--snapshot")
    {
        return local::export();
    }
    let use_native = match std::env::var("SHANRAQ_HTTP_ENGINE").as_deref() {
        Ok("native") => true,
        Ok("hyper") | Err(std::env::VarError::NotPresent) => false,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected native or hyper",
            ));
        }
    };
    let persistent = match std::env::var("SHANRAQ_HTTP_KEEP_ALIVE").as_deref() {
        Ok("1") => true,
        Ok("0") | Err(std::env::VarError::NotPresent) => false,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "SHANRAQ_HTTP_KEEP_ALIVE must be 0 or 1",
            ));
        }
    };
    let limit = match (
        persistent,
        std::env::var("SHANRAQ_HTTP_MAX_SESSIONS").as_deref(),
    ) {
        (false, Err(std::env::VarError::NotPresent)) => CONNECTIONS,
        (true, Err(std::env::VarError::NotPresent) | Ok("64")) => shanraq_http::SESSION_LIMIT,
        (true, Ok("128")) => shanraq_http::BURST_LIMIT,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "SHANRAQ_HTTP_MAX_SESSIONS requires keep-alive and either 64 or 128",
            ));
        }
    };
    let mut idle = Vec::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let app = api::Sandbox::with_connection_limit(address, limit).map_err(io::Error::other)?;
    let mut tasks = JoinSet::<Option<native::Buffer>>::new();
    let stop = tokio::signal::ctrl_c();
    tokio::pin!(stop);
    println!("http://{address}");
    loop {
        tokio::select! {
            result = &mut stop => {
                result?;
                break;
            }
            Some(result) = tasks.join_next(), if !tasks.is_empty() => {
                if let Some(buf)=result.map_err(io::Error::other)? {idle.push(buf)}
            }
            client = listener.accept(), if tasks.len() < limit => {
                let (stream, _) = client?;
                stream.set_nodelay(true)?;
                let sandbox = app.clone();
                if use_native {
                    let mut buffer=idle.pop().unwrap_or_default();
                    tasks.spawn(async move {
                        let service = &sandbox;
                        let run = native::serve_session(stream, &mut buffer, persistent, |route, req| async move {
                            service.dispatch(route, req).await.unwrap()
                        });
                        let _=timeout(LIFETIME,run).await;
                        buffer.clear();
                        Some(buffer)
                    });
                    continue;
                }
                tasks.spawn(async move {
                    // One absolute deadline also bounds idle and busy keep-alive sockets.
                    let connection = http1::Builder::new()
                        .keep_alive(persistent)
                        .max_headers(32)
                        .max_buf_size(8192)
                        .serve_connection(TokioIo::new(stream), service_fn(|req| sandbox.handle(req)));
                    // A timeout or protocol error closes only this connection.
                    let _ = timeout(LIFETIME, connection).await;
                    None
                });
            }
        }
    }
    drop(listener);
    while let Some(result) = tasks.join_next().await {
        result.map_err(io::Error::other)?;
    }
    #[cfg(feature = "latency-profile")]
    println!("{}", shanraq_http::latency::snapshot());
    Ok(())
}
