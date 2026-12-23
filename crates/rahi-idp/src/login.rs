//! The authorization-code flow with PKCE, and the logout that ends it
//! (spec 022 B-1, B-7).
//!
//! Three routes, mounted by the app under [`SESSION_PREFIX`] and not under
//! `/auth`: that subtree is rauthy's own and is forwarded raw (spec 021 B-2),
//! so a route the app answered inside it is a route the proxy would swallow.
//!
//! The browser is sent to the endpoints rauthy published, which are on the
//! cell's public origin, so the authorization page the user sees is the one
//! same-origin proxy serves. The code exchange goes the other way, over
//! loopback, because that call is the cell talking to the process beside it.
//!
//! **What the login cookie holds is state, not authority.** `state` proves the
//! callback belongs to the request this browser started, `nonce` binds the id
//! token to it, and the PKCE verifier proves the code is being redeemed by
//! whoever asked for it. All three are sealed under the same key as the
//! session envelope, so a forged login cookie is refused for the same reason a
//! forged session cookie is, and the cookie is short-lived because a login
//! that has been sitting half-finished for an hour is not a login anybody is
//! still waiting on.
//!
//! **Where a completed login lands (spec 057).** The callback answers 303 to
//! the origin joined with the return-to the login cookie sealed, or with the
//! cell's declared landing. A return-to is accepted at the login start only
//! when [`same_origin_path`] passes it, and it rides inside the sealed cookie,
//! so the callback never reads a target from its own query or headers.

use axum::Router;
use axum::extract::{Query, RawQuery, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rahi_types::{CookieScheme, Error, Result, UnixSeconds};
use ring::digest;
use serde::{Deserialize, Serialize};

use crate::config::AUTH_PREFIX;
use crate::envelope::{Cookie, Envelope, Secret, SessionId, cookie_value, open, seal};
use crate::principal::pinned;
use crate::session::{
    CALLBACK_PATH, LOGIN_PATH, LOGOUT_PATH, SCOPES, SESSION_PREFIX, Sessions, answer,
};

/// The login cookie's name over `https`.
pub const LOGIN_COOKIE_SECURE: &str = "__Host-login";
/// The login cookie's name over plain `http`, where `__Host-` is not legal.
pub const LOGIN_COOKIE_PLAIN: &str = "login";
/// How many bytes of entropy `state`, the nonce, and the verifier each carry.
pub const LOGIN_ENTROPY_BYTES: usize = 32;
/// The PKCE challenge method this chassis uses, and the only one (021 B-5).
pub const CHALLENGE_S256: &str = "S256";
/// The `grant_type` a code exchange presents.
pub const GRANT_AUTHORIZATION_CODE: &str = "authorization_code";
/// The query parameter a login start reads its return-to from (057 B-3).
pub const RETURN_TO_PARAM: &str = "return_to";
/// The longest return-to or landing accepted, in bytes (057 B-4).
pub const RETURN_TO_MAX_BYTES: usize = 2048;

/// The login cookie's scoping for a cell with `scheme`.
#[must_use]
pub const fn login_cookie(scheme: CookieScheme) -> Cookie {
    Cookie::named(scheme, LOGIN_COOKIE_SECURE, LOGIN_COOKIE_PLAIN)
}

/// What the short-lived login cookie carries between the two legs of a login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginState {
    /// Echoed by rauthy on the callback; proves the callback is this login's.
    pub state: String,
    /// Sent in the authorization request and asserted in the id token.
    pub nonce: String,
    /// The PKCE verifier, whose S256 challenge went out with the request.
    pub verifier: Secret<String>,
    /// When this login started.
    pub issued: UnixSeconds,
    /// Where the callback lands this login (057 B-3, B-5): the raw form that
    /// passed [`same_origin_path`], byte for byte. Absent in a cookie sealed
    /// before spec 057, which then lands on the cell's landing (B-6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub return_to: Option<String>,
}

