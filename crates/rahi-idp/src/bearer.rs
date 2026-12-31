//! The bearer credential: rauthy's, validated here, never minted here
//! (spec 025 B-1, B-3, B-4, B-5, B-6, B-10, B-11, B-12).
//!
//! **This file accepts credentials and creates none.** There is no key here
//! to hash, no token table to compare against, and no code path that returns
//! a secret to a caller. A request either presents a JWT that rauthy signed,
//! for this audience, inside its lifetime, or it presents nothing this cell
//! will act on. That is the whole of B-1, and it is a property of what is
//! absent from this module rather than of anything written in it.
//!
//! Validation is local (D-1). The signature is checked against the JWKS cache
//! of spec 021, which is the same cache the id token path uses and refreshes
//! on rotation, so an API call costs no round-trip to rauthy and the IdP is
//! not a hot dependency of the data path. What that buys in availability it
//! pays for in immediacy: a token stays valid until it expires, and the two
//! things that shorten that window are short lifetimes and the `jti`
//! deny-list of B-5.
//!
//! Three refusals in here are worth naming, because each of them is a place
//! where the obvious alternative is a vulnerability:
//!
//! - **A token without this resource in `aud` is refused** (B-3, D-2), even
//!   when its signature, issuer, and lifetime are perfect. A token minted for
//!   another resource behind the same IdP would otherwise be replayable here
//!   by whoever it was handed to (RFC 8707).
//! - **A token whose subject is a client rather than a person is refused**
//!   unless the route said otherwise (B-4). A client credentials grant is a
//!   machine acting as itself, and a route written for a person's data is not
//!   a route that reviewed that case.
//! - **A request carrying both a cookie and an `Authorization` header is
//!   refused** (B-10). Preferring one over the other is a rule, and a rule
//!   for resolving that ambiguity is a confused deputy waiting for somebody
//!   to find which half of it the audit read.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use rahi_kernel::Kernel;
use rahi_store::StoreHandle;
use rahi_types::{Config, CookieScheme, Error, Principal, Result, UnixSeconds};
use serde::Deserialize;

use crate::config::AUTH_PREFIX;
use crate::envelope::{Cookie, cookie_value};
use crate::jwks::Jwks;
use crate::principal::IdpClaims;
use crate::resource::Resource;
use crate::route_pattern::RoutePattern;
use crate::scope;
use crate::session::{
    ALG_RS256, Audience, Clock, JwtHeader, answer, decode_segment, system_clock, verify_rs256,
};

/// The credential scheme, matched case-insensitively per RFC 7235 §2.1.
pub const BEARER_SCHEME: &str = "bearer";
/// How far outside its window a token is still accepted, in seconds (B-3).
pub const LEEWAY_SECONDS: u64 = 60;

/// The hard maximum of `exp - iat` the bearer check admits, whatever a
/// manifest declares (spec 043 B-6: L_max, checked without reading any
/// manifest). The same number as the manifest's own bound and rauthy's
/// client limit, asserted equal at compile time.
pub const L_MAX_SECONDS: u64 = 86_400;

const _: () = assert!(L_MAX_SECONDS == rahi_kernel::manifest::MAX_ACCESS_TOKEN_LIFETIME_SECS);
/// The revocation lag: how long a deny-listed `jti` is remembered (B-5).
///
/// One access token lifetime. A deny-list entry that outlived the token it
/// names would be holding memory for a credential nobody can present, and one
/// that expired sooner would leave a window where the revocation had lapsed
/// but the token had not.
pub const DEFAULT_REVOCATION_LAG: Duration = Duration::from_secs(900);
/// The cache-key prefix every deny-list entry carries.
pub const DENYLIST_PREFIX: &str = "jti";
/// The rate limit group token-authenticated requests are counted in (B-12).
pub const RATE_LIMIT_GROUP: &str = "bearer";
/// The cache-key prefix the counters carry, shared with spec 020's limiter.
pub const RATE_LIMIT_PREFIX: &str = "rl";
/// The counting window, in seconds. One minute, as at the edge.
pub const RATE_LIMIT_WINDOW_SECONDS: u64 = 60;
/// The ceiling of the bearer group, per `(client_id, sub)` per window (B-12).
pub const DEFAULT_RATE_LIMIT: u32 = 300;
/// The decision kind a service-token refusal is recorded under (B-4).
pub const DECISION_SERVICE_DENIED: &str = "resource.service";
/// How rauthy names a client that registered itself: every such id starts
/// with this, and rauthy refuses the character `$` in the id of a client an
/// administrator creates (spec 074 B-2).
pub const SELF_REGISTERED_PREFIX: &str = "dyn$";
/// The RFC 6750 error code an unusable credential answers with.
pub const ERROR_INVALID_TOKEN: &str = "invalid_token";
/// The RFC 6750 error code a malformed credential answers with.
pub const ERROR_INVALID_REQUEST: &str = "invalid_request";

/// What a validated access token said, carried beside the [`Principal`].
///
/// The principal is what spec 022 built for a cookie session, transcribed
/// from the same claims (B-4), so a handler that reads `Authenticated` cannot
/// tell which credential resolved it and does not need to. What is here
/// instead is what only a token has: the client that presented it, the scopes
/// it was granted, and the id the deny-list names it by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bearer {
    /// The client rauthy issued this token to, from `azp`.
    pub client_id: String,
    /// The principal the token describes.
    pub principal: Principal,
    /// The scopes it was granted (B-9).
    pub scopes: BTreeSet<String>,
    /// The token id, when rauthy minted one (B-5).
    pub jti: Option<String>,
    /// Whether the subject names the client itself rather than a person
    /// (the client credentials grant, B-4).
    pub service: bool,
}

impl Bearer {
    /// Whether the token carries `scope`, matched exactly (B-9).
    #[must_use]
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes.contains(scope)
    }

    /// The rate limit identity: the `(client_id, sub)` pair (B-12).
    ///
    /// Not the client address of spec 024: two agent runtimes behind one
    /// egress address are two budgets, and one user's runtime exhausting the
    /// other's would be a denial of service with no attacker in it. Spec 026
    /// keys its concurrency budget on the same pair.
    #[must_use]
    pub fn identity(&self) -> String {
        format!("{}:{}", self.client_id, self.principal.sub.as_str())
    }
}

