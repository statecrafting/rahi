//! Liveness and readiness (spec 020 B-6).
//!
//! The two probes answer different questions and that difference is the whole
//! point. `/healthz` says the process is running its event loop: it touches
//! no dependency, so a store outage never restarts a container that is
//! perfectly able to serve again the moment the store returns. `/readyz` says
//! the cell can serve: it reads the store's health and the ledger's head, and
//! names the component that failed when it cannot.
//!
//! The harness (spec 033) waits on `/readyz` to know a cell is up rather than
//! merely listening, which is why the readiness answer touches the real
//! dependencies rather than a cached verdict.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use prometheus::{IntGaugeVec, Opts, Registry};
use rahi_types::Error;
use serde_json::json;

use crate::state::AppState;

/// The future a [`ReadinessCheck`] runs.
type CheckFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), Error>> + Send>>;

/// One more dependency `/readyz` re-reads on every call, registered by the
/// composer as an [`AppState`] extension (spec 043 B-8): a co-deployed
/// Rauthy that is up and unready fails the cell's readiness, and never ends
/// the process. The check is the real dependency's answer, never a cached
/// verdict.
#[derive(Clone)]
pub struct ReadinessCheck {
    component: &'static str,
    check: std::sync::Arc<dyn Fn() -> CheckFuture + Send + Sync>,
}

impl ReadinessCheck {
    /// A check named `component`, whose `Err` makes the cell not ready.
    pub fn new<F, Fut>(component: &'static str, check: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<(), Error>> + Send + 'static,
    {
        Self {
            component,
            check: std::sync::Arc::new(move || Box::pin(check())),
        }
    }

    /// The component a failure names.
    #[must_use]
    pub fn component(&self) -> &'static str {
        self.component
    }

    /// Run the check.
    ///
    /// # Errors
    ///
    /// The dependency's own error.
    pub async fn run(&self) -> Result<(), Error> {
        (self.check)().await
    }
}

impl std::fmt::Debug for ReadinessCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReadinessCheck")
            .field("component", &self.component)
            .finish_non_exhaustive()
    }
}

/// The most readiness checks a cell may declare (spec 073 B-5).
pub const MAX_CELL_CHECKS: usize = 16;

/// The longest name a cell's readiness check may have (spec 073 B-5).
const MAX_CELL_CHECK_NAME: usize = 48;

/// The components the chassis itself names in a readiness answer, which a
/// cell's check may not claim (spec 073 B-5).
const CHASSIS_COMPONENTS: [&str; 4] = ["store", "ledger", "rauthy", "identity"];

/// How long the cell's checks may take, all of them together (spec 073 B-4).
///
/// Half of the one second an HTTP probe waits where its manifest names no
/// `timeoutSeconds`, as the shipped ones do: a check that used the whole
/// second would fail the probe, and so take the cell out of service.
pub const CELL_CHECK_BUDGET: Duration = Duration::from_millis(500);

/// Whether a cell's check passed when it last ran, by check (spec 073 B-6).
pub const CELL_READINESS: &str = "rahi_cell_readiness";

/// One check of the application's own state, which `/readyz` reports and
/// never fails on (spec 073).
///
/// The check reads the real dependency each time it is called, and it is
/// called on every `/readyz`, a route anybody who reaches the cell may ask;
/// so it should be a cheap read. It must not block its thread: a check that
/// runs out of time is dropped, which ends only one that is awaiting.
#[derive(Clone)]
pub struct CellReadiness {
    name: String,
    check: Arc<dyn Fn() -> CheckFuture + Send + Sync>,
}

impl CellReadiness {
    /// A check named `name`, whose `Err` reports the cell as degraded.
    ///
    /// The name is judged when the cell boots, not here, so a declaration
    /// never panics (B-5).
    pub fn new<F, Fut>(name: impl Into<String>, check: F) -> Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        Self {
            name: name.into(),
            check: Arc::new(move || Box::pin(check())),
        }
    }

    /// The name, as declared.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl std::fmt::Debug for CellReadiness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CellReadiness")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Every check a cell declared, judged and ready to run: the [`AppState`]
