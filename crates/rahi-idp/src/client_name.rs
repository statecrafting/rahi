//! The client name lookup (spec 078).
//!
//! [`Bearer::client_id`](crate::Bearer) names the client of a token by id,
//! and the id of a client that registered itself is a random text that tells
//! a person nothing. Rauthy keeps the name such a client may have given, and
//! only the chassis's API key can read it. [`ClientNames`] does that one read
//! for the cell: `state.extension::<ClientNames>()`, then
//! [`ClientNames::name_of`].
//!
//! It is a label and nothing more. It answers within 500 ms, never with an
//! error, and hands out neither Rauthy's client record nor the key. No token
//! validation asks for a name (FR-002), and nothing in rahi reads one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rahi_types::{Error, Result};
use reqwest::StatusCode;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use serde::Deserialize;
use tokio::sync::{Semaphore, watch};

use crate::config::{API_KEY_SCHEME, AUTH_PREFIX};

/// How long one question may take, all of it (B-5).
const ANSWER_WITHIN: Duration = Duration::from_millis(500);
/// How long a name is kept (B-6).
const KEEP_NAME: Duration = Duration::from_secs(10 * 60);
/// How long "no name" is kept (B-6).
const KEEP_NO_NAME: Duration = Duration::from_secs(60);
/// How long "could not ask" is kept (B-6).
const KEEP_COULD_NOT_ASK: Duration = Duration::from_secs(30);
/// How many ids the cache holds (B-6).
const MAX_CACHED: usize = 1024;
/// How many questions Rauthy is asked at once (B-7).
const MAX_CALLS: usize = 8;
/// The longest client id Rauthy accepts, in bytes (B-4).
const MAX_ID_BYTES: usize = 256;
/// The longest client name Rauthy accepts, in characters (B-8).
const MAX_NAME_CHARS: usize = 128;
/// The most that is read of one answer (FR-001).
const MAX_ANSWER_BYTES: usize = 64 * 1024;

/// What a client calls itself (spec 078 B-2).
///
/// **A name is a claim, not a fact.** A client that registered itself chose
/// the text; nobody verified it, it is not unique, and another client can
/// carry the same one. Show the client id beside it. Never use it as an
/// identity, as a key, or to decide anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientName {
    /// The name Rauthy holds for the client: no control characters, no
    /// bidirectional formatting, at most 128 characters. It is not escaped;
    /// escape it for the place that shows it.
    Name(String),
    /// The client has no name, or Rauthy does not know the client.
    NoName,
    /// There is nobody to ask, or Rauthy did not answer in time, refused, or
    /// answered something else.
    CouldNotAsk,
}

impl ClientName {
    const fn keep(&self) -> Duration {
        match self {
            Self::Name(_) => KEEP_NAME,
            Self::NoName => KEEP_NO_NAME,
            Self::CouldNotAsk => KEEP_COULD_NOT_ASK,
        }
    }
}

/// The cell's reader of client names (spec 078 B-1). `serve` registers one in
/// every cell, also where there is nobody to ask. Clones share one cache.
#[derive(Clone)]
pub struct ClientNames {
    /// `None` in a cell with no identity provider or no API key.
    asker: Option<Arc<Asker>>,
}

impl std::fmt::Debug for ClientNames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientNames")
            .field("base", &self.asker.as_ref().map(|asker| &asker.base))
            .finish_non_exhaustive()
    }
}

impl ClientNames {
    /// A reader that asks Rauthy at `base` (its loopback, or the back
    /// channel) with the custodied `api_key` (`name$secret`).
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when the HTTP client cannot be built.
    pub fn new(base: &str, api_key: &str) -> Result<Self> {
        Self::with(
            base,
            api_key,
            ANSWER_WITHIN,
            Box::new(Instant::now),
            Box::new(|line| eprintln!("{line}")),
        )
    }

    /// The reader of a cell with nobody to ask: every answer is
    /// [`ClientName::CouldNotAsk`].
    #[must_use]
    pub const fn absent() -> Self {
        Self { asker: None }
    }