/// The claims of a rauthy access token.
///
/// Deliberately partial, like [`IdpClaims`]: `azp` is the client, `scope` is
/// the grant, `jti` names the token, and the rest is the registered set every
/// check below reads. rauthy sends more and is free to send more still.
#[derive(Clone, Debug, Deserialize)]
struct AccessClaims {
    iss: String,
    aud: Audience,
    exp: u64,
    #[serde(default)]
    nbf: Option<u64>,
    /// When rauthy minted it. Read by the subject deny-list, which refuses a
    /// token issued before the revocation and admits one issued after
    /// (spec 038 B-5).
    #[serde(default)]
    iat: Option<u64>,
    #[serde(default)]
    jti: Option<String>,
    #[serde(default)]
    azp: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(flatten)]
    claims: IdpClaims,
}

/// What counting a token-authenticated request decided (B-12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// Inside the ceiling.
    Admitted,
    /// The window is spent; this many seconds remain in it.
    Spent {
        /// Seconds until the window rolls.
        retry_after: u64,
    },
}

/// The resource server: what validates a bearer credential (B-3).
#[derive(Clone)]
pub struct ResourceServer {
    resource: Arc<Resource>,
    jwks: Jwks,
    store: StoreHandle,
    kernel: Kernel,
    scheme: CookieScheme,
    lag: Duration,
    lifetime: u64,
    rate_limit: u32,
    clock: Clock,
}

impl std::fmt::Debug for ResourceServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResourceServer")
            .field("resource", &self.resource.as_str())
            .field("lag", &self.lag)
            .field("rate_limit", &self.rate_limit)
            .finish_non_exhaustive()
    }
}

impl ResourceServer {
    /// Build the resource server over the cell's parts.
    ///
    /// `jwks` is the cache of spec 021 and is cloned, not rebuilt: it holds
    /// its key sets behind a shared handle, so the session path and this one
    /// see the same rotation at the same moment.
    #[must_use]
    pub fn new(
        config: &Config,
        resource: Resource,
        jwks: Jwks,
        store: StoreHandle,
        kernel: Kernel,
    ) -> Self {
        Self {
            resource: Arc::new(resource),
            jwks,
            store,
            kernel,
            scheme: config.cookie_scheme,
            lag: DEFAULT_REVOCATION_LAG,
            lifetime: L_MAX_SECONDS,
            rate_limit: DEFAULT_RATE_LIMIT,
            clock: system_clock(),
        }
    }

    /// Read the clock from `clock` rather than from the system.
    #[must_use]
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// Remember a deny-listed `jti` for `lag` (B-5).
    #[must_use]
    pub const fn with_revocation_lag(mut self, lag: Duration) -> Self {
        self.lag = lag;
        self
    }

    /// Set the ceiling of the bearer rate limit group (B-12).
    #[must_use]
    pub const fn with_rate_limit(mut self, per_minute: u32) -> Self {
        self.rate_limit = per_minute;
        self
    }

    /// Remember a revocation for as long as a token of `lifetime` can still
    /// validate (spec 038 B-4, D-7).
    ///
    /// The manifest names the lifetime and
    /// [`crate::revoke::denylist_ttl`] turns it into the accepted validity,
    /// which is longer: the leeway on either end of the window is time a
    /// revoked token would otherwise come back to life in.
    #[must_use]
    pub fn with_lifetime(mut self, lifetime: Duration) -> Self {
        // Spec 043 B-6: L bounds every admitted token, not only preflight's
        // report; a server never given one enforces L_max alone.
        self.lifetime = lifetime.as_secs().min(L_MAX_SECONDS);
        self.with_revocation_lag(crate::revoke::denylist_ttl(lifetime))
    }

    /// The lifetime ceiling L this server enforces on `exp - iat`.
    #[must_use]
    pub const fn lifetime_ceiling(&self) -> u64 {
        self.lifetime
    }

    /// The cache group the deny-lists live in (spec 038 B-5).
    #[must_use]
    pub const fn store(&self) -> &StoreHandle {
        &self.store
    }

    /// What this cell is, and what every token must be addressed to.
    #[must_use]
    pub fn resource(&self) -> &Resource {
        &self.resource
    }

    /// The revocation lag an operator is owed a number for (B-5).
    ///
    /// `preflight` reports it and the deployment documentation states it: a
    /// token that is not introspected is a token that stays good for this
    /// long after it is revoked, and an operator who does not know the number
    /// cannot reason about an incident.
    #[must_use]
    pub const fn revocation_lag(&self) -> Duration {
        self.lag
    }

    /// How this cell scopes its cookies, which is how B-10 recognises one.
    #[must_use]
    pub const fn cookie_scheme(&self) -> CookieScheme {
        self.scheme
    }

    /// The current time, from the injected clock.
    #[must_use]
    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    /// The cache key one deny-listed token id lives under.
    #[must_use]
    pub fn denylist_key(jti: &str) -> String {
        format!("{DENYLIST_PREFIX}:{jti}")
    }

    /// Deny-list `jti` for the revocation lag (B-5).
    ///
    /// The writers are the logout path of spec 022 and the operator verb of
    /// spec 030. The entry lives in the store's cache group, which is
    /// derived state: a restart forgets it, and a restart also drops every
    /// cached assertion and re-reads the roles, so the window this bounds is
    /// bounded by the restart too.
    ///
    /// # Errors
    ///
    /// The store's error when the cache group refuses the write.
    pub async fn deny(&self, jti: &str) -> Result<()> {
        // Spec 043 B-6: a durable row, retained (D-10), not a cache entry.
        crate::revoke::record_jti(&self.store, jti, self.now()).await
    }

    /// Whether `jti` is deny-listed and not yet past its own expiry (B-5).
    ///
    /// The entry carries the moment it stops mattering as well as a TTL,
    /// because the cache group's expiry is the store's business and the bound
    /// this crate promises is its own.
    ///
    /// # Errors
    ///
    /// The store's error when the cache group cannot be reached. A deny-list
    /// this cell cannot read is a deny-list it must not act as if were empty.
    pub async fn is_denied(&self, jti: &str) -> Result<bool> {
        crate::revoke::is_jti_revoked(&self.store, jti).await
    }