impl LoginState {
    /// Mint the three values a login needs.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the operating system will not produce entropy. The
    /// caller answers 500 rather than starting a login with guessable state.
    pub fn fresh(issued: UnixSeconds) -> Result<Self> {
        Ok(Self {
            state: entropy()?,
            nonce: entropy()?,
            verifier: Secret::new(entropy()?),
            issued,
            return_to: None,
        })
    }

    /// The S256 challenge of this login's verifier.
    #[must_use]
    pub fn challenge(&self) -> String {
        let hashed = digest::digest(&digest::SHA256, self.verifier.expose().as_bytes());
        URL_SAFE_NO_PAD.encode(hashed.as_ref())
    }
}

/// [`LOGIN_ENTROPY_BYTES`] from the operating system, in URL-safe base64.
fn entropy() -> Result<String> {
    let mut bytes = [0u8; LOGIN_ENTROPY_BYTES];
    getrandom::fill(&mut bytes)
        .map_err(|err| Error::Io(format!("the system refused entropy for a login: {err}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The session routes, mounted by the app at [`SESSION_PREFIX`].
///
/// ```no_run
/// # use rahi_idp::{SESSION_PREFIX, Sessions, session_router};
/// # fn compose(sessions: Sessions, app: axum::Router) -> axum::Router {
/// app.nest(SESSION_PREFIX, session_router(sessions))
/// # }
/// ```
pub fn session_router(sessions: Sessions) -> Router {
    Router::new()
        .route(LOGIN_PATH, get(begin))
        .route(CALLBACK_PATH, get(callback))
        .route(LOGOUT_PATH, post(logout))
        .with_state(sessions)
}

/// `GET /session/login`: mint the state and send the browser to rauthy (B-1).
///
/// The raw query is read rather than a typed one so that no shape of
/// `return_to` can refuse the login: a value that fails 057 B-4 is dropped
/// and the login proceeds toward the landing (057 B-3, D-2).
async fn begin(State(sessions): State<Sessions>, RawQuery(query): RawQuery) -> Response {
    match authorize(&sessions, requested_return_to(query.as_deref())) {
        Ok(response) => response,
        Err(err) => answer(&err),
    }
}

/// Build the redirect and the cookie that remembers what it sent.
fn authorize(sessions: &Sessions, return_to: Option<String>) -> Result<Response> {
    let mut login = LoginState::fresh(sessions.now())?;
    login.return_to = return_to;
    let mut url = url::Url::parse(&sessions.discovery().authorization_endpoint).map_err(|err| {
        Error::Upstream(format!(
            "rauthy's authorization endpoint is not a URL: {err}"
        ))
    })?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &sessions.idp().client_id)
        .append_pair("redirect_uri", sessions.redirect_uri())
        .append_pair("scope", SCOPES)
        .append_pair("state", &login.state)
        .append_pair("nonce", &login.nonce)
        .append_pair("code_challenge", &login.challenge())
        .append_pair("code_challenge_method", CHALLENGE_S256);

    let sealed = seal(&login, sessions.key())?;
    let cookie = login_cookie(sessions.cookie_scheme())
        .set_for(&sealed, Some(sessions.login_ttl().as_secs()));
    redirect(url.as_str(), &[cookie])
}

/// The query rauthy sends back to the callback.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Callback {
    /// The authorization code, on success.
    #[serde(default)]
    pub code: Option<String>,
    /// The state this cell sent, echoed.
    #[serde(default)]
    pub state: Option<String>,
    /// The error code, when rauthy refused.
    #[serde(default)]
    pub error: Option<String>,
}

/// `GET /session/callback`: validate, exchange, verify, establish (B-1).
async fn callback(
    State(sessions): State<Sessions>,
    Query(query): Query<Callback>,
    headers: axum::http::HeaderMap,
) -> Response {
    let cookies = header_str(&headers, header::COOKIE);
    match establish(&sessions, &query, cookies.as_deref()).await {
        Ok(response) => response,
        // The login cookie is cleared on every failure: a half-finished login
        // whose state was spent, refused, or forged is not one to resume, and
        // leaving it in place would let a second attempt reuse a verifier.
        Err(err) => with_cookies(
            answer(&err),
            &[login_cookie(sessions.cookie_scheme()).clear()],
        ),
    }
}

/// The whole second leg of the login.
async fn establish(
    sessions: &Sessions,
    query: &Callback,
    cookies: Option<&str>,
) -> Result<Response> {
    if let Some(error) = &query.error {
        return Err(Error::Unauthorized(format!(
            "rauthy refused the authorization with {error:?}"
        )));
    }
    let sealed = cookies
        .and_then(|header| cookie_value(header, login_cookie(sessions.cookie_scheme()).name()))
        .ok_or_else(|| {
            Error::Unauthorized("this callback carries no login cookie to match it to".to_owned())
        })?;
    let login: LoginState = open(sealed, sessions.key())?;

    if sessions.now().get().saturating_sub(login.issued.get()) > sessions.login_ttl().as_secs() {
        return Err(Error::Unauthorized(
            "this login started too long ago to be finished now".to_owned(),
        ));
    }
    let echoed = query.state.as_deref().unwrap_or_default();
    if !constant_time_eq(echoed, &login.state) {
        return Err(Error::Unauthorized(
            "the callback's state is not the one this login sent".to_owned(),
        ));
    }
    let code = query.code.as_deref().ok_or_else(|| {
        Error::Unauthorized("the callback carries no authorization code".to_owned())
    })?;

    let granted = sessions
        .token(&[
            ("grant_type", GRANT_AUTHORIZATION_CODE),
            ("code", code),
            ("redirect_uri", sessions.redirect_uri()),
            ("code_verifier", login.verifier.expose()),
        ])
        .await?;
    let id_token = granted
        .id_token
        .as_deref()
        .ok_or_else(|| Error::Unauthorized("the code exchange returned no id token".to_owned()))?;
    let asserted = sessions.verify_id_token(id_token, &login.nonce).await?;
    let sub = asserted.subject()?;

    // The assertion is minted from the id token *and* userinfo (B-3): the id
    // token proves who this is, and userinfo is the surface every renewal will
    // re-read, so reading it here means login and renewal agree from the first
    // request rather than from the second.
    let claims = sessions.userinfo(&granted.access_token).await?;
    pinned(&sub, &claims)?;

    let sid = SessionId::fresh()?;
    sessions
        .mint(&sid, sub.clone(), &claims, granted.expires_in)
        .await?;
    let refresh_token = granted.refresh_token.ok_or_else(|| {
        Error::Unauthorized(
            "the code exchange returned no refresh token, so this session could never renew"
                .to_owned(),
        )
    })?;
    let envelope = Envelope::new(sid, sub, refresh_token, sessions.now());

    redirect(
        &landing_target(sessions, login.return_to.as_deref()),
        &[
            sessions.cookie().set(&seal(&envelope, sessions.key())?),
            login_cookie(sessions.cookie_scheme()).clear(),
        ],
    )
}

/// Where a completed login lands (057 B-5): the origin concatenated with the
/// sealed return-to, byte for byte, or with the cell's landing.
///
/// The sealed value was judged before it was sealed, and the seal is this
/// cell's; it is judged again here anyway, because the only cost is a few
/// byte comparisons and the alternative is trusting that no future change
/// ever seals an unjudged value.
fn landing_target(sessions: &Sessions, return_to: Option<&str>) -> String {
    let path = return_to
        .filter(|path| same_origin_path(path).is_ok())
        .unwrap_or_else(|| sessions.landing());
    format!("{}{path}", sessions.origin())
}

/// The one `return_to` a login start carries, when it passes 057 B-4.
///
/// `query` is the raw query string; its pairs undergo the one
/// form-urlencoded decoding every query parameter does, which yields the raw
/// form B-4 judges. A query naming `return_to` more than once carries none:
/// which of two values a browser meant is not a question to answer for it.
fn requested_return_to(query: Option<&str>) -> Option<String> {
    let mut values = url::form_urlencoded::parse(query?.as_bytes())
        .filter(|(name, _)| name == RETURN_TO_PARAM)
        .map(|(_, value)| value.into_owned());
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    same_origin_path(&first).is_ok().then_some(first)
}

/// Whether `raw` is a path on this origin a browser may be sent to (057 B-4).
///
/// `raw` is the value as the query string delivered it, after its one
/// form-urlencoded decoding. Its percent-escapes are decoded exactly once,
/// into a form used only to judge; the caller answers with `raw` itself.
/// This one function decides both the boot-time landing (B-2) and a login's
/// return-to (B-3).
///
/// # Errors
///
/// A short reason naming the first rule `raw` breaks, for a refusal message.
pub fn same_origin_path(raw: &str) -> core::result::Result<(), &'static str> {
    if raw.len() > RETURN_TO_MAX_BYTES {
        return Err("it is longer than 2048 bytes");
    }
    if !raw.starts_with('/') {
        return Err("it does not begin with /");
    }
    let decoded = percent_decode_once(raw.as_bytes())?;
    for form in [raw.as_bytes(), decoded.as_slice()] {
        if has_forbidden_character(form) {
            return Err("it carries a control character, whitespace, or a backslash");
        }
        if form.starts_with(b"//") || form.starts_with(b"/\\") {
            return Err("it begins with // or /\\, which a browser reads as another host");
        }
    }
    if !relative_reference(raw) {
        return Err("it is not a relative reference with no scheme and no authority");
    }
    let raw_path = raw.split(['?', '#']).next().unwrap_or_default();
    let path = percent_decode_once(raw_path.as_bytes())?;
    if path
        .split(|byte| *byte == b'/')
        .any(|segment| segment == b"." || segment == b"..")
    {
        return Err("its path has a . or .. segment");
    }
    for prefix in [SESSION_PREFIX, AUTH_PREFIX] {
        let prefix = prefix.as_bytes();
        let below = path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"));
        if below {
            return Err("it names the session routes or rauthy's raw prefix");
        }
    }
    Ok(())
}

/// `raw` with every percent-escape decoded once, refusing a malformed one.
fn percent_decode_once(raw: &[u8]) -> core::result::Result<Vec<u8>, &'static str> {
    let mut decoded = Vec::with_capacity(raw.len());
    let mut bytes = raw.iter();
    while let Some(&byte) = bytes.next() {
        if byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let high = bytes.next().and_then(|digit| hex_value(*digit));
        let low = bytes.next().and_then(|digit| hex_value(*digit));
        match (high, low) {
            (Some(high), Some(low)) => decoded.push(high << 4 | low),
            _ => return Err("it carries a % that does not start a two-digit hex escape"),
        }
    }
    Ok(decoded)
}