    fn with(base: &str, api_key: &str, within: Duration, now: Clock, log: Log) -> Result<Self> {
        let http = crate::back_channel::builder()?
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| {
                Error::Config(format!("the client name client cannot be built: {err}"))
            })?;
        Ok(Self {
            asker: Some(Arc::new(Asker {
                base: base.trim_end_matches('/').to_owned(),
                api_key: api_key.to_owned(),
                http,
                within,
                slots: Semaphore::new(MAX_CALLS),
                known: Mutex::new(Known::default()),
                now,
                log,
            })),
        })
    }

    /// The name of the client `client_id`, the text of
    /// [`Bearer::client_id`](crate::Bearer), within 500 ms.
    ///
    /// **Never decide anything by it.** A self-registered client chose this
    /// text itself; it is not verified and not unique (see [`ClientName`]).
    /// The id is the identity: show it beside the name.
    ///
    /// A name is kept in this process for ten minutes, so a changed one can
    /// show that much later; [`ClientName::NoName`] for one minute and
    /// [`ClientName::CouldNotAsk`] for thirty seconds.
    pub async fn name_of(&self, client_id: &str) -> ClientName {
        let Some(asker) = &self.asker else {
            return ClientName::CouldNotAsk;
        };
        if !askable(client_id) {
            return ClientName::NoName;
        }
        let mut answer = match asker.join_or_ask(client_id) {
            Asked::Known(answer) => return answer,
            Asked::Pending(answer) => answer,
        };
        // The call bounds itself; this bounds the caller too, whatever the
        // call is doing.
        match tokio::time::timeout(asker.within, answer.wait_for(Option::is_some)).await {
            Ok(Ok(answer)) => answer.clone().unwrap_or(ClientName::CouldNotAsk),
            _ => ClientName::CouldNotAsk,
        }
    }
}

/// Whether Rauthy is asked about `id` at all (B-4). An empty id, `.` and `..`
/// would address the list of all clients instead of one.
fn askable(id: &str) -> bool {
    !matches!(id, "" | "." | "..") && id.len() <= MAX_ID_BYTES
}

type Clock = Box<dyn Fn() -> Instant + Send + Sync>;
type Log = Box<dyn Fn(&str) + Send + Sync>;
/// What a call is waited for with; `None` until it has ended.
type Answer = watch::Receiver<Option<ClientName>>;

enum Asked {
    Known(ClientName),
    Pending(Answer),
}

struct Asker {
    base: String,
    api_key: String,
    http: reqwest::Client,
    /// [`ANSWER_WITHIN`], and longer in a test that is not about it.
    within: Duration,
    slots: Semaphore,
    known: Mutex<Known>,
    now: Clock,
    log: Log,
}

/// What the reader remembers, under one lock that is never held across an
/// await.
#[derive(Default)]
struct Known {
    answers: HashMap<String, Kept>,
    /// The calls under way, so that a second question joins the first (B-7).
    calls: HashMap<String, Answer>,
    /// Whether the last call failed, so that each change is logged once.
    failing: bool,
}

struct Kept {
    answer: ClientName,
    since: Instant,
}

impl Kept {
    fn fresh(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < self.answer.keep()
    }
}

impl Known {
    /// Keep `answer`, making room first (B-6).
    fn keep(&mut self, id: String, answer: ClientName, now: Instant) {
        if self.answers.len() >= MAX_CACHED && !self.answers.contains_key(&id) {
            self.answers.retain(|_, kept| kept.fresh(now));
            if self.answers.len() >= MAX_CACHED {
                let oldest = self
                    .answers
                    .iter()
                    .min_by_key(|(_, kept)| kept.since)
                    .map(|(id, _)| id.clone());
                if let Some(oldest) = oldest {
                    self.answers.remove(&oldest);
                }
            }
        }
        self.answers.insert(id, Kept { answer, since: now });
    }
}