    /// Validate one bearer credential (B-3, B-4, B-5).
    ///
    /// Seven checks and no shortcut through any of them: RS256 under a key
    /// rauthy published, the issuer, the lifetime with
    /// [`LEEWAY_SECONDS`] of leeway, the audience, a subject, that a service
    /// is a client an administrator created (spec 074 B-2), and the
    /// deny-list.
    ///
    /// # Errors
    ///
    /// [`Error::Unauthorized`] for every way a token can fail to be one this
    /// cell will act on; [`Error::Upstream`] when the key set or the cache
    /// group cannot be reached, which is this cell failing rather than the
    /// credential.
    pub async fn validate(&self, token: &str) -> Result<Bearer> {
        let (signing_input, signature) = token
            .rsplit_once('.')
            .ok_or_else(|| Error::Unauthorized("the token is not a three-part JWT".to_owned()))?;
        let (header, payload) = signing_input
            .rsplit_once('.')
            .ok_or_else(|| Error::Unauthorized("the token is not a three-part JWT".to_owned()))?;

        let header: JwtHeader = decode_segment(header, "header")?;
        if header.alg != ALG_RS256 {
            return Err(Error::Unauthorized(format!(
                "the token is signed with {:?} and this chassis accepts {ALG_RS256} only",
                header.alg
            )));
        }
        let kid = header
            .kid
            .ok_or_else(|| Error::Unauthorized("the token's header names no key id".to_owned()))?;
        let jwk = self.jwks.key(&kid).await?;
        verify_rs256(&jwk.document, signing_input, signature)?;

        let claims: AccessClaims = decode_segment(payload, "payload")?;
        let issuer = self.resource.authorization_server();
        if claims.iss != issuer {
            return Err(Error::Unauthorized(format!(
                "the token is issued by {:?} and this cell's issuer is {issuer:?}",
                claims.iss
            )));
        }
        let now = self.now();
        let iat = self.admit_lifetime(&claims, now)?;
        // Spec 043 B-6b: the floor refuses every token issued at or before
        // it, inclusively, whatever its `exp`.
        if let Some(before) = self.store.revocation_floor().await?
            && iat <= before
        {
            return Err(Error::Unauthorized(format!(
                "the token was issued at {iat}, at or before this cell's revocation floor \
                 {before}; refresh it"
            )));
        }
        // RFC 8707, and the reason this whole module can be trusted beside
        // another resource server on the same IdP: a token addressed
        // somewhere else is not admitted here however well formed it is.
        // The two forms of this origin are one resource (spec 052 D-4).
        if !self.resource.forms().any(|form| claims.aud.contains(form)) {
            return Err(Error::Unauthorized(format!(
                "the token's audience does not include this resource {:?}",
                self.resource.audience()
            )));
        }
        let sub = claims.claims.subject()?;
        let client_id = claims
            .azp
            .as_deref()
            .map(str::trim)
            .filter(|azp| !azp.is_empty())
            .ok_or_else(|| {
                Error::Unauthorized(
                    "the token names no authorised party, so no client presented it".to_owned(),
                )
            })?
            .to_owned();
        let service = client_id == sub.as_str();
        // Spec 074 B-2: a service client is one an administrator created. A
        // person's token through a self-registered client names the person in
        // `sub`, so it is not this case.
        if service && client_id.starts_with(SELF_REGISTERED_PREFIX) {
            return Err(Error::Unauthorized(
                "a client that registered itself cannot act as a service; \
                 an administrator creates a service client"
                    .to_owned(),
            ));
        }
        if let Some(jti) = claims.jti.as_deref()
            && self.is_denied(jti).await?
        {
            return Err(Error::Unauthorized(
                "this token has been revoked".to_owned(),
            ));
        }
        // Spec 038 B-5: the same question asked of the person rather than of
        // the token, so one call ends every token a subject holds without
        // the operator having to have collected their ids.
        if crate::revoke::is_subject_denied(&self.store, sub.as_str(), claims.iat).await? {
            return Err(Error::Unauthorized(
                "every token issued to this subject before the revocation has been revoked"
                    .to_owned(),
            ));
        }

        Ok(Bearer {
            service,
            client_id,
            // D-13: the instant rauthy issued these claims is the token's
            // own `iat`, not the instant this cell happened to read them.
            principal: crate::principal::principal(sub, &claims.claims, UnixSeconds::new(iat)),
            scopes: claims
                .scope
                .as_deref()
                .map(scope::parse)
                .unwrap_or_default(),
            jti: claims.jti,
        })
    }

    /// The admission refusals of spec 043 B-6 besides the floor, by checked
    /// arithmetic only; the token's `iat` when it is admitted.
    ///
    /// A token needs an `iat`; `exp < iat` is refused by a checked
    /// subtraction; `exp - iat` above [`L_MAX_SECONDS`] is refused without
    /// reading any manifest, and above this server's L too; a token from
    /// more than [`LEEWAY_SECONDS`] in the future is refused; and every sum
    /// that overflows refuses rather than saturates. Claims outside
    /// `0..=u64::MAX` never reach here: they do not decode as `u64`.
    fn admit_lifetime(&self, claims: &AccessClaims, now: u64) -> Result<u64> {
        let refuse = |why: &str| Err(Error::Unauthorized(why.to_owned()));
        let Some(iat) = claims.iat else {
            return refuse("the token carries no iat, so its age cannot be bounded");
        };
        let Some(span) = claims.exp.checked_sub(iat) else {
            return refuse("the token expires before it was issued");
        };
        if span > L_MAX_SECONDS {
            return refuse("the token's lifetime exceeds the 86,400-second maximum");
        }
        if span > self.lifetime {
            return Err(Error::Unauthorized(format!(
                "the token's lifetime of {span} seconds exceeds this cell's ceiling of {}",
                self.lifetime
            )));
        }
        let Some(horizon) = now.checked_add(LEEWAY_SECONDS) else {
            return refuse("the clock is beyond the range a token can be checked in");
        };
        if iat > horizon {
            return refuse("the token was issued in the future");
        }
        let Some(valid_until) = claims.exp.checked_add(LEEWAY_SECONDS) else {
            return refuse("the token's expiry is beyond the range a token can be checked in");
        };
        if valid_until <= now {
            return refuse("the token has expired");
        }
        if claims.nbf.is_some_and(|nbf| nbf > horizon) {
            return refuse("the token is not valid yet");
        }
        Ok(iat)
    }

