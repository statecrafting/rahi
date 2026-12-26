//! The address rauthy is told, against a forging client (spec 061).
//!
//! rauthy counts failed logins and blacklists per client address, and with
//! `PROXY_MODE` it reads that address from `X-Real-IP` or `X-Forwarded-For`,
//! believed from its trusted loopback peer (this proxy). These tests pin
//! what the proxy sends upstream: the client's own copies of those headers
//! never travel, and exactly one `X-Real-IP` is written, equal to the
//! address rahi itself observed under `RAHI_TRUSTED_PROXY_HOPS`.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::any;
use axum::{Json, Router};
use rahi_idp::{IdpConfig, Proxy, proxy_router};
use rahi_types::Config;
use serde_json::json;
use tower::ServiceExt as _;

/// A stub rauthy that echoes the request headers it saw as JSON.
fn upstream() -> Router {
    Router::new().fallback(any(|request: Request| async move {
        let headers = header_map(request.headers());
        Json(json!({ "headers": headers })).into_response()
    }))
}

fn header_map(headers: &HeaderMap) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for (name, value) in headers {
        out.insert(
            name.as_str().to_owned(),
            json!(value.to_str().unwrap_or_default()),
        );
    }
    serde_json::Value::Object(out)
}

/// A stub upstream, listening on a free loopback port.
struct Served {
    addr: SocketAddr,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn serve(app: Router) -> Served {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a free port");
    let addr = listener.local_addr().expect("its address");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Served { addr, handle }
}

/// A proxy over the stub, with `hops` trusted proxies declared.
fn proxy(rauthy_addr: SocketAddr, hops: u8) -> Proxy {
    let addr = rauthy_addr.to_string();
    let hops = hops.to_string();
    let env = BTreeMap::from([
        ("RAHI_PUBLIC_URL", "https://cell.example.com"),
        ("RAHI_RAUTHY_ADDR", addr.as_str()),
        ("RAHI_TRUSTED_PROXY_HOPS", hops.as_str()),
    ]);
    let config = Config::from_env(&env).expect("the fixture environment");
    Proxy::new(&IdpConfig::derive(&config, "hello-cell").expect("derives")).expect("builds")
}

/// Send `request` through `router` and return what the upstream echoed.
async fn seen(router: &Router, request: Request<Body>) -> (StatusCode, serde_json::Value) {
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("the router is infallible");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the body is readable");
    let seen: serde_json::Value = serde_json::from_slice(&bytes).expect("the answer is JSON");
    (status, seen["headers"].clone())
}

fn with_peer(mut request: Request<Body>, peer: &str) -> Request<Body> {
    let addr: SocketAddr = peer.parse().expect("a socket address");
    request.extensions_mut().insert(ConnectInfo(addr));
    request
}

/// B-1: a client's own `X-Real-IP` and `X-Forwarded-For` never reach rauthy.
/// B-2: the TCP peer is sent instead, so a forged header cannot pick the
/// address rauthy blacklists.
#[tokio::test]
async fn a_forged_client_address_does_not_reach_rauthy() {
    let stub = serve(upstream()).await;
    let router = proxy_router(proxy(stub.addr, 0));

    let request = with_peer(
        Request::builder()
            .uri("/auth/v1/version")
            .header("x-real-ip", "9.9.9.9")
            .header("x-forwarded-for", "8.8.8.8")
            .body(Body::empty())
            .expect("a well-formed request"),
        "203.0.113.5:4444",
    );
    let (status, headers) = seen(&router, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["x-real-ip"], "203.0.113.5",
        "rauthy is told the address rahi observed, not the forged one"
    );
    assert!(
        headers.get("x-forwarded-for").is_none(),
        "the client's X-Forwarded-For does not travel"
    );
}

/// B-2: with no proxy declared and no header, the TCP peer is sent, so one
/// client's failed logins cannot blacklist rauthy's loopback peer (every
/// client) for the whole cell.
#[tokio::test]
async fn the_tcp_peer_is_sent_when_no_proxy_is_declared() {
    let stub = serve(upstream()).await;
    let router = proxy_router(proxy(stub.addr, 0));

    let request = with_peer(
        Request::builder()
            .uri("/auth/v1/oidc/token")
            .body(Body::empty())
            .expect("a well-formed request"),
        "198.51.100.7:5555",
    );
    let (_status, headers) = seen(&router, request).await;

    assert_eq!(headers["x-real-ip"], "198.51.100.7");
}

/// B-2: behind one trusted proxy the client is the entry the proxy appended,
/// read from the right. A client that prepends a forged entry shifts
/// nothing.
#[tokio::test]
async fn the_client_is_read_from_the_right_behind_a_trusted_proxy() {
    let stub = serve(upstream()).await;
    let router = proxy_router(proxy(stub.addr, 1));

    let request = with_peer(
        Request::builder()
            .uri("/auth/v1/version")
            // The client forged "9.9.9.9"; the trusted proxy appended the
            // address it saw. One hop from the right is the real client.
            .header("x-forwarded-for", "9.9.9.9, 203.0.113.9")
            .body(Body::empty())
            .expect("a well-formed request"),
        "10.0.0.1:6666",
    );
    let (_status, headers) = seen(&router, request).await;

    assert_eq!(
        headers["x-real-ip"], "203.0.113.9",
        "the from-the-right read ignores the forged left entry and the peer"
    );
    assert!(headers.get("x-forwarded-for").is_none());
}

/// B-3: no connection info and no trusted header means no address is written;
/// rauthy falls back to its own loopback peer. The one residual shared
/// bucket, and the only case a test without a peer exercises.
#[tokio::test]
async fn no_peer_and_no_trusted_header_sends_no_address() {
    let stub = serve(upstream()).await;
    let router = proxy_router(proxy(stub.addr, 0));

    let request = Request::builder()
        .uri("/auth/v1/version")
        .header("x-real-ip", "9.9.9.9")
        .body(Body::empty())
        .expect("a well-formed request");
    let (_status, headers) = seen(&router, request).await;

    assert!(
        headers.get("x-real-ip").is_none(),
        "the forged header is dropped and nothing is put in its place"
    );
}