impl Asker {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The kept answer, the call under way, or a new call. The call is a task
    /// of its own, so it outlives the caller that began it (B-7).
    fn join_or_ask(self: &Arc<Self>, id: &str) -> Asked {
        let now = (self.now)();
        let mut known = self.known();
        if let Some(kept) = known.answers.get(id).filter(|kept| kept.fresh(now)) {
            return Asked::Known(kept.answer.clone());
        }
        if let Some(call) = known.calls.get(id) {
            return Asked::Pending(call.clone());
        }
        let (tell, answer) = watch::channel(None);
        known.calls.insert(id.to_owned(), answer.clone());
        drop(known);
        let mut call = Call {
            asker: Arc::clone(self),
            id: id.to_owned(),
            tell,
            outcome: None,
        };
        tokio::spawn(async move {
            call.run().await;
        });
        Asked::Pending(answer)
    }

    /// One question to Rauthy. The error is the reason for the log: never the
    /// key, a name, or any part of an answer (B-10).
    async fn ask(&self, id: &str) -> std::result::Result<ClientName, String> {
        let _slot = self
            .slots
            .acquire()
            .await
            .map_err(|_| "the reader is closed".to_owned())?;
        let mut key = HeaderValue::from_str(&format!("{API_KEY_SCHEME} {}", self.api_key))
            .map_err(|_| "the API key cannot be sent in a header".to_owned())?;
        key.set_sensitive(true);
        let response = self
            .http
            .get(client_url(&self.base, id))
            .header(AUTHORIZATION, key)
            .send()
            .await
            .map_err(|err| reason(&err))?;
        let status = response.status();
        if status != StatusCode::OK && status != StatusCode::NOT_FOUND {
            return Err(format!("it answered {status}"));
        }
        let body = bounded(response).await?;
        if status == StatusCode::NOT_FOUND {
            // Only Rauthy's own word is an answer (B-3).
            return match serde_json::from_slice::<Refusal>(&body) {
                Ok(refusal) if refusal.error == "NotFound" => Ok(ClientName::NoName),
                _ => Err("it answered a 404 that is not Rauthy's".to_owned()),
            };
        }
        match serde_json::from_slice::<Record>(&body) {
            Ok(record) if record.id == id => Ok(record
                .name
                .as_deref()
                .and_then(label)
                .map_or(ClientName::NoName, ClientName::Name)),
            _ => Err("it answered something that is not this client".to_owned()),
        }
    }
}

/// A call under way. Dropping it ends it: the answer is kept, the callers are
/// told, and the id can be asked again, also when the task was aborted or
/// panicked, so an id is never left waiting for a call that is gone.
struct Call {
    asker: Arc<Asker>,
    id: String,
    tell: watch::Sender<Option<ClientName>>,
    outcome: Option<std::result::Result<ClientName, String>>,
}

impl Call {
    async fn run(&mut self) {
        let within = self.asker.within;
        let outcome = tokio::time::timeout(within, self.asker.ask(&self.id))
            .await
            .unwrap_or_else(|_| Err(format!("no answer within {} ms", within.as_millis())));
        self.outcome = Some(outcome);
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        let now = (self.asker.now)();
        let mut line = None;
        let mut known = self.asker.known();
        known.calls.remove(&self.id);
        let answer = match self.outcome.take() {
            None => ClientName::CouldNotAsk,
            Some(outcome) => {
                let failed = outcome.is_err();
                if failed != known.failing {
                    known.failing = failed;
                    line = Some(match &outcome {
                        Ok(_) => "rahi-idp: Rauthy answers for client names again".to_owned(),
                        Err(why) => {
                            format!("rahi-idp: Rauthy cannot be asked for client names: {why}")
                        }
                    });
                }
                let answer = outcome.unwrap_or(ClientName::CouldNotAsk);
                known.keep(std::mem::take(&mut self.id), answer.clone(), now);
                answer
            }
        };
        drop(known);
        self.tell.send_replace(Some(answer));
        if let Some(line) = line {
            (self.asker.log)(&line);
        }
    }
}

/// The two fields read of Rauthy's client record. The id shows that the
/// answer is about the client that was asked for.
#[derive(Deserialize)]
struct Record {
    id: String,
    name: Option<String>,
}

