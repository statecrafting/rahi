//! Spec 078 AC-4: in a cell `serve` composes without an identity provider,
//! the client name reader is there and answers `CouldNotAsk`.
//!
//! As in spec 047's suite, this test binary is the fixture: a child started
//! through `stop_fixture::Node` composes [`NamingCell`]. Its key set holds an
//! API key, so the answer comes from the missing provider and not from a
//! missing key.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

mod stop_fixture;

use std::time::Duration;

use axum::Router;
use axum::routing::get;
use rahi_cli::{Cell, EmptyCell};
use rahi_edge::{AppState, Route, RouteClass};
use rahi_idp::ClientNames;
use rahi_store::Migration;
use stop_fixture::{FIXTURE_VERB, Node, READY_BUDGET, http_get};

const NAME_PATH: &str = "/api/name";

struct NamingCell;

impl Cell for NamingCell {
    fn manifest() -> &'static str {
        EmptyCell::MANIFEST
    }

    fn migrations() -> &'static [Migration] {
        EmptyCell::migrations()
    }

    fn routes(state: AppState) -> Router {
        let names = state.extension::<ClientNames>();
        Router::new().route(
            NAME_PATH,
            get(move || {
                let names = names.clone();
                async move {
                    match names {
                        Some(names) => format!("{:?}", names.name_of("dyn$somebody").await),
                        None => "no reader".to_owned(),
                    }
                }
            }),
        )
    }

    fn exposed() -> Vec<Route> {
        vec![Route::new(NAME_PATH, RouteClass::Public)]
    }
}

#[test]
fn fixture_cell() {
    let Ok(verb) = std::env::var(FIXTURE_VERB) else {
        return;
    };
    let args: Vec<String> = verb.split_whitespace().map(str::to_owned).collect();
    std::process::exit(rahi_cli::run_with::<NamingCell>(
        &args,
        &rahi_cli::process_env(),
    ));
}

#[test]
fn a_cell_without_an_identity_provider_has_the_reader() {
    let node = Node::new();
    let migrated = node.run("migrate");
    assert_eq!(migrated.code, Some(0), "migrate\n{}", migrated.logs());
    let mut cell = node.spawn("serve");
    node.wait_ready(&mut cell, READY_BUDGET);

    let (status, body) = http_get(&node.listen, NAME_PATH).unwrap();
    assert_eq!((status, body.as_str()), (200, "CouldNotAsk"));

    cell.sigterm();
    let finished = cell.wait(Duration::from_secs(60));
    assert_eq!(finished.code, Some(0), "{}", finished.logs());
    assert!(
        !finished.stderr.contains("client names"),
        "nobody to ask is not a failure (B-10): {}",
        finished.logs()
    );
}