    /// Count one token-authenticated request in the bearer group (B-12).
    ///
    /// # Errors
    ///
    /// The store's error when the counters cannot be reached. A limiter that
    /// cannot count does not admit (spec 024 B-5).
    pub async fn count(&self, bearer: &Bearer) -> Result<Admission> {
        let now = self.now();
        let window = now / RATE_LIMIT_WINDOW_SECONDS;
        let key = format!(
            "{RATE_LIMIT_PREFIX}:{RATE_LIMIT_GROUP}:{}:{window}",
            bearer.identity()
        );
        let count = self.store.counter_add(&key, 1).await?;
        if count > i64::from(self.rate_limit) {
            return Ok(Admission::Spent {
                retry_after: RATE_LIMIT_WINDOW_SECONDS - (now % RATE_LIMIT_WINDOW_SECONDS),
            });
        }
        Ok(Admission::Admitted)
    }
}

/// One declared bearer route: a prefix or one exact path, and whether a
/// service may call it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BearerRoute {
    prefix: String,
    exact: bool,
    service_callable: bool,
}

impl BearerRoute {
    /// The path prefix this declaration covers, or the whole path when
    /// [`is_exact`](Self::is_exact) holds.
    #[must_use]
    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    /// Whether the declaration covers its one path and nothing below it.
    #[must_use]
    pub const fn is_exact(&self) -> bool {
        self.exact
    }

    fn matches(&self, path: &str) -> bool {
        if self.exact {
            path == self.prefix
        } else {
            path.starts_with(self.prefix.as_str())
        }
    }

    /// Whether a client credentials token reaches it (B-4).
    #[must_use]
    pub const fn is_service_callable(&self) -> bool {
        self.service_callable
    }
}

/// One declared route with an id in its path (spec 077 B-1).
#[derive(Clone, Debug, PartialEq, Eq)]
struct PatternRoute {
    method: Method,
    /// As the app wrote it, for the refusal of [`BearerRoutes::check`].
    written: String,
    /// The pattern, or what is wrong with it: an invalid one matches nothing.
    pattern: std::result::Result<RoutePattern, String>,
}

impl PatternRoute {
    /// Whether both declare the same route: the id's name does not count.
    fn is_same_route(&self, other: &Self) -> bool {
        self.method == other.method
            && match (&self.pattern, &other.pattern) {
                (Ok(ours), Ok(theirs)) => ours == theirs,
                _ => self.written == other.written,
            }
    }

    /// Spec 077 B-2: the method, the path, and the route axum matched.
    fn decides(&self, method: &Method, path: &str, matched: Option<&str>) -> bool {
        // axum answers HEAD with the GET handler.
        let same_method =
            self.method == *method || (self.method == Method::GET && *method == Method::HEAD);
        same_method
            && self.pattern.as_ref().is_ok_and(|pattern| {
                pattern.covers(path) && matched.is_some_and(|matched| pattern.names(matched))
            })
    }
}

/// Where a bearer credential is accepted, declared by the app (B-11, B-4).
///
/// The declaration is the point. A route's credential kind is a fact the app
/// states when it mounts the route, not something a layer infers from the
/// headers of the request in front of it: inferring it means a request
/// decides which rules apply to it, and the rule this one would be choosing
/// is whether CSRF applies.
///
/// ```no_run
/// # use rahi_idp::BearerRoutes;
/// let routes = BearerRoutes::new().route("/api").service_route("/api/ingest");
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BearerRoutes {
    entries: Vec<BearerRoute>,
    patterns: Vec<PatternRoute>,
}

