//! rauthy's signing keys, cached with room for a rotation (spec 021 B-4).
//!
//! Two sets are held: the current one, and the one it replaced. A key that
//! rauthy has rotated away still verifies for one interval, because tokens
//! signed a minute before a rotation are legitimate tokens and rejecting them
//! would log every user out on a key roll. After that interval the old set is
//! gone, which is what makes a rotation a rotation rather than an ever-growing
//! list of keys that were once trusted.
//!
//! A `kid` that is in neither set buys exactly one refresh. That is what
//! makes a fresh key usable before its timer comes round, and the bound is
//! what keeps an attacker from turning unknown key ids into a request
//! amplifier against the IdP.
//!
//! The refresh is lazy: it happens on the access that finds the interval
//! elapsed, not on a task of its own (spec 021 D-4). A cache that spawns its
//! own timer outlives the value that owns it, and this one is held by the app
//! for exactly as long as the app is serving.
//!
//! One fetch runs at a time and it has a limit. The lock over the sets is
//! never held across it, so a key that is current answers while an endpoint
//! that stays silent is being asked (spec 021 D-12).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rahi_types::{Error, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::discovery::Discovery;

/// How long a cached set is used before the next access refreshes it.
pub const DEFAULT_REFRESH_INTERVAL: Duration = Duration::from_secs(3600);

/// How long one fetch of the key set may take, whole (spec 021 D-12).
pub const FETCH_LIMIT: Duration = Duration::from_secs(10);

/// The clock the cache reads, in unix seconds. Injectable so a test can move
/// an hour without waiting one.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// The system clock, truncated to whole seconds.
#[must_use]
pub fn system_clock() -> Clock {
    Arc::new(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    })
}

/// One signing key, kept whole.
///
/// The `kid` is lifted out because that is what a token names; everything
/// else stays as rauthy sent it, so the crate that verifies a signature (spec
/// 022) reads the key material it needs without this one having to model
/// every key type first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jwk {
    /// The key id a token's header names.
    pub kid: String,
    /// The whole JWK as rauthy published it.
    pub document: serde_json::Value,
}

/// How the cache is built.
#[derive(Clone)]
pub struct JwksOptions {
    /// How long a set is current.
    pub interval: Duration,
    /// The clock the interval is measured against.
    pub clock: Clock,
}

impl std::fmt::Debug for JwksOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JwksOptions")
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

impl Default for JwksOptions {
    fn default() -> Self {
        Self {
            interval: DEFAULT_REFRESH_INTERVAL,
            clock: system_clock(),
        }
    }
}

/// The cached key sets.
#[derive(Debug)]
struct Sets {
    current: BTreeMap<String, Jwk>,
    previous: BTreeMap<String, Jwk>,
    refreshed_at: u64,
    /// Fetches that failed, and how the last one did: a caller that waited
    /// for one takes its answer instead of asking the same endpoint again.
    failed: u64,
    failure: Option<Error>,
}

impl Sets {
    fn is_stale(&self, now: u64, interval: u64) -> bool {
        now.saturating_sub(self.refreshed_at) >= interval
    }

    fn get(&self, kid: &str, now: u64, interval: u64) -> Option<Jwk> {
        if let Some(key) = self.current.get(kid) {
            return Some(key.clone());
        }
        let previous_expires_at = self.refreshed_at.saturating_add(interval);
        if now < previous_expires_at {
            return self.previous.get(kid).cloned();
        }
        None
    }
}

/// rauthy's key set, cached.
#[derive(Clone)]
pub struct Jwks {
    client: reqwest::Client,
    uri: String,
    interval: Duration,
    clock: Clock,
    limit: Duration,
    /// Locked for a lookup or a swap, never across a fetch.
    sets: Arc<Mutex<Sets>>,
    /// Held by the one caller that is fetching.
    fetching: Arc<Mutex<()>>,
}

impl std::fmt::Debug for Jwks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jwks")
            .field("uri", &self.uri)
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

impl Jwks {
    /// Fetch the key set named by `discovery` and start the interval.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the JWKS endpoint cannot be reached;
    /// [`Error::Validation`] when what it returns is not a JWK set.
    pub async fn load(discovery: &Discovery) -> Result<Self> {
        Self::load_with(discovery, JwksOptions::default()).await
    }