/// extension the composer registers (spec 073 B-3). It is a list of its own,
/// because the [`ReadinessCheck`] slot holds the chassis's one check.
#[derive(Clone, Debug)]
pub struct CellReadinessChecks {
    checks: Arc<[Declared]>,
    gauge: IntGaugeVec,
}

/// A declared check and whether it passed when it last ran.
#[derive(Debug)]
struct Declared {
    check: CellReadiness,
    passed: AtomicBool,
}

impl CellReadinessChecks {
    /// Judge the declaration (B-5) and register the gauge (B-6).
    ///
    /// # Errors
    ///
    /// [`Error::Config`] naming the check whose name is malformed, taken by
    /// the chassis or declared twice, when there are more than
    /// [`MAX_CELL_CHECKS`], or when `registry` already holds the gauge.
    pub fn new(checks: Vec<CellReadiness>, registry: &Registry) -> Result<Self, Error> {
        judge(&checks)?;
        let refused = |err| Error::Config(format!("the {CELL_READINESS} gauge was refused: {err}"));
        let gauge = IntGaugeVec::new(
            Opts::new(
                CELL_READINESS,
                "Whether the cell's own readiness check passed when it last ran, by check",
            ),
            &["check"],
        )
        .map_err(refused)?;
        registry
            .register(Box::new(gauge.clone()))
            .map_err(refused)?;
        for check in &checks {
            gauge.with_label_values(&[check.name()]).set(0);
        }
        Ok(Self {
            checks: checks
                .into_iter()
                .map(|check| Declared {
                    check,
                    passed: AtomicBool::new(true),
                })
                .collect(),
            gauge,
        })
    }

    /// Run every check side by side and name the ones that failed, in the
    /// order they were declared (B-2, B-4).
    async fn degraded(&self) -> Vec<&str> {
        let deadline = tokio::time::Instant::now() + CELL_CHECK_BUDGET;
        // Each check has its own task, so one that panics or blocks its
        // thread costs only its own verdict.
        let running: Vec<Running> = self
            .checks
            .iter()
            .map(|declared| {
                let check = declared.check.check.clone();
                Running(tokio::spawn(async move { check().await }))
            })
            .collect();
        let mut failed = Vec::new();
        for (declared, mut task) in self.checks.iter().zip(running) {
            let verdict = match tokio::time::timeout_at(deadline, &mut task.0).await {
                Ok(Ok(verdict)) => verdict.map_err(|err| err.to_string()),
                Ok(Err(_)) => Err("the check panicked".to_owned()),
                Err(_) => Err(format!("no answer within {CELL_CHECK_BUDGET:?}")),
            };
            self.record(declared, &verdict);
            if verdict.is_err() {
                failed.push(declared.check.name());
            }
        }
        failed
    }

    /// The gauge on every run, and the log when the result changed (B-6). A
    /// cell is taken to have passed before its first run, so a boot with
    /// nothing wrong logs nothing.
    fn record(&self, declared: &Declared, verdict: &Result<(), String>) {
        let name = declared.check.name();
        let passed = verdict.is_ok();
        self.gauge.with_label_values(&[name]).set(i64::from(passed));
        if declared.passed.swap(passed, Ordering::SeqCst) == passed {
            return;
        }
        match verdict {
            Ok(()) => eprintln!("readiness: the cell's check {name} passes again"),
            // Quoted, so a message with a line break stays one log line.
            Err(why) => eprintln!("readiness: the cell's check {name} failed: {why:?}"),
        }
    }
}