impl BearerRoutes {
    /// No declarations.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            patterns: Vec::new(),
        }
    }

    /// Accept a person's token on everything under `prefix`.
    #[must_use]
    pub fn route(self, prefix: &str) -> Self {
        self.declared(prefix, false, false)
    }

    /// Accept a person's token *or* a client credentials token under `prefix`
    /// (B-4).
    ///
    /// The one way a machine acting as itself reaches a route: somebody wrote
    /// this call, in the spec that owns the route, having thought about what
    /// a principal with no person behind it means there.
    #[must_use]
    pub fn service_route(self, prefix: &str) -> Self {
        self.declared(prefix, false, true)
    }

    /// Accept a person's token *or* a client credentials token on `path`
    /// itself, and on nothing below it (B-4, D-14).
    ///
    /// On `path` this declaration is the one that applies, whatever prefix
    /// also covers it. Every other path is decided by the remaining
    /// declarations, so declare the surrounding prefix with
    /// [`route`](Self::route) to keep the rest of the subtree a person's:
    ///
    /// ```
    /// # use rahi_idp::{BearerRoute, BearerRoutes};
    /// let routes = BearerRoutes::new()
    ///     .route("/api")
    ///     .service_route_exact("/api/ingest");
    /// let service = |path| routes.covers(path).map(BearerRoute::is_service_callable);
    /// assert_eq!(service("/api/ingest"), Some(true));
    /// assert_eq!(service("/api/ingest/batch"), Some(false));
    /// ```
    ///
    /// The comparison is on the request's path as it arrived, so a trailing
    /// slash names another path, as it does to the router.
    #[must_use]
    pub fn service_route_exact(self, path: &str) -> Self {
        self.declared(path, true, true)
    }

    /// Accept a person's token *or* a client credentials token on one route
    /// with an id in its path (spec 077).
    ///
    /// `pattern` is the whole route as the router knows it, with exactly one
    /// `{id}` segment. The declaration decides only for `method` and only for
    /// a request axum matched to this very route, so a fixed route beside it
    /// stays closed. Declare the surrounding prefix with
    /// [`route`](Self::route) to keep the rest of the subtree a person's:
    ///
    /// ```
    /// # use axum::http::Method;
    /// # use rahi_idp::BearerRoutes;
    /// let routes = BearerRoutes::new()
    ///     .route("/api")
    ///     .service_route_pattern(Method::POST, "/api/things/{id}/parts");
    /// assert!(routes.check().is_ok());
    /// ```
    ///
    /// The id is one or more letters, digits, `-`, `.`, `_` or `~`, and not
    /// `.` or `..`. A request with any other id, a percent-encoded one
    /// included, is decided by the remaining declarations, although axum
    /// would route it here.
    ///
    /// An invalid pattern matches nothing, and `serve` refuses to start on it
    /// ([`check`](Self::check)). A valid pattern that no mounted route has is
    /// never used, and nothing reports it. `GET` includes `HEAD`.
    #[must_use]
    pub fn service_route_pattern(mut self, method: Method, pattern: &str) -> Self {
        let route = PatternRoute {
            method,
            written: pattern.to_owned(),
            pattern: RoutePattern::parse(pattern),
        };
        self.patterns.retain(|known| !known.is_same_route(&route));
        self.patterns.push(route);
        self
    }

    /// Judge every declared pattern (spec 077 B-5). `serve` calls this before
    /// it listens; a composition of its own calls it itself.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] naming the first invalid pattern and the reason.
    pub fn check(&self) -> Result<()> {
        for route in &self.patterns {
            if let Err(why) = &route.pattern {
                return Err(Error::Config(format!(
                    "the service route pattern {} {:?} is not valid: {why} (spec 077 B-5)",
                    route.method, route.written
                )));
            }
        }
        Ok(())
    }

    fn declared(mut self, prefix: &str, exact: bool, service_callable: bool) -> Self {
        self.entries
            .retain(|entry| entry.prefix != prefix || entry.exact != exact);
        self.entries.push(BearerRoute {
            prefix: prefix.to_owned(),
            exact,
            service_callable,
        });
        self
    }

    /// The declaration covering `path`: the one naming exactly this path, or
    /// else the longest matching prefix. A route declared by
    /// [`service_route_pattern`](Self::service_route_pattern) is not among
    /// them, because a path alone does not decide it.
    #[must_use]
    pub fn covers(&self, path: &str) -> Option<&BearerRoute> {
        self.entries
            .iter()
            .filter(|entry| entry.matches(path))
            .max_by_key(|entry| (entry.exact, entry.prefix.len()))
    }

    /// Whether this request's route is declared, and then whether a service
    /// may call it: the exact path, then a pattern, then the longest prefix
    /// (spec 077 B-4).
    fn decide(&self, method: &Method, path: &str, matched: Option<&str>) -> Option<bool> {
        let covering = self.covers(path);
        if !covering.is_some_and(BearerRoute::is_exact)
            && self
                .patterns
                .iter()
                .any(|route| route.decides(method, path, matched))
        {
            return Some(true);
        }
        covering.map(BearerRoute::is_service_callable)
    }

    /// Whether a declared pattern has the form of `path` (spec 077 B-6).
    fn has_pattern_for(&self, path: &str) -> bool {
        self.patterns
            .iter()
            .filter_map(|route| route.pattern.as_ref().ok())
            .any(|pattern| pattern.covers(path))
    }

    /// Every prefix and exact declaration, in the order it was made.
    #[must_use]
    pub fn entries(&self) -> &[BearerRoute] {
        &self.entries
    }
}

/// The process-wide union of every declaration this process applied.
static DECLARED: Mutex<BearerRoutes> = Mutex::new(BearerRoutes::new());

/// Publish `routes` into the process-wide declaration.
///
/// [`RequireBearer::new`] calls this, so applying the layer is what publishes.
pub fn publish(routes: &BearerRoutes) {
    let mut declared = DECLARED.lock().unwrap_or_else(PoisonError::into_inner);
    for entry in &routes.entries {
        if !declared.entries.contains(entry) {
            declared.entries.push(entry.clone());
        }
    }
    for route in &routes.patterns {
        if !declared
            .patterns
            .iter()
            .any(|known| known.is_same_route(route))
        {
            declared.patterns.push(route.clone());
        }
    }
}

