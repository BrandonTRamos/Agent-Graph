// Dedicated inbound HTTP listener. No Operation decoder, desktop identity,
// client grants or control socket are exposed here.
use super::{rules::Subscription, *};
use agent_graph_api::Source;
use anyhow::Context;
use http_body_util::{BodyExt, Empty, Limited};
use hyper::{
    Request, Response, StatusCode as Code,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use std::{
    convert::Infallible,
    fs,
    net::SocketAddr,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    time::Duration,
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    listen: SocketAddr,
    routes: Vec<Route>,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Route {
    source: Source,
    trigger: String,
    secret: String,
}

pub(crate) async fn listen(service: Arc<Service>) -> Result<()> {
    let path = agent_graph_api::state_dir()?.join("webhooks.json");
    if !path.exists() {
        return Ok(());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.mode() & 0o077 == 0,
        "Private webhook configuration required"
    );
    let cfg: Config = serde_json::from_reader(file)?;
    ensure!(
        cfg.listen.ip().is_loopback() && cfg.listen.port() != 0,
        "Expected loopback address"
    );
    let mut keys = std::collections::HashSet::new();
    for r in &cfg.routes {
        ensure!(
            r.secret.len() >= 32
                && r.secret.bytes().all(|b| b.is_ascii_graphic())
                && keys.insert(&r.secret),
            "Use a unique random secret per Trigger"
        );
    }
    let routes = Arc::new(cfg.routes);
    let listener = TcpListener::bind(cfg.listen).await?;
    tokio::spawn(async move {
        let slots = Arc::new(tokio::sync::Semaphore::new(16));
        while let Ok((socket, _)) = listener.accept().await {
            let Ok(slot) = slots.clone().try_acquire_owned() else {
                continue;
            };
            let routes = routes.clone();
            let service = service.clone();
            tokio::spawn(async move {
                let _slot = slot;
                let handler = service_fn(move |request| {
                    let service = service.clone();
                    let routes = routes.clone();
                    async move {
                        let status = receive(service, &routes, request).await;
                        let mut response = Response::new(Empty::<Bytes>::new());
                        *response.status_mut() = status;
                        Ok::<_, Infallible>(response)
                    }
                });
                let _ = tokio::time::timeout(
                    Duration::from_secs(10),
                    http1::Builder::new()
                        .keep_alive(false)
                        .serve_connection(TokioIo::new(socket), handler),
                )
                .await;
            });
        }
    });
    Ok(())
}

async fn receive(service: Arc<Service>, routes: &[Route], req: Request<Incoming>) -> Code {
    if req.method() != "POST" || req.uri() != "/events" {
        return Code::NOT_FOUND;
    }
    let header = |name: &str| req.headers().get(name).and_then(|h| h.to_str().ok());
    let Some(token) = header("authorization").and_then(|s| s.strip_prefix("Bearer ")) else {
        return Code::UNAUTHORIZED;
    };
    let Some(route) = routes
        .iter()
        .find(|r| bool::from(r.secret.as_bytes().ct_eq(token.as_bytes())))
        .cloned()
    else {
        return Code::UNAUTHORIZED;
    };
    let Some(delivery) = header("x-delivery-id").filter(|d| !d.is_empty() && d.len() <= 128) else {
        return Code::BAD_REQUEST;
    };
    if header("content-type").and_then(|v| v.split(';').next()) != Some("application/json") {
        return Code::UNSUPPORTED_MEDIA_TYPE;
    }
    let key = workflow::revision(delivery.as_bytes());
    let Ok(body) = Limited::new(req.into_body(), 65536).collect().await else {
        return Code::PAYLOAD_TOO_LARGE;
    };
    let Ok(event) = serde_json::from_slice::<Value>(&body.to_bytes()) else {
        return Code::BAD_REQUEST;
    };
    if !event.is_object() || event.to_string().contains(&route.secret) {
        return Code::BAD_REQUEST;
    }
    tokio::task::spawn_blocking(move || deliver(&service, route, key, event))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(Code::BAD_REQUEST)
}

fn deliver(service: &Service, route: Route, key: String, event: Value) -> Result<Code> {
    let _read = service.permissions.read().unwrap();
    let (id,data):(i64,String)=service.store.lock().unwrap().0.query_row(
        "SELECT id,data FROM subscriptions WHERE source=? AND json_extract(data,'$.rule.kind')='webhook' AND json_extract(data,'$.rule.id')=?",
        (serde_json::to_string(&route.source)?,route.trigger),|r|Ok((r.get(0)?,r.get(1)?))).context("Route disabled")?;
    let sub: Subscription = serde_json::from_str(&data)?;
    let Some(inputs) = rules::map(&sub.rule, &event)? else {
        return Ok(Code::NO_CONTENT);
    };
    let snapshot = workflow::capture(route.source, inputs, None)?;
    let mut store = service.store.lock().unwrap();
    let tx = store.0.transaction()?;
    rules::check(&tx, id, &snapshot)?;
    if tx.execute("INSERT OR IGNORE INTO deliveries VALUES (?,?)", (id, key))? == 0 {
        return Ok(Code::NO_CONTENT);
    }
    sub.deliver(&tx, id, &event)?;
    tx.commit()?;
    service.changes.send_replace(());
    Ok(Code::ACCEPTED)
}