/// A check in flight, ended when its probe no longer waits for it.
struct Running(tokio::task::JoinHandle<Result<(), Error>>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Spec 073 B-5: how many checks, and what each may be called.
fn judge(checks: &[CellReadiness]) -> Result<(), Error> {
    if checks.len() > MAX_CELL_CHECKS {
        return Err(Error::Config(format!(
            "the cell declares {} readiness checks, and at most {MAX_CELL_CHECKS} are allowed \
             (spec 073 B-5)",
            checks.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for name in checks.iter().map(CellReadiness::name) {
        let why = if !well_formed(name) {
            "is not a lowercase letter followed by at most 47 of a-z, 0-9 and _"
        } else if CHASSIS_COMPONENTS.contains(&name) {
            "is a component the chassis itself reports"
        } else if !seen.insert(name) {
            "is declared twice"
        } else {
            continue;
        };
        return Err(Error::Config(format!(
            "the cell's readiness check {name:?} {why} (spec 073 B-5)"
        )));
    }
    Ok(())
}

/// `[a-z][a-z0-9_]{0,47}`.
fn well_formed(name: &str) -> bool {
    name.len() <= MAX_CELL_CHECK_NAME
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The body of a 200 (spec 020 B-6), naming the cell's own checks that
/// failed, when any did (spec 073 B-2, B-8).
fn ready_body(degraded: &[&str]) -> serde_json::Value {
    if degraded.is_empty() {
        return json!({ "status": "ready", "store": "up", "ledger": "verified" });
    }
    json!({
        "status": "ready",
        "store": "up",
        "ledger": "verified",
        "degraded": degraded,
    })
}

/// The stop's readiness window (spec 043 B-9), registered by the composer as
/// an [`AppState`] extension: once the stop begins, `/readyz` answers 503
/// `stopping` whatever its dependencies say, while the listener still
/// accepts, so a client watching readiness sees the cell leave before its
/// port closes.
#[derive(Clone, Debug, Default)]
pub struct Stopping(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Stopping {
    /// A flag not yet set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The stop has begun: every later `/readyz` answers 503 `stopping`.
    pub fn begin(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Whether the stop has begun.
    #[must_use]
    pub fn is_stopping(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// What `/readyz`, and every refused route, calls a store whose schema this
/// process does not know (spec 075 B-4).
pub const SCHEMA_AHEAD: &str = "schema_ahead";

/// The liveness path.
pub const HEALTHZ_PATH: &str = "/healthz";
/// The readiness path.
pub const READYZ_PATH: &str = "/readyz";
/// The startup probe (spec 044 B-5): the store and the chain, never a
/// [`ReadinessCheck`], so a cell whose identity is remote can start while
/// Rauthy is away.
pub const STARTUPZ_PATH: &str = "/startupz";

/// The two probe routes, to be merged outside the CSRF and rate-limit layers.
pub fn router() -> Router<AppState> {
    Router::new()
        .route(HEALTHZ_PATH, get(healthz))
        .route(READYZ_PATH, get(readyz))
        .route(STARTUPZ_PATH, get(startupz))
}

/// Spec 044 B-5: started means the store answers and the chain head reads.
/// Nothing a [`ReadinessCheck`] names is consulted.
async fn startupz(State(state): State<AppState>) -> Response {
    if let Err(err) = state.store().health().await {
        if rahi_store::is_recovering(&err) {
            return recovering(&err);
        }
        return not_ready("store", &err);
    }
    if let Err(err) = state.ledger().head().await {
        return not_ready("ledger", &err);
    }
    json_response(
        StatusCode::OK,
        &json!({ "status": "started", "store": "up", "ledger": "verified" }),
    )
}

/// Liveness: the process answers. Nothing else is asserted and nothing is
/// touched.
async fn healthz() -> Response {
    json_response(StatusCode::OK, &json!({ "status": "alive" }))
}

/// Readiness: the store is healthy and the chain is readable.
///
/// The chain head is read through the leader (spec 013), so a cell that
/// cannot reach a quorum reports not ready rather than accepting writes it
/// would fail to ledger. Verification itself is a boot-time property that
/// already failed closed (constitution XI); what readiness re-asks is whether
/// the verified chain is still reachable.
async fn readyz(State(state): State<AppState>) -> Response {
    // Spec 043 B-9: a cell that has begun its stop is leaving, and says so
    // before anything else is asked.
    if state
        .extension::<Stopping>()
        .is_some_and(|stopping| stopping.is_stopping())
    {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({ "status": "stopping" }),
        );
    }
    // Spec 075 B-4: the store holds a schema this process does not know, and
    // no dependency's health changes that. The answer names neither.
    if state.store().schema_refusal().is_some() {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            &json!({ "status": SCHEMA_AHEAD }),
        );
    }
    if let Err(err) = state.store().health().await {
        // Spec 043 D-15: while hiqlite is still applying the log it held at
        // start it answers `Recovering`; the cell reports that as its own
        // state, never as a store that is down, and accepts no work.
        if rahi_store::is_recovering(&err) {
            return recovering(&err);
        }
        return not_ready("store", &err);
    }
    if let Err(err) = state.ledger().head().await {
        return not_ready("ledger", &err);
    }
    if let Some(extra) = state.extension::<ReadinessCheck>()
        && let Err(err) = extra.run().await
    {
        return not_ready(extra.component(), &err);
    }
    // Spec 073 B-2, B-3: the cell's own checks come last, and change only
    // what a ready answer says.
    let cell = state.extension::<CellReadinessChecks>();
    let degraded = match &cell {
        Some(checks) => checks.degraded().await,
        None => Vec::new(),
    };
    json_response(StatusCode::OK, &ready_body(&degraded))
}

/// The 503 of a store still in startup recovery (spec 043 D-15): not ready,
/// and not down.
fn recovering(error: &Error) -> Response {
    json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        &json!({
            "status": "recovering",
            "component": "store",
            "store": "recovering",
            "message": error.message(),
        }),
    )
}

/// The 503 that names the component that failed and why.
fn not_ready(component: &str, error: &Error) -> Response {
    json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        &json!({
            "status": "not_ready",
            "component": component,
            "error": error.kind(),
            "message": error.message(),
        }),
    )
}

fn json_response(status: StatusCode, body: &serde_json::Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, crate::error::PROBLEM_CONTENT_TYPE)],
        body.to_string(),
    )
        .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// Spec 053 FR-005: the error a replaying store's health answers (the
    /// predicate `rahi-store/tests/replay.rs` observes over the replay
    /// window) is the one `/readyz` and `/startupz` answer as 503
    /// `recovering`, never as a store that is down.
    #[tokio::test]
    async fn a_replaying_store_is_answered_503_recovering() {
        let err = Error::Upstream("unavailable: applying startup log".to_owned());
        assert!(rahi_store::is_recovering(&err));
        let answer = recovering(&err);
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = axum::body::to_bytes(answer.into_body(), 4096)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["status"], "recovering");
        assert_eq!(body["store"], "recovering");
    }

    fn passing(name: &str) -> CellReadiness {
        CellReadiness::new(name, || async { Ok(()) })
    }

    fn judged(checks: Vec<CellReadiness>) -> CellReadinessChecks {
        CellReadinessChecks::new(checks, &Registry::new()).unwrap()
    }

    fn refusal(checks: Vec<CellReadiness>) -> String {
        CellReadinessChecks::new(checks, &Registry::new())
            .unwrap_err()
            .to_string()
    }

    /// Spec 073 B-2, B-8: a failure is named, and an answer with nothing to
    /// name is the one a cell without checks gives.
    #[test]
    fn a_ready_answer_names_only_the_checks_that_failed() {
        assert_eq!(
            ready_body(&[]).to_string(),
            r#"{"ledger":"verified","status":"ready","store":"up"}"#
        );
        let body = ready_body(&["schema", "dead_letters"]);
        assert_eq!(body["status"], "ready");
        assert_eq!(body["degraded"], json!(["schema", "dead_letters"]));
    }

    /// Spec 073 B-5: each refusal names the check it refuses.
    #[test]
    fn a_name_the_answer_cannot_carry_is_refused() {
        let long = "a".repeat(MAX_CELL_CHECK_NAME + 1);
        for name in ["", "Schema", "1st", "_x", "a-b", "a b", "\u{e9}t", &long] {
            let why = refusal(vec![passing("fine"), passing(name)]);
            assert!(why.contains(&format!("{name:?}")), "{why}");
        }
        for name in CHASSIS_COMPONENTS {
            let why = refusal(vec![passing(name)]);
            assert!(why.contains(name) && why.contains("chassis"), "{why}");
        }
        let why = refusal(vec![passing("twin"), passing("twin")]);
        assert!(why.contains("twin") && why.contains("twice"), "{why}");

        let named = |count: usize| (0..count).map(|n| passing(&format!("c{n}"))).collect();
        let why = refusal(named(MAX_CELL_CHECKS + 1));
        assert!(why.contains("17"), "{why}");
        judged(named(MAX_CELL_CHECKS));
        judged(vec![
            passing(&"a".repeat(MAX_CELL_CHECK_NAME)),
            passing("b_2"),
        ]);
    }

    /// Spec 073 B-4: one deadline covers every check, and one that never
    /// returns, or panics, has failed without touching the others.
    #[tokio::test]
    async fn a_check_that_hangs_or_panics_has_failed_alone() {
        let hang = |name: &str| CellReadiness::new(name, std::future::pending);
        let checks = judged(vec![
            hang("hang_a"),
            passing("fine"),
            CellReadiness::new("panics", || async { panic!("on purpose") }),
            hang("hang_b"),
        ]);
        let asked = std::time::Instant::now();
        assert_eq!(checks.degraded().await, ["hang_a", "panics", "hang_b"]);
        assert!(asked.elapsed() >= CELL_CHECK_BUDGET);
    }

    /// Spec 073 B-4: side by side. Each of these passes only while the other
    /// is running.
    #[tokio::test]
    async fn checks_run_side_by_side() {
        let both = Arc::new(tokio::sync::Barrier::new(2));
        let meets = |name: &str| {
            let both = both.clone();
            CellReadiness::new(name, move || {
                let both = both.clone();
                async move {
                    both.wait().await;
                    Ok(())
                }
            })
        };
        let checks = judged(vec![meets("one"), meets("two")]);
        assert!(checks.degraded().await.is_empty());
    }

    /// Spec 073 B-4: a check whose probe is gone does not run on.
    #[tokio::test]
    async fn a_check_out_of_time_is_dropped() {
        let held = Arc::new(());
        let inside = held.clone();
        let checks = judged(vec![CellReadiness::new("hang", move || {
            let inside = inside.clone();
            async move {
                std::future::pending::<()>().await;
                drop(inside);
                Ok(())
            }
        })]);
        assert_eq!(checks.degraded().await, ["hang"]);
        tokio::task::yield_now().await;
        assert_eq!(Arc::strong_count(&held), 2, "only the declaration holds it");
    }

    /// Spec 073 B-6: the gauge follows each run, in both directions.
    #[tokio::test]
    async fn the_gauge_follows_the_last_run() {
        let up = Arc::new(AtomicBool::new(true));
        let seen = up.clone();
        let checks = judged(vec![CellReadiness::new("model", move || {
            let up = seen.load(Ordering::SeqCst);
            async move {
                if up {
                    Ok(())
                } else {
                    Err(Error::Upstream("no active model".to_owned()))
                }
            }
        })]);
        let gauge = || checks.gauge.with_label_values(&["model"]).get();
        assert_eq!(gauge(), 0, "not passed before it ran");
        assert!(checks.degraded().await.is_empty());
        assert_eq!(gauge(), 1);
        up.store(false, Ordering::SeqCst);
        assert_eq!(checks.degraded().await, ["model"]);
        assert_eq!(gauge(), 0);
        up.store(true, Ordering::SeqCst);
        assert!(checks.degraded().await.is_empty());
        assert_eq!(gauge(), 1);
    }
}