/// The process-wide declaration, as a value.
#[must_use]
pub fn declared() -> BearerRoutes {
    DECLARED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Whether `path` was declared a bearer route (B-11).
///
/// The CSRF check of spec 020 defends ambient credentials, and a bearer token
/// is not ambient: it is attached by the client that holds it, so a
/// cross-origin page cannot cause it to be sent. This predicate is how the
/// composer states that exemption from the declaration rather than from the
/// shape of a request. The identity crate is a peer of the edge and never a
/// dependency of it (spec 021 D-6), so the fact lives here and the composer
/// applies it, exactly as spec 022 B-8's rate limit does.
///
/// It sees no method and no matched route, so it is also true for a path that
/// only has the form of a declared pattern (spec 077 B-6).
#[must_use]
pub fn is_bearer_route(path: &str) -> bool {
    let declared = declared();
    declared.covers(path).is_some() || declared.has_pattern_for(path)
}

/// The bearer gate: a resource server, and where its credential is accepted.
#[derive(Clone, Debug)]
pub struct RequireBearer {
    server: ResourceServer,
    routes: Arc<BearerRoutes>,
}

impl RequireBearer {
    /// Accept `server`'s credential on `routes`, and publish the declaration.
    #[must_use]
    pub fn new(server: ResourceServer, routes: BearerRoutes) -> Self {
        publish(&routes);
        Self {
            server,
            routes: Arc::new(routes),
        }
    }

    /// The resource server this gate validates against.
    #[must_use]
    pub const fn server(&self) -> &ResourceServer {
        &self.server
    }

    /// The routes this gate accepts a credential on.
    #[must_use]
    pub fn routes(&self) -> &BearerRoutes {
        &self.routes
    }
}

/// Wrap `router` in the bearer gate (B-3, B-6, B-10, B-11).
///
/// **Apply it where the paths are whole**, outside every `nest`, because the
/// declaration selects by path prefix and axum hands a nested router the path
/// with its prefix already removed. That is the same placement spec 020's
/// rate limiter takes, and for the same reason.
///
/// A scope gate goes inside this one: it reads the credential this layer
/// resolved. Spec 022's session layer may be inside or outside; a request
/// carrying both credentials is refused either way (B-10), and the challenge
/// of B-6 is attached to a 401 that comes back from within.
///
/// ```no_run
/// # use rahi_idp::{BearerRoutes, RequireBearer, ResourceServer, with_bearer};
/// # fn compose(server: ResourceServer, app: axum::Router) -> axum::Router {
/// let routes = BearerRoutes::new().route("/api");
/// with_bearer(RequireBearer::new(server, routes), app)
/// # }
/// ```
pub fn with_bearer<S>(require: RequireBearer, router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(from_fn_with_state(require, authenticate))
}

/// Resolve a bearer credential, or answer the challenge that bootstraps one.
pub async fn authenticate(
    State(require): State<RequireBearer>,
    request: Request,
    next: Next,
) -> Response {
    let server = &require.server;
    // rauthy's own subtree is forwarded raw (spec 021 B-2) and nothing in it
    // is addressed to this resource server: its registration endpoint takes a
    // bearer token rauthy issued for itself (B-7), its device grant is a flow
    // this chassis has no leg of (B-8), and its authorization endpoint sees a
    // browser carrying rauthy's own cookies. This layer reads none of it.
    if is_proxy_path(request.uri().path()) {
        return next.run(request).await;
    }
    if both_credentials(request.headers(), server.cookie_scheme()) {
        return answer(&ambiguous());
    }

    let matched = request.extensions().get::<MatchedPath>();
    let service_callable = require.routes.decide(
        request.method(),
        request.uri().path(),
        matched.map(MatchedPath::as_str),
    );
    let presented = presented(request.headers());

    let (token, service_callable) = match (presented, service_callable) {
        // Not a declared bearer route and no credential of ours: this layer
        // authenticates, it does not authorize, so the request goes on.
        (Presented::Absent, None) => return next.run(request).await,
        (Presented::Absent, Some(_)) => {
            // A declared route can accept either credential, one at a time,
            // and the session layer of spec 022 may be inside this one: what
            // resolves the request is not this layer's to know. So the
            // request goes on and the challenge is attached to whatever 401
            // comes back, which is the answer B-6 requires however the app
            // composed the two layers.
            let response = next.run(request).await;
            return challenged(server, response);
        }
        // A credential on a route nobody declared bearer. Refused rather than
        // ignored: silently dropping it would leave the caller believing it
        // had authenticated (B-11).
        (Presented::Bearer(_) | Presented::Other, None) => {
            return answer(&Error::Validation(
                "this route does not accept a bearer credential; no spec declared it one"
                    .to_owned(),
            ));
        }
        (Presented::Other, Some(_)) => {
            return challenge(
                server,
                &Error::Unauthorized(
                    "the Authorization header does not carry a Bearer credential".to_owned(),
                ),
                ERROR_INVALID_REQUEST,
            );
        }
        (Presented::Bearer(token), Some(service_callable)) => (token, service_callable),
    };

    let bearer = match server.validate(&token).await {
        Ok(bearer) => bearer,
        Err(err @ Error::Unauthorized(_)) => {
            return challenge(server, &err, ERROR_INVALID_TOKEN);
        }
        // The key set or the cache group is unreachable. That is this cell
        // failing, not the credential, and saying 401 would send a client to
        // fetch a new token that would fail in exactly the same way.
        Err(err) => return answer(&err),
    };

    if bearer.service && !service_callable {
        return service_refused(server, &bearer, &request);
    }

    match server.count(&bearer).await {
        Ok(Admission::Admitted) => {}
        Ok(Admission::Spent { retry_after }) => return spent(retry_after),
        Err(_) => return unavailable(),
    }

    let mut request = request;
    request.extensions_mut().insert(bearer.principal.clone());
    request.extensions_mut().insert(bearer);

    let mut response = next.run(request).await;
    // B-11: a bearer-authenticated route sets no cookie. A cookie set on a
    // request that authenticated without one would be an ambient credential
    // nobody asked for, handed to a client that has no cookie jar to keep it
    // safe in. A loop rather than one call: `HeaderMap::remove` drops the
    // whole entry today, and a strip that leans on that is a strip that
    // breaks quietly on the day it drops one value instead.
    while response.headers_mut().remove(header::SET_COOKIE).is_some() {}
    response
}

/// Whether `path` belongs to rauthy's raw proxy subtree (spec 021 B-2).
///
/// The same rule spec 020's CSRF check applies, and for the same reason: a
/// subtree that is forwarded byte for byte is not a subtree this chassis has
/// an opinion about.
#[must_use]
pub fn is_proxy_path(path: &str) -> bool {
    path == AUTH_PREFIX || path.starts_with("/auth/")
}

/// What the `Authorization` header presented, if anything.
enum Presented {
    /// No header.
    Absent,
    /// A `Bearer` credential.
    Bearer(String),
    /// A header this cell has no scheme for.
    Other,
}

/// Read the `Authorization` header, case-insensitively in its scheme.
fn presented(headers: &HeaderMap) -> Presented {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return Presented::Absent;
    };
    match value.split_once(' ') {
        Some((scheme, token)) if scheme.eq_ignore_ascii_case(BEARER_SCHEME) => {
            let token = token.trim();
            if token.is_empty() {
                Presented::Other
            } else {
                Presented::Bearer(token.to_owned())
            }
        }
        _ => Presented::Other,
    }
}

/// Whether a request presents a session cookie *and* an `Authorization`
/// header (B-10).
///
/// Read by this layer and by spec 022's session layer, so the refusal does
/// not depend on which of the two the app put outermost.
#[must_use]
pub fn both_credentials(headers: &HeaderMap, scheme: CookieScheme) -> bool {
    headers.contains_key(header::AUTHORIZATION) && has_session_cookie(headers, scheme)
}

