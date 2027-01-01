//! Spec 078 AC-1 to AC-3: the client name lookup against a stub Rauthy.
//!
//! The stub answers by the id it is asked for, and counts. What needs a test
//! clock or a longer bound (how long an answer is kept, a full cache, and the
//! shared call) is in the module's own tests.

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rahi_idp::{ClientName, ClientNames};
use serde_json::json;

use common::{Served, serve};

const API_KEY: &str = "rahi-cell$0123456789";

struct Rauthy {
    served: Served,
    asked: Arc<AtomicUsize>,
}

impl Rauthy {
    async fn new() -> Self {
        let asked = Arc::new(AtomicUsize::new(0));
        // A fallback sees every path, so a question to a wrong one counts.
        let app = Router::new().fallback(answer).with_state(asked.clone());
        Self {
            served: serve(app).await,
            asked,
        }
    }

    fn names(&self) -> ClientNames {
        ClientNames::new(&self.served.base(), API_KEY).unwrap()
    }

    /// The answer for `id`, from a fresh reader each time. The 500 ms are
    /// real here, so a machine that stalls for longer may answer
    /// `CouldNotAsk` where `expected` is something else: that is asked again.
    async fn settled(&self, id: &str, expected: &ClientName) -> ClientName {
        for _ in 0..20 {
            let answer = self.names().name_of(id).await;
            if answer != ClientName::CouldNotAsk || *expected == ClientName::CouldNotAsk {
                return answer;
            }
        }
        ClientName::CouldNotAsk
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

fn not_found() -> Response {
    let body = json!({ "timestamp": 1, "error": "NotFound", "message": "No results found" });
    (StatusCode::NOT_FOUND, body.to_string()).into_response()
}

async fn answer(State(asked): State<Arc<AtomicUsize>>, uri: Uri, headers: HeaderMap) -> Response {
    asked.fetch_add(1, Ordering::SeqCst);
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if key != Some(&format!("API-Key {API_KEY}")) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(id) = uri.path().strip_prefix("/auth/v1/clients/") else {
        return (StatusCode::OK, "[]").into_response();
    };
    let named = |name: &str| json!({ "id": id, "name": name, "enabled": true }).to_string();
    match id {
        "dyn%24named" => {
            json!({ "id": "dyn$named", "name": " Trip\u{202E} Planner\n", "contacts": ["x"] })
                .to_string()
                .into_response()
        }
        "unnamed" => json!({ "id": id, "enabled": true })
            .to_string()
            .into_response(),
        "null" => json!({ "id": id, "name": null })
            .to_string()
            .into_response(),
        "blank" => named(" \u{200F}\t").into_response(),
        "unknown" => not_found(),
        "not-rauthys" => (StatusCode::NOT_FOUND, "<h1>404</h1>").into_response(),
        "other-error" => (
            StatusCode::NOT_FOUND,
            json!({ "timestamp": 1, "error": "Internal", "message": "" }).to_string(),
        )
            .into_response(),
        "forbidden" => StatusCode::FORBIDDEN.into_response(),
        "broken" => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        "garbled" => "{\"id\":".into_response(),
        "another" => json!({ "id": "somebody-else", "name": "Wrong" })
            .to_string()
            .into_response(),
        "too-long" => named(&"x".repeat(64 * 1024)).into_response(),
        "moved" => (
            StatusCode::TEMPORARY_REDIRECT,
            [(header::LOCATION, "/auth/v1/clients/unknown")],
        )
            .into_response(),
        "silent" => std::future::pending().await,
        _ => named("Any").into_response(),
    }
}

fn name(text: &str) -> ClientName {
    ClientName::Name(text.to_owned())
}

/// AC-1, B-2, B-3, B-8.
#[tokio::test]
async fn each_answer_of_rauthy_is_one_of_the_three() {
    let rauthy = Rauthy::new().await;
    for (id, expected) in [
        ("dyn$named", name("Trip Planner")),
        ("unnamed", ClientName::NoName),
        ("null", ClientName::NoName),
        ("blank", ClientName::NoName),
        ("unknown", ClientName::NoName),
        ("not-rauthys", ClientName::CouldNotAsk),
        ("other-error", ClientName::CouldNotAsk),
        ("forbidden", ClientName::CouldNotAsk),
        ("broken", ClientName::CouldNotAsk),
        ("garbled", ClientName::CouldNotAsk),
        ("another", ClientName::CouldNotAsk),
        ("too-long", ClientName::CouldNotAsk),
        ("moved", ClientName::CouldNotAsk),
    ] {
        assert_eq!(rauthy.settled(id, &expected).await, expected, "{id}");
    }

    let wrong_key = ClientNames::new(&rauthy.served.base(), "x$y").unwrap();
    assert_eq!(
        wrong_key.name_of("dyn$named").await,
        ClientName::CouldNotAsk
    );
}

/// AC-1: nobody listens, and nobody to ask.
#[tokio::test]
async fn a_dead_address_and_an_absent_rauthy_could_not_be_asked() {
    // Port 1 is never handed out, so nothing else can answer there.
    let dead = ClientNames::new("http://127.0.0.1:1", API_KEY).unwrap();
    assert_eq!(dead.name_of("dyn$named").await, ClientName::CouldNotAsk);
    assert_eq!(
        ClientNames::absent().name_of("dyn$named").await,
        ClientName::CouldNotAsk
    );
}

/// AC-2, B-4: what would address another route, or is over Rauthy's limit, is
/// never asked; the longest id is.
#[tokio::test]
async fn an_id_that_names_no_client_is_not_asked() {
    let rauthy = Rauthy::new().await;
    let names = rauthy.names();
    let over = "x".repeat(257);
    for id in ["", ".", "..", over.as_str()] {
        assert_eq!(names.name_of(id).await, ClientName::NoName, "{id:?}");
    }
    assert_eq!(rauthy.asked(), 0);
    let longest = "x".repeat(256);
    assert_eq!(rauthy.settled(&longest, &name("Any")).await, name("Any"));
}

/// AC-3, B-5: a Rauthy that accepts the question and never answers it.
#[tokio::test]
async fn a_rauthy_that_never_answers_is_given_up_on() {
    let rauthy = Rauthy::new().await;
    let names = rauthy.names();
    let asked = Instant::now();
    assert_eq!(names.name_of("silent").await, ClientName::CouldNotAsk);
    // Far above the 500 ms, so a loaded machine does not fail it.
    assert!(asked.elapsed() < Duration::from_secs(10));
}