    /// [`Jwks::load`] with the interval and the clock named.
    ///
    /// # Errors
    ///
    /// As [`Jwks::load`].
    pub async fn load_with(discovery: &Discovery, options: JwksOptions) -> Result<Self> {
        let client = crate::back_channel::builder()?
            .build()
            .map_err(|err| Error::Config(format!("the loopback client cannot be built: {err}")))?;
        let uri = discovery.jwks_uri.clone();
        let current = fetch(&client, &uri, FETCH_LIMIT).await?;
        let now = (options.clock)();
        Ok(Self {
            client,
            uri,
            interval: options.interval,
            clock: options.clock,
            limit: FETCH_LIMIT,
            fetching: Arc::new(Mutex::new(())),
            sets: Arc::new(Mutex::new(Sets {
                current,
                previous: BTreeMap::new(),
                refreshed_at: now,
                failed: 0,
                failure: None,
            })),
        })
    }

    /// The key `kid` names.
    ///
    /// The interval is honoured first: an access that finds the set stale
    /// refreshes before it answers. A `kid` in neither set then buys one
    /// refresh, and is rejected if it is still absent.
    ///
    /// A key that is current never waits for a fetch somebody else started.
    ///
    /// # Errors
    ///
    /// [`Error::Unauthorized`] when no key with that id is published;
    /// [`Error::Upstream`] when the refresh could not reach the endpoint.
    pub async fn key(&self, kid: &str) -> Result<Jwk> {
        let interval = self.interval.as_secs();
        let failed = {
            let sets = self.sets.lock().await;
            let now = (self.clock)();
            if !sets.is_stale(now, interval)
                && let Some(key) = sets.get(kid, now, interval)
            {
                return Ok(key);
            }
            sets.failed
        };

        let _fetching = self.fetching.lock().await;
        let was_stale = {
            // Whoever held the gate may have answered this caller's question.
            let sets = self.sets.lock().await;
            if sets.failed != failed
                && let Some(failure) = &sets.failure
            {
                return Err(failure.clone());
            }
            let now = (self.clock)();
            let stale = sets.is_stale(now, interval);
            if !stale && let Some(key) = sets.get(kid, now, interval) {
                return Ok(key);
            }
            stale
        };

        self.rotate().await?;
        if was_stale && let Some(key) = self.held(kid, interval).await {
            return Ok(key);
        }
        if was_stale {
            // The refresh the interval owed is not the one an unknown `kid`
            // buys.
            self.rotate().await?;
        }
        self.held(kid, interval).await.ok_or_else(|| {
            Error::Unauthorized(format!(
                "no signing key with id {kid:?} is published at {}",
                self.uri
            ))
        })
    }

    /// Refresh now, whatever the interval says.
    ///
    /// # Errors
    ///
    /// As [`Jwks::key`].
    pub async fn refresh(&self) -> Result<()> {
        let _fetching = self.fetching.lock().await;
        self.rotate().await
    }

    async fn held(&self, kid: &str, interval: u64) -> Option<Jwk> {
        let sets = self.sets.lock().await;
        sets.get(kid, (self.clock)(), interval)
    }

    /// The key ids currently published, for a probe or a log line.
    pub async fn key_ids(&self) -> Vec<String> {
        self.sets.lock().await.current.keys().cloned().collect()
    }

    /// Fetch, and move the set that was current into the previous slot. The
    /// caller holds `fetching`.
    async fn rotate(&self) -> Result<()> {
        let fetched = fetch(&self.client, &self.uri, self.limit).await;
        let mut sets = self.sets.lock().await;
        match fetched {
            Ok(fetched) => {
                sets.previous = std::mem::replace(&mut sets.current, fetched);
                sets.refreshed_at = (self.clock)();
                sets.failure = None;
                Ok(())
            }
            Err(err) => {
                sets.failed = sets.failed.wrapping_add(1);
                sets.failure = Some(err.clone());
                Err(err)
            }
        }
    }
}

/// One JWKS fetch, keyed by `kid`, ended after `limit`.
async fn fetch(
    client: &reqwest::Client,
    uri: &str,
    limit: Duration,
) -> Result<BTreeMap<String, Jwk>> {
    let response = client
        .get(uri)
        .timeout(limit)
        .send()
        .await
        .map_err(|err| unreachable(uri, limit, &err))?;
    let status = response.status();
    if !status.is_success() {
        return Err(Error::Upstream(format!(
            "the key set at {uri} answered {status}"
        )));
    }
    let document: serde_json::Value = response.json().await.map_err(|err| {
        if err.is_timeout() {
            unreachable(uri, limit, &err)
        } else {
            Error::Validation(format!("the key set at {uri} is not JSON: {err}"))
        }
    })?;

    let keys = document
        .get("keys")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| Error::Validation(format!("the key set at {uri} has no \"keys\" array")))?;

    let mut set = BTreeMap::new();
    for key in keys {
        let Some(kid) = key.get("kid").and_then(serde_json::Value::as_str) else {
            return Err(Error::Validation(format!(
                "a key at {uri} carries no \"kid\", so no token could name it"
            )));
        };
        set.insert(
            kid.to_owned(),
            Jwk {
                kid: kid.to_owned(),
                document: key.clone(),
            },
        );
    }
    Ok(set)
}