/// The value of one hex digit.
const fn hex_value(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        b'A'..=b'F' => Some(digit - b'A' + 10),
        _ => None,
    }
}

/// Whether `form` holds a C0 control, DEL, whitespace, or a backslash.
///
/// A decoded form need not be UTF-8, so the bytes are judged first and the
/// characters, read lossily, second: the second pass is what catches a
/// non-ASCII whitespace or C1 control that only exists after decoding.
fn has_forbidden_character(form: &[u8]) -> bool {
    form.iter()
        .any(|byte| *byte < 0x20 || *byte == 0x7F || *byte == b' ' || *byte == b'\\')
        || String::from_utf8_lossy(form)
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

/// Whether `raw` is an RFC 3986 relative reference with an absolute path.
///
/// [`same_origin_path`] has already required a leading `/` and refused a
/// leading `//`, so what is left to judge is the character set: `pchar` and
/// `/` in the path, those and `?` in the query and fragment, `%` escapes
/// (already checked well formed), and at most one `#`. A non-ASCII byte is
/// not in the grammar, so it is refused here rather than left for a header.
fn relative_reference(raw: &str) -> bool {
    let (before, fragment) = raw.split_once('#').unwrap_or((raw, ""));
    let (path, query) = before.split_once('?').unwrap_or((before, ""));
    !fragment.contains('#')
        && path.bytes().all(|byte| pchar(byte) || byte == b'/')
        && query
            .bytes()
            .chain(fragment.bytes())
            .all(|byte| pchar(byte) || byte == b'/' || byte == b'?')
}

/// RFC 3986 `pchar`, with `%` standing for a pct-encoded triple.
const fn pchar(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'.'
                | b'_'
                | b'~'
                | b'!'
                | b'$'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b';'
                | b'='
                | b':'
                | b'@'
                | b'%'
        )
}