/// Rauthy's own error body.
#[derive(Deserialize)]
struct Refusal {
    error: String,
}

/// Rauthy's client route for `id`, the id one path segment. Every byte outside
/// the unreserved set is percent-encoded here, because a URL parser drops a
/// tab or a line break and could turn what is left into `..`.
fn client_url(base: &str, id: &str) -> String {
    use std::fmt::Write as _;
    let mut url = format!("{base}{AUTH_PREFIX}/v1/clients/");
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            url.push(char::from(byte));
        } else {
            let _ = write!(url, "%{byte:02X}");
        }
    }
    url
}

/// The body, when it is at most [`MAX_ANSWER_BYTES`] long.
async fn bounded(mut response: reqwest::Response) -> std::result::Result<Vec<u8>, String> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|err| reason(&err))? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(format!("its answer is over {MAX_ANSWER_BYTES} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Why a call failed, down to the cause. reqwest's own text names the URL,
/// which the log does not need, so only the causes below it are used.
fn reason(err: &reqwest::Error) -> String {
    let mut text = "the call failed".to_owned();
    let mut cause = std::error::Error::source(err);
    while let Some(err) = cause {
        text.push_str(": ");
        text.push_str(&err.to_string());
        cause = err.source();
    }
    text
}

/// The name as it may be shown (B-8), or `None` when nothing is left of it.
fn label(name: &str) -> Option<String> {
    let visible: String = name
        .chars()
        .filter(|c| !c.is_control() && !is_bidi_format(*c))
        .collect();
    let cut: String = visible.trim().chars().take(MAX_NAME_CHARS).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

/// Unicode's bidirectional formatting characters, which can make a text read
/// as another one.
const fn is_bidi_format(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::{AtomicU16, AtomicU64, AtomicUsize, Ordering};

    use axum::Router;
    use axum::extract::{Path, State};
    use axum::http::StatusCode as Status;
    use axum::routing::get;

    use super::*;

    const KEY: &str = "rahi-cell$the-secret-of-the-key";
    const NAME: &str = "Trip Planner";

    /// A stub Rauthy on a test clock: it counts, and answers `status`.
    struct Fixture {
        names: ClientNames,
        asked: Arc<AtomicUsize>,
        status: Arc<AtomicU16>,
        seconds: Arc<AtomicU64>,
        lines: Arc<Mutex<Vec<String>>>,
    }

    type Shared = (Arc<AtomicUsize>, Arc<AtomicU16>);

    async fn answer(
        State((asked, status)): State<Shared>,
        Path(id): Path<String>,
    ) -> (Status, String) {
        asked.fetch_add(1, Ordering::SeqCst);
        if id == "slow" {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let status = Status::from_u16(status.load(Ordering::SeqCst)).unwrap();
        let body = match status {
            Status::OK => serde_json::json!({ "id": id, "name": NAME }),
            _ => serde_json::json!({ "timestamp": 1, "error": "NotFound", "message": "none" }),
        };
        (status, body.to_string())
    }

    impl Fixture {
        /// A reader that waits long, so that a loaded machine fails no test
        /// that is about something else.
        async fn new() -> Self {
            Self::within(Duration::from_secs(20)).await
        }

        async fn within(within: Duration) -> Self {
            let asked = Arc::new(AtomicUsize::new(0));
            let status = Arc::new(AtomicU16::new(200));
            let app = Router::new()
                .route("/auth/v1/clients/{id}", get(answer))
                .with_state((asked.clone(), status.clone()));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await });

            let seconds = Arc::new(AtomicU64::new(0));
            let lines = Arc::new(Mutex::new(Vec::new()));
            let start = Instant::now();
            let (clock, log) = (seconds.clone(), lines.clone());
            let names = ClientNames::with(
                &base,
                KEY,
                within,
                Box::new(move || start + Duration::from_secs(clock.load(Ordering::SeqCst))),
                Box::new(move |line| log.lock().unwrap().push(line.to_owned())),
            )
            .unwrap();
            Self {
                names,
                asked,
                status,
                seconds,
                lines,
            }
        }

        /// One question from a task of its own.
        fn ask(&self, id: &'static str) -> tokio::task::JoinHandle<ClientName> {
            let names = self.names.clone();
            tokio::spawn(async move { names.name_of(id).await })
        }

        fn asked(&self) -> usize {
            self.asked.load(Ordering::SeqCst)
        }

        fn rauthy_answers(&self, status: u16) {
            self.status.store(status, Ordering::SeqCst);
        }

        fn pass(&self, seconds: u64) {
            self.seconds.fetch_add(seconds, Ordering::SeqCst);
        }
    }

    /// AC-2: each answer is asked again only after its time.
    #[tokio::test]
    async fn each_answer_is_kept_for_its_own_time() {
        for (status, expected, keep) in [
            (200, ClientName::Name(NAME.to_owned()), 600),
            (404, ClientName::NoName, 60),
            (500, ClientName::CouldNotAsk, 30),
        ] {
            let rauthy = Fixture::new().await;
            rauthy.rauthy_answers(status);
            assert_eq!(rauthy.names.name_of("a").await, expected);
            rauthy.pass(keep - 1);
            assert_eq!(rauthy.names.name_of("a").await, expected);
            assert_eq!(rauthy.asked(), 1, "{status} is kept for {keep} s");
            rauthy.pass(1);
            assert_eq!(rauthy.names.name_of("a").await, expected);
            assert_eq!(rauthy.asked(), 2, "{status} is asked again after {keep} s");
        }
    }

    /// AC-2: a full cache drops the oldest answer and does not grow.
    #[tokio::test]
    async fn the_cache_does_not_grow_past_its_limit() {
        let rauthy = Fixture::new().await;
        let asker = rauthy.names.asker.clone().unwrap();
        for n in 0..MAX_CACHED {
            let since = (asker.now)();
            asker
                .known()
                .keep(format!("id-{n}"), ClientName::Name(NAME.to_owned()), since);
            if n == 0 {
                rauthy.pass(1);
            }
        }
        rauthy.names.name_of("one-more").await;
        {
            let known = asker.known();
            assert_eq!(known.answers.len(), MAX_CACHED);
            assert!(!known.answers.contains_key("id-0"), "the oldest goes");
            assert!(known.answers.contains_key("one-more"));
        }

        // Expired answers go before any that still holds.
        asker
            .known()
            .keep("id-1".to_owned(), ClientName::NoName, (asker.now)());
        rauthy.pass(61);
        rauthy.names.name_of("and-another").await;
        let known = asker.known();
        assert_eq!(known.answers.len(), MAX_CACHED);
        assert!(!known.answers.contains_key("id-1"), "the expired one goes");
        assert!(known.answers.contains_key("id-2"));
    }

    /// B-10: one line when it begins to fail and one when it is over.
    #[tokio::test]
    async fn a_change_is_logged_once_without_the_key_or_a_name() {
        let rauthy = Fixture::new().await;
        rauthy.names.name_of("a").await;
        assert!(rauthy.lines.lock().unwrap().is_empty());
        rauthy.rauthy_answers(403);
        rauthy.names.name_of("b").await;
        rauthy.names.name_of("c").await;
        rauthy.rauthy_answers(200);
        rauthy.names.name_of("d").await;
        rauthy.names.name_of("e").await;
        let lines = rauthy.lines.lock().unwrap().clone();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("403")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("again")), "{lines:?}");
        for line in &lines {
            assert!(!line.contains(KEY) && !line.contains(NAME), "{line}");
        }
    }

    /// A call that ends without an answer frees its id and is not kept.
    #[tokio::test]
    async fn a_call_that_is_gone_leaves_nothing_behind() {
        let rauthy = Fixture::new().await;
        let asker = rauthy.names.asker.clone().unwrap();
        let (tell, mut answer) = watch::channel(None);
        asker.known().calls.insert("a".to_owned(), answer.clone());
        drop(Call {
            asker,
            id: "a".to_owned(),
            tell,
            outcome: None,
        });
        assert_eq!(
            *answer.borrow_and_update(),
            Some(ClientName::CouldNotAsk),
            "whoever waited is told"
        );
        assert_eq!(
            rauthy.names.name_of("a").await,
            ClientName::Name(NAME.to_owned())
        );
    }

    /// B-5, B-7: eight calls at most, and the wait for a slot is inside the
    /// bound.
    #[tokio::test]
    async fn a_question_that_gets_no_slot_ends_without_a_call() {
        let rauthy = Fixture::within(Duration::from_millis(50)).await;
        let asker = rauthy.names.asker.clone().unwrap();
        assert_eq!(asker.slots.available_permits(), 8);
        let held = asker.slots.acquire_many(8).await.unwrap();
        assert_eq!(rauthy.names.name_of("a").await, ClientName::CouldNotAsk);
        assert_eq!(rauthy.asked(), 0);
        drop(held);
        rauthy.names.name_of("b").await;
        // A call may end a moment after its caller, so this waits for it.
        let all = tokio::time::timeout(Duration::from_secs(5), asker.slots.acquire_many(8)).await;
        assert!(matches!(all, Ok(Ok(_))), "every slot is given back");
    }

    /// AC-2, B-7: twenty questions at once are one call.
    #[tokio::test]
    async fn questions_at_once_for_one_id_share_one_call() {
        let rauthy = Fixture::new().await;
        let asking: Vec<_> = (0..20).map(|_| rauthy.ask("slow")).collect();
        for answer in asking {
            assert_eq!(answer.await.unwrap(), ClientName::Name(NAME.to_owned()));
        }
        assert_eq!(rauthy.asked(), 1);
    }

    /// AC-2, B-7: the call outlives the caller that began it.
    #[tokio::test]
    async fn a_cancelled_first_caller_costs_the_others_nothing() {
        let rauthy = Fixture::new().await;
        let first = rauthy.ask("slow");
        while rauthy.asked() == 0 {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let second = rauthy.ask("slow");
        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        assert_eq!(second.await.unwrap(), ClientName::Name(NAME.to_owned()));
        assert_eq!(rauthy.asked(), 1);
    }

    /// FR-003.
    #[tokio::test]
    async fn debug_shows_neither_the_key_nor_a_name() {
        let rauthy = Fixture::new().await;
        rauthy.names.name_of("a").await;
        let shown = format!("{:?}", rauthy.names);
        assert!(
            !shown.contains("secret") && !shown.contains(NAME),
            "{shown}"
        );
    }

    #[test]
    fn the_id_stays_one_path_segment() {
        let url = |id: &str| {
            url::Url::parse(&client_url("http://127.0.0.1:8080", id))
                .unwrap()
                .path()
                .to_owned()
        };
        assert_eq!(url("dyn$a_B-1.~"), "/auth/v1/clients/dyn%24a_B-1.~");
        assert_eq!(url("a/b?c#d e"), "/auth/v1/clients/a%2Fb%3Fc%23d%20e");
        // A URL parser drops these bytes, which would leave `..`.
        assert_eq!(url(".\t."), "/auth/v1/clients/.%09.");
        assert_eq!(url("%2e%2e"), "/auth/v1/clients/%252e%252e");
    }

    #[test]
    fn a_name_is_cleaned_trimmed_and_cut() {
        assert_eq!(label("  Trip Planner \n").as_deref(), Some(NAME));
        assert_eq!(
            label("Tr\u{0}ip\u{1b} \u{202E}Pl\u{2066}an\u{200F}ner\u{85}").as_deref(),
            Some(NAME)
        );
        assert_eq!(label("<b>&\"").as_deref(), Some("<b>&\""));
        assert_eq!(label("é".repeat(200).as_str()), Some("é".repeat(128)));
        for nothing in ["", "   ", "\u{202E}\u{202C}", "\t\n"] {
            assert_eq!(label(nothing), None, "{nothing:?}");
        }
    }
}