/// The endpoint could not be asked, or did not answer within `limit`.
fn unreachable(uri: &str, limit: Duration, err: &reqwest::Error) -> Error {
    if err.is_timeout() {
        return Error::Upstream(format!("the key set at {uri} gave no answer in {limit:?}"));
    }
    Error::Upstream(format!("the key set at {uri} is unreachable: {err}"))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::Instant;

    use axum::Router;
    use axum::routing::get;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(1);
    const INTERVAL: u64 = 600;

    /// A cache over an endpoint that publishes `key-a`, accepts every
    /// connection, and stops answering when `silent` is set.
    struct Fixture {
        jwks: Jwks,
        silent: Arc<AtomicBool>,
        fetches: Arc<AtomicU64>,
        now: Arc<AtomicU64>,
        server: tokio::task::JoinHandle<()>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.server.abort();
        }
    }

    async fn fixture() -> Fixture {
        let silent = Arc::new(AtomicBool::new(false));
        let fetches = Arc::new(AtomicU64::new(0));
        let (quiet, count) = (Arc::clone(&silent), Arc::clone(&fetches));
        let app = Router::new().route(
            "/certs",
            get(move || {
                count.fetch_add(1, Ordering::SeqCst);
                let quiet = quiet.load(Ordering::SeqCst);
                async move {
                    if quiet {
                        std::future::pending::<()>().await;
                    }
                    r#"{"keys":[{"kid":"key-a"}]}"#
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a free port");
        let uri = format!("http://{}/certs", listener.local_addr().expect("bound"));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let now = Arc::new(AtomicU64::new(1_767_225_600));
        let clock = Arc::clone(&now);
        let discovery = Discovery {
            issuer: String::new(),
            authorization_endpoint: String::new(),
            token_endpoint: String::new(),
            userinfo_endpoint: String::new(),
            end_session_endpoint: String::new(),
            jwks_uri: uri,
            revocation_endpoint: None,
        };
        let mut jwks = Jwks::load_with(
            &discovery,
            JwksOptions {
                interval: Duration::from_secs(INTERVAL),
                clock: Arc::new(move || clock.load(Ordering::SeqCst)),
            },
        )
        .await
        .expect("the endpoint answers the load");
        jwks.limit = LIMIT;
        Fixture {
            jwks,
            silent,
            fetches,
            now,
            server,
        }
    }

    /// A current key answers while the endpoint is asked for another one and
    /// stays silent, and the one who asked gets an error, not a wait.
    #[tokio::test]
    async fn a_current_key_does_not_wait_for_a_silent_endpoint() {
        let f = fixture().await;
        f.silent.store(true, Ordering::SeqCst);
        let asking = tokio::spawn({
            let jwks = f.jwks.clone();
            async move { jwks.key("key-new").await }
        });
        while f.fetches.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }

        let known = tokio::time::timeout(Duration::from_secs(20), f.jwks.key("key-a"))
            .await
            .expect("the current key answers")
            .expect("it is published");
        assert_eq!(known.kid, "key-a");
        assert!(!asking.is_finished(), "the fetch was still under way");

        let refused = tokio::time::timeout(Duration::from_secs(20), asking)
            .await
            .expect("the fetch ends by itself")
            .expect("no panic")
            .expect_err("the endpoint said nothing");
        assert_eq!(refused.kind(), "upstream");
    }

    /// Callers that find the set stale together share one silent fetch: they
    /// all fail after one limit, not one after the other.
    #[tokio::test]
    async fn callers_waiting_on_a_silent_endpoint_fail_together() {
        let f = fixture().await;
        f.silent.store(true, Ordering::SeqCst);
        f.now.fetch_add(INTERVAL, Ordering::SeqCst);
        let started = Instant::now();
        let waiting: Vec<_> = (0..20)
            .map(|_| {
                let jwks = f.jwks.clone();
                tokio::spawn(async move { jwks.key("key-a").await })
            })
            .collect();
        for one in waiting {
            let err = tokio::time::timeout(Duration::from_secs(60), one)
                .await
                .expect("it ends by itself")
                .expect("no panic")
                .expect_err("the endpoint said nothing");
            assert_eq!(err.kind(), "upstream");
        }
        assert!(started.elapsed() < LIMIT * 10, "{:?}", started.elapsed());
        assert_eq!(
            f.fetches.load(Ordering::SeqCst),
            2,
            "the load and one fetch"
        );

        // The failure is not kept: the next caller asks again.
        f.silent.store(false, Ordering::SeqCst);
        assert_eq!(f.jwks.key("key-a").await.expect("it is back").kid, "key-a");
    }
}