/// `POST /session/logout`: revoke, clear, and send the browser to rauthy
/// (B-7).
async fn logout(State(sessions): State<Sessions>, headers: axum::http::HeaderMap) -> Response {
    let cookies = header_str(&headers, header::COOKIE);
    let cleared = [
        sessions.cookie().clear(),
        login_cookie(sessions.cookie_scheme()).clear(),
    ];

    if let Some(envelope) = opened_envelope(&sessions, cookies.as_deref()) {
        // Both failures are ignored on purpose. The session ends here whatever
        // rauthy says: a token this cell has thrown away is a token it will
        // never present again, and a logout that reported a 502 because the
        // IdP blinked would leave the user logged in on the only surface they
        // control.
        let _ = sessions.revoke(envelope.refresh_token.expose()).await;
        let _ = sessions.drop_assertion(&envelope.sid).await;
    }

    let mut url = sessions.discovery().end_session_endpoint.clone();
    if let Ok(mut parsed) = url::Url::parse(&url) {
        parsed
            .query_pairs_mut()
            .append_pair("client_id", &sessions.idp().client_id)
            .append_pair("post_logout_redirect_uri", sessions.origin());
        url = parsed.into();
    }
    redirect(&url, &cleared).unwrap_or_else(|err| answer(&err))
}