/// Whether spec 020's CSRF check does not apply to a request (spec 051 B-1).
///
/// True for a request on a declared bearer route ([`is_bearer_route`]) that
/// carries no session cookie of this cell's `scheme`, whether or not it
/// carries an `Authorization` header. The check defends an ambient
/// credential, and in this chassis the only ambient credential is the
/// session cookie (spec 022): a request without one carries nothing a
/// cross-origin page could have caused the browser to attach. So the
/// absence of the cookie is the fact the exemption turns on, not the
/// presence of a token, and an anonymous unsafe request reaches this layer,
/// which answers it with the challenge of B-6 instead of the edge answering
/// `403 csrf` (spec 051 B-2).
///
/// The exemption decides only whether the double-submit proof is demanded,
/// never whether the request is authenticated (spec 051 B-4). A request
/// carrying both credentials is not exempt, and this layer refuses it `400`
/// before the check is reached (B-10).
///
/// The composer passes this to `rahi_edge::Edge::csrf_exemption`; the edge
/// cannot call it, because the identity crate is a peer of the edge and never
/// a dependency of it (spec 020 AC-2).
#[must_use]
pub fn csrf_exempt(path: &str, headers: &HeaderMap, scheme: CookieScheme) -> bool {
    is_bearer_route(path) && !has_session_cookie(headers, scheme)
}

/// Whether `headers` carry this cell's session cookie.
fn has_session_cookie(headers: &HeaderMap, scheme: CookieScheme) -> bool {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|header| cookie_value(header, Cookie::session(scheme).name()))
        .is_some()
}

/// The refusal a request carrying two credentials gets (B-10).
#[must_use]
pub fn ambiguous() -> Error {
    Error::Validation(
        "this request presents both a session cookie and an Authorization header; \
         a resolution rule between them is a confused deputy, so neither is read"
            .to_owned(),
    )
}

/// Attach the challenge to a 401 that came back from inside (B-6).
///
/// A route that answered anything else is a route that authenticated the
/// request some other way, and a challenge on it would be telling a client
/// that succeeded to go and get a credential.
fn challenged(server: &ResourceServer, mut response: Response) -> Response {
    if response.status() != StatusCode::UNAUTHORIZED
        || response.headers().contains_key(header::WWW_AUTHENTICATE)
    {
        return response;
    }
    if let Ok(value) = HeaderValue::from_str(&server.resource().challenge()) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

/// 401 with the challenge that bootstraps discovery (B-6).
fn challenge(server: &ResourceServer, error: &Error, code: &str) -> Response {
    let mut response = answer(error);
    if let Ok(value) = HeaderValue::from_str(&server.resource().challenge_with(code)) {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, value);
    }
    response
}

/// 403 with a ledgered decision: a service token on a route for a person
/// (B-4).
fn service_refused(server: &ResourceServer, bearer: &Bearer, request: &Request) -> Response {
    let reason = format!(
        "the client {:?} presented a service credential and this route is not \
         declared service-callable",
        bearer.client_id
    );
    let mut payload = serde_json::Map::new();
    payload.insert(
        "client_id".to_owned(),
        serde_json::Value::from(bearer.client_id.as_str()),
    );
    payload.insert(
        "path".to_owned(),
        serde_json::Value::from(request.uri().path()),
    );
    let id = server.kernel.refuse(
        DECISION_SERVICE_DENIED,
        &bearer.principal.sub,
        reason.clone(),
        payload,
    );
    answer(&Error::Denied(format!("{id}: {reason}")))
}