/// The envelope in `cookies`, when there is one this cell sealed.
fn opened_envelope(sessions: &Sessions, cookies: Option<&str>) -> Option<Envelope> {
    let sealed = cookie_value(cookies?, sessions.cookie().name())?;
    open::<Envelope>(sealed, sessions.key()).ok()
}

/// A 303 to `location`, carrying `cookies`.
fn redirect(location: &str, cookies: &[String]) -> Result<Response> {
    let location = HeaderValue::from_str(location).map_err(|err| {
        Error::Upstream(format!("the redirect target is not a header value: {err}"))
    })?;
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(header::LOCATION, location);
    Ok(with_cookies(response, cookies))
}

/// `response` with every cookie in `cookies` appended.
fn with_cookies(mut response: Response, cookies: &[String]) -> Response {
    for cookie in cookies {
        if let Ok(value) = HeaderValue::from_str(cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// One request header as a string, when it is one.
fn header_str(headers: &axum::http::HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// Compare two values without leaking where they first differ.
fn constant_time_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() || left.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// The login cookie's name for a cell with `scheme`.
///
/// A test that builds a login cookie by hand needs the name this cell will
/// look for, and so does an operator reading a browser's cookie jar.
#[must_use]
pub fn login_cookie_name(scheme: CookieScheme) -> &'static str {
    login_cookie(scheme).name()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_is_the_s256_of_the_verifier() {
        // RFC 7636 appendix B's worked example: the verifier and the challenge
        // it must produce. If this ever drifts, every login stops working at
        // rauthy rather than here, so the vector is the cheap place to catch it.
        let login = LoginState {
            state: "s".to_owned(),
            nonce: "n".to_owned(),
            verifier: Secret::new("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned()),
            issued: UnixSeconds::new(0),
            return_to: None,
        };
        assert_eq!(
            login.challenge(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn every_login_gets_its_own_state_nonce_and_verifier() {
        let a = LoginState::fresh(UnixSeconds::new(0)).expect("entropy");
        let b = LoginState::fresh(UnixSeconds::new(0)).expect("entropy");
        assert_ne!(a.state, b.state);
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.verifier.expose(), b.verifier.expose());
        assert_ne!(a.state, a.nonce, "one draw per value, never one reused");
    }

    #[test]
    fn a_login_state_round_trips_under_the_session_key() {
        let key = crate::envelope::SessionKey::from_bytes(&[5u8; 32]).expect("a key");
        let login = LoginState::fresh(UnixSeconds::new(7)).expect("entropy");
        let sealed = seal(&login, &key).expect("it seals");
        let opened: LoginState = open(&sealed, &key).expect("it opens");
        assert_eq!(opened, login);
    }

    #[test]
    fn the_login_cookie_follows_the_scheme() {
        assert_eq!(login_cookie_name(CookieScheme::Secure), "__Host-login");
        assert_eq!(login_cookie_name(CookieScheme::Plain), "login");
        let cookie = login_cookie(CookieScheme::Secure).set_for("v", Some(600));
        assert!(cookie.contains("Max-Age=600"), "{cookie}");
        assert!(cookie.contains("HttpOnly"), "{cookie}");
    }

    #[test]
    fn state_is_compared_without_leaking_the_prefix() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
        assert!(!constant_time_eq("", ""), "an empty state never matches");
    }

    /// Spec 057 FR-001: the values the check must accept.
    #[test]
    fn a_same_origin_path_is_accepted() {
        for path in [
            "/",
            "/app/",
            "/app?x=1#y",
            "/app/%250D%250A",
            "/app/notes?id=7",
        ] {
            assert_eq!(same_origin_path(path), Ok(()), "{path:?}");
        }
    }

    /// Spec 057 FR-001: the values the check must refuse, each for a reason.
    #[test]
    fn anything_else_is_refused() {
        let long = format!("/{}", "a".repeat(RETURN_TO_MAX_BYTES));
        assert_eq!(long.len(), RETURN_TO_MAX_BYTES + 1);
        let refused = [
            "//evil.example",
            "/\\evil.example",
            "/%2F%2Fevil.example",
            "/%5Cevil.example",
            "https://evil.example/",
            "evil",
            "",
            "/app notes",
            "/app\u{7}",
            "/app%0D%0A",
            "/app%0d%0aSet-Cookie:x=1",
            "/app%00",
            "/app%09",
            "/app%zz",
            "/app%4",
            "/session",
            "/session?x=1",
            "/session/login",
            "/auth",
            "/auth/v1/",
            "/%73ession/login",
            "/./session/login",
            "/app/../auth",
            long.as_str(),
        ];
        for path in refused {
            assert!(same_origin_path(path).is_err(), "{path:?} must be refused");
        }
    }

    /// The edges of the prefix rule: a sibling of a chassis prefix is a page.
    #[test]
    fn only_the_prefixes_themselves_are_refused() {
        for path in ["/sessions", "/authors/", "/app/session", "/app?next=/auth"] {
            assert_eq!(same_origin_path(path), Ok(()), "{path:?}");
        }
        for path in ["/auth?x=1", "/session#y", "/%61uth/", "/app/%2e%2e/auth"] {
            assert!(same_origin_path(path).is_err(), "{path:?}");
        }
    }

    /// Non-ASCII is outside the reference grammar, and a second `#` too.
    #[test]
    fn the_raw_form_must_be_a_relative_reference() {
        for path in [
            "/caf\u{e9}",
            "/app#a#b",
            "/app[1]",
            "/app\u{a0}x",
            "/app%C2%A0x",
        ] {
            assert!(same_origin_path(path).is_err(), "{path:?}");
        }
    }

    /// Spec 057 B-3: one `return_to`, judged; two, or a refused one, is none.
    #[test]
    fn a_login_start_carries_at_most_one_judged_return_to() {
        assert_eq!(
            requested_return_to(Some("return_to=%2Fapp%2Fnotes%3Fid%3D7")),
            Some("/app/notes?id=7".to_owned())
        );
        assert_eq!(
            requested_return_to(Some("return_to=/app/notes?id=7")),
            Some("/app/notes?id=7".to_owned())
        );
        assert_eq!(
            requested_return_to(Some("return_to=%2Fapp%2F%25250D%25250A")),
            Some("/app/%250D%250A".to_owned()),
            "the escape is decoded once by the query and once by the judge, never again"
        );
        assert_eq!(requested_return_to(Some("return_to=//evil.example")), None);
        assert_eq!(requested_return_to(Some("return_to=/a&return_to=/b")), None);
        assert_eq!(requested_return_to(Some("other=/a")), None);
        assert_eq!(requested_return_to(None), None);
    }

    /// Spec 057 FR-003, B-6: a cookie sealed before the field existed opens.
    #[test]
    fn a_login_state_sealed_without_a_return_to_opens() {
        let key = crate::envelope::SessionKey::from_bytes(&[5u8; 32]).expect("a key");
        let old = serde_json::json!({
            "state": "s",
            "nonce": "n",
            "verifier": "v",
            "issued": 7,
        });
        let sealed = seal(&old, &key).expect("it seals");
        let opened: LoginState = open(&sealed, &key).expect("it opens");
        assert_eq!(opened.return_to, None);
        assert_eq!(opened.state, "s");
    }

    #[test]
    fn the_routes_are_the_three_this_spec_names() {
        assert_eq!(crate::session::SESSION_PREFIX, "/session");
        assert_eq!(LOGIN_PATH, "/login");
        assert_eq!(CALLBACK_PATH, "/callback");
        assert_eq!(LOGOUT_PATH, "/logout");
    }

    /// Spec 057 B-2 and B-4, the open-redirect property: no value that
    /// `same_origin_path` accepts can leave the cell's origin once resolved.
    /// The oracle is the `url` crate (the WHATWG parser a browser follows),
    /// not our own reasoning: for every accepted value, joining it onto a
    /// concrete origin must yield the SAME origin. A hand-rolled xorshift64
    /// generator (the repo pins no proptest dependency) draws short strings
    /// from the dangerous alphabet (slashes, backslashes, percent-escapes one
    /// and two levels deep, control bytes, dots, a colon, query and fragment
    /// marks), biased to a leading `/` so the accepting branch is exercised.
    /// A curated list of known redirect vectors runs through the same oracle.
    #[test]
    #[allow(clippy::indexing_slicing)]
    fn an_accepted_return_to_never_leaves_the_origin() {
        use url::Url;

        let base = Url::parse("https://cell.example.com/").expect("the base origin parses");

        let check = |s: &str| {
            if same_origin_path(s).is_ok() {
                let joined = base
                    .join(s)
                    .unwrap_or_else(|e| panic!("accepted {s:?} but the url crate refused it: {e}"));
                assert_eq!(
                    joined.origin(),
                    base.origin(),
                    "accepted {s:?} resolved off-origin to {joined}"
                );
            }
        };

        for s in [
            "/",
            "//evil.com",
            "/\\evil.com",
            "\\\\evil.com",
            "/%2f%2fevil.com",
            "/%2F/evil.com",
            "/%252f%252fevil.com",
            "/%5cevil.com",
            "/%5Cevil.com",
            "/.//evil.com",
            "/..//evil.com",
            "/%2e%2e//evil.com",
            "/%2E/x",
            "https://evil.com",
            "/\tx",
            "/ /x",
            "/app?r=//evil.com",
            "/app#//evil.com",
            "/%00",
            "/%",
            "/%zz",
            "/a%2",
            "/\u{0085}x",
            "/session",
            "/auth/v1/",
            "/\\/evil.com",
            "/@evil.com",
            "/\t/evil.com",
        ] {
            check(s);
        }

        let alphabet: &[u8] = b"/\\.%abcef0125: \t\n\r?#@";
        let mut state: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..100_000 {
            let len = (next() % 12) as usize;
            let mut bytes: Vec<u8> = Vec::with_capacity(len + 1);
            // Bias to a leading slash: a value without one is rejected at once,
            // so this spends the draws on the branch that actually decides.
            if !next().is_multiple_of(4) {
                bytes.push(b'/');
            }
            for _ in 0..len {
                bytes.push(alphabet[(next() as usize) % alphabet.len()]);
            }
            // Every byte above is ASCII, so this is a faithful round-trip.
            let s = String::from_utf8(bytes).expect("an ascii alphabet is valid utf8");
            check(&s);
        }
    }
}