/// 429 for a spent window, carrying the seconds left in it (B-12).
fn spent(retry_after: u64) -> Response {
    let mut response = answer(&Error::Denied(format!(
        "the request rate for this credential exceeds the ceiling of the \
         {RATE_LIMIT_GROUP} group"
    )));
    *response.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    if let Ok(value) = HeaderValue::from_str(&retry_after.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

/// 503 for a limiter that cannot reach its counters (spec 024 B-5).
fn unavailable() -> Response {
    let mut response = answer(&Error::Stale(
        "the rate limiter cannot reach its counters, so this request is not admitted".to_owned(),
    ));
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response.into_response()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use rahi_types::{Role, Sub};

    use super::*;

    fn bearer(client_id: &str, sub: &str, scopes: &[&str]) -> Bearer {
        Bearer {
            client_id: client_id.to_owned(),
            principal: Principal {
                sub: Sub::new(sub),
                email: None,
                email_verified: false,
                roles: BTreeSet::<Role>::new(),
                issued_at: UnixSeconds::new(0),
            },
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
            jti: None,
            service: client_id == sub,
        }
    }

    #[test]
    fn the_rate_limit_identity_is_the_client_and_the_subject() {
        assert_eq!(bearer("cli", "s-1", &[]).identity(), "cli:s-1");
        assert_ne!(
            bearer("cli", "s-1", &[]).identity(),
            bearer("cli", "s-2", &[]).identity(),
            "two people behind one client are two budgets (B-12)"
        );
    }

    #[test]
    fn a_scope_is_carried_and_matched_exactly() {
        let bearer = bearer("cli", "s-1", &["notes.read", "notes.write"]);
        assert!(bearer.has_scope("notes.write"));
        assert!(!bearer.has_scope("notes"));
    }

    #[test]
    fn the_longest_declared_prefix_decides_the_route() {
        let routes = BearerRoutes::new()
            .route("/api")
            .service_route("/api/ingest");
        assert_eq!(
            routes
                .covers("/api/notes")
                .map(BearerRoute::is_service_callable),
            Some(false)
        );
        assert_eq!(
            routes
                .covers("/api/ingest/batch")
                .map(BearerRoute::is_service_callable),
            Some(true),
            "service-callable is declared per route, never inherited upward (B-4)"
        );
        assert!(routes.covers("/session/login").is_none());
    }

    #[test]
    fn an_exact_declaration_covers_its_own_path_only() {
        let routes = BearerRoutes::new()
            .route("/api")
            .service_route_exact("/api/ingest");
        let service = |path: &str| routes.covers(path).map(BearerRoute::is_service_callable);
        assert_eq!(service("/api/ingest"), Some(true));
        for other in [
            "/api/ingest/batch",
            "/api/ingest/",
            "/api/ingestion",
            "/api",
        ] {
            assert_eq!(service(other), Some(false), "{other} is the prefix's");
        }

        let alone = BearerRoutes::new().service_route_exact("/api/ingest");
        assert!(alone.covers("/api/ingest").is_some());
        assert!(alone.covers("/api/ingest/batch").is_none());
    }

    #[test]
    fn an_exact_declaration_and_a_prefix_on_one_path_both_stand() {
        let exact_first = BearerRoutes::new()
            .service_route_exact("/api/ingest")
            .route("/api/ingest");
        let prefix_first = BearerRoutes::new()
            .route("/api/ingest")
            .service_route_exact("/api/ingest");
        for routes in [exact_first, prefix_first] {
            let service = |path: &str| routes.covers(path).map(BearerRoute::is_service_callable);
            assert_eq!(routes.entries().len(), 2);
            assert_eq!(service("/api/ingest"), Some(true), "the exact one decides");
            assert_eq!(service("/api/ingest/batch"), Some(false));
        }
    }

    #[test]
    fn a_pattern_decides_between_the_exact_path_and_every_prefix() {
        const ROUTE: &str = "/api/things/{thing}/parts";
        let routes = BearerRoutes::new()
            .route("/api")
            .route("/api/things/closed")
            .service_route_pattern(Method::POST, "/api/things/{id}/parts")
            .service_route_pattern(Method::GET, "/api/things/{id}");
        let post = |path: &str, matched| routes.decide(&Method::POST, path, matched);
        assert_eq!(post("/api/things/7/parts", Some(ROUTE)), Some(true));
        assert_eq!(
            post("/api/things/closed/parts", Some(ROUTE)),
            Some(true),
            "a longer prefix does not close the declared route"
        );
        for (path, matched) in [
            ("/api/things/7/parts", None),
            ("/api/things/7/parts", Some("/api/things/7/parts")),
            ("/api/things/../parts", Some(ROUTE)),
            ("/api/things/7", Some("/api/things/{thing}")),
        ] {
            assert_eq!(post(path, matched), Some(false), "{path} {matched:?}");
        }
        for method in [Method::GET, Method::HEAD] {
            assert_eq!(
                routes.decide(&method, "/api/things/7", Some("/api/things/{thing}")),
                Some(true),
                "{method}"
            );
        }
        assert_eq!(
            routes
                .covers("/api/things/7/parts")
                .map(BearerRoute::prefix),
            Some("/api"),
            "covers answers from the older declarations alone"
        );

        // The exact declaration is asked first, and stands beside the pattern.
        let both = BearerRoutes::new()
            .service_route_exact("/api/things/7/parts")
            .service_route_pattern(Method::POST, "/api/things/{id}/parts");
        assert_eq!(
            both.decide(&Method::DELETE, "/api/things/7/parts", None),
            Some(true)
        );
        assert_eq!(
            both.decide(&Method::DELETE, "/api/things/8/parts", None),
            None
        );
    }

    #[test]
    fn a_pattern_is_declared_once_and_an_invalid_one_is_refused_and_matches_nothing() {
        let twice = BearerRoutes::new()
            .service_route_pattern(Method::POST, "/a/{id}")
            .service_route_pattern(Method::POST, "/a/{thing}")
            .service_route_pattern(Method::PUT, "/a/{id}");
        assert_eq!(twice.patterns.len(), 2);
        assert!(twice.check().is_ok());

        let invalid = twice.service_route_pattern(Method::POST, "/b/{*rest}");
        let Err(Error::Config(said)) = invalid.check() else {
            panic!("an invalid pattern is a configuration error");
        };
        assert!(said.contains("POST \"/b/{*rest}\""), "{said}");
        assert_eq!(
            invalid.decide(&Method::POST, "/b/x", Some("/b/{*rest}")),
            None
        );
        assert!(!invalid.has_pattern_for("/b/x"));
    }

    #[test]
    fn a_pattern_published_under_two_id_names_is_one_declaration() {
        for pattern in ["/published-twice/{id}", "/published-twice/{thing}"] {
            publish(&BearerRoutes::new().service_route_pattern(Method::POST, pattern));
        }
        let kept = declared()
            .patterns
            .iter()
            .filter(|route| route.written.starts_with("/published-twice/"))
            .count();
        assert_eq!(kept, 1);
        assert!(is_bearer_route("/published-twice/7"));
    }

    #[test]
    fn declaring_a_prefix_twice_keeps_the_last_declaration() {
        let routes = BearerRoutes::new().route("/api").service_route("/api");
        assert_eq!(routes.entries().len(), 1);
        assert_eq!(
            routes.covers("/api").map(BearerRoute::is_service_callable),
            Some(true)
        );
    }

    #[test]
    fn both_credentials_is_a_cookie_and_a_header_together() {
        let scheme = CookieScheme::Plain;
        let mut headers = HeaderMap::new();
        assert!(!both_credentials(&headers, scheme));

        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer t"));
        assert!(!both_credentials(&headers, scheme), "a token alone is fine");

        headers.insert(header::COOKIE, HeaderValue::from_static("session=abc"));
        assert!(both_credentials(&headers, scheme));

        headers.insert(header::COOKIE, HeaderValue::from_static("other=abc"));
        assert!(
            !both_credentials(&headers, scheme),
            "another cookie is not a session"
        );
    }

    #[test]
    fn the_scheme_is_read_case_insensitively_and_an_empty_token_is_not_one() {
        let with = |value: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::AUTHORIZATION, HeaderValue::from_static(value));
            presented(&headers)
        };
        assert!(matches!(with("bearer abc"), Presented::Bearer(token) if token == "abc"));
        assert!(matches!(with("BEARER abc"), Presented::Bearer(token) if token == "abc"));
        assert!(matches!(with("Basic abc"), Presented::Other));
        assert!(matches!(with("Bearer   "), Presented::Other));
        assert!(matches!(presented(&HeaderMap::new()), Presented::Absent));
    }

    #[test]
    fn the_proxy_subtree_is_left_alone_and_its_lookalikes_are_not() {
        assert!(is_proxy_path("/auth"));
        assert!(is_proxy_path("/auth/v1/clients_dyn"));
        assert!(!is_proxy_path("/authors"));
        assert!(!is_proxy_path("/api/auth"));
    }

    #[test]
    fn a_denylist_key_is_namespaced_by_the_token_id() {
        assert_eq!(ResourceServer::denylist_key("t-1"), "jti:t-1");
    }

    #[test]
    fn the_revocation_lag_is_the_quarter_hour_b5_states() {
        assert_eq!(DEFAULT_REVOCATION_LAG, Duration::from_secs(900));
        assert_eq!(LEEWAY_SECONDS, 60);
    }
}
