//! The operator's own rauthy API key (spec 058).
//!
//! The app key ([`crate::keys::ADMIN_KEY_NAME`]) is presented by the
//! long-running processes and holds only what the chassis calls with it. An
//! operator's rare tasks, lifting an IP block and removing a user, get a
//! second key, [`OPERATOR_KEY_NAME`], holding exactly
//! [`rauthy_env::OPERATOR_KEY_ACCESS`]. `supervise` provisions it through the
//! passkey-only backup admin's session ([`ensure`], B-3), and only the
//! `rahi idp blocks`, `unblock` and `delete-user` verbs present it
//! ([`Operator`], B-4). `serve` never reads it.
//!
//! Every route here was read from rauthy's source, and none is discovered by
//! trying one: rauthy blacklists the address that asks for a path it treats
//! as scanning (B-5).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write as _;
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use rahi_types::{Error, Result};
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::rauthy_session::{AdminSession, CALL_TIMEOUT, USER_AGENT};
use crate::{KeySet, OPERATOR_TOKEN_FILE, rauthy_env};

/// The operator key's name in rauthy, and the prefix of its token
/// (`rahi-operator$<secret>`).
pub const OPERATOR_KEY_NAME: &str = "rahi-operator";

const API_KEYS_PATH: &str = "/auth/v1/api_keys";
const BLACKLIST_PATH: &str = "/auth/v1/blacklist";
const USERS_PATH: &str = "/auth/v1/users";

/// Where the operator token is custodied: the key set, or, when the key set
/// is a read-only Secret mount (spec 032 B-2), `fallback`, rauthy's directory
/// on the volume, as [`crate::supervise::client_secret_path`] does for the
/// client secret (058 D-7).
fn write_path(keys: &KeySet, fallback: &Path) -> PathBuf {
    let in_keys = keys.path(OPERATOR_TOKEN_FILE);
    if in_keys.exists() || crate::dir_is_writable(keys.dir()) {
        return in_keys;
    }
    fallback.join(OPERATOR_TOKEN_FILE)
}

/// The custodied token, or `None` when neither place holds one. Reads only.
///
/// # Errors
///
/// [`Error::Io`] when a file is there and cannot be read; [`Error::Config`]
/// when it is not UTF-8.
pub fn token(keys: &KeySet, fallback: &Path) -> Result<Option<String>> {
    for held in [keys.clone(), KeySet::at(fallback)] {
        if held.path(OPERATOR_TOKEN_FILE).exists() {
            return held.read_text(OPERATOR_TOKEN_FILE).map(Some);
        }
    }
    Ok(None)
}

fn write_token(keys: &KeySet, fallback: &Path, token: &str) -> Result<()> {
    let path = write_path(keys, fallback);
    if path.starts_with(keys.dir()) {
        return keys.write(OPERATOR_TOKEN_FILE, token.as_bytes());
    }
    let refused =
        |err: std::io::Error| Error::Io(format!("{} cannot be written: {err}", path.display()));
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(crate::KEY_FILE_MODE)
        .open(&path)
        .and_then(|mut file| file.write_all(token.as_bytes()))
        .map_err(refused)?;
    crate::set_mode(&path, crate::KEY_FILE_MODE)
}

/// What [`ensure`] found or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ensured {
    /// The token works and its access is exactly B-1's; no key was
    /// administered.
    Current,
    /// The key did not exist and was created.
    Created,
    /// The key existed and its token was absent or refused: access set,
    /// secret renewed.
    Renewed,
    /// The token works but its access or expiry was not B-1's: access set.
    AccessReset,
    /// The key set holds no backup passkey, so nothing can administer keys.
    NoPasskey,
}

/// What the custodied token is worth to rauthy.
enum Standing {
    Exact,
    OtherAccess,
    Refused,
}

/// Make sure rauthy holds the operator key with exactly B-1's access and
/// that this deployment holds a token for it (B-3).
///
/// `fallback` is where the token goes when `keys` is a read-only mount.
///
/// # Errors
///
/// [`Error::Unauthorized`] when rauthy refuses the backup admin;
/// [`Error::Upstream`] when rauthy is unreachable or answers a call as its
/// source says it does not; [`Error::Config`] when the key set holds a token
/// that must be replaced and cannot be written; [`Error::Io`] when the token
/// cannot be read or written. No error carries a token.
pub async fn ensure(base: &str, keys: &KeySet, fallback: &Path) -> Result<Ensured> {
    let Some(passkey) = keys.backup_passkey()? else {
        return Ok(Ensured::NoPasskey);
    };
    let held = token(keys, fallback)?;
    let standing = match &held {
        None => Standing::Refused,
        Some(token) => Operator::with_token(base, token)?.standing().await?,
    };
    if matches!(standing, Standing::Exact) {
        return Ok(Ensured::Current);
    }
    let renew = matches!(standing, Standing::Refused);
    // Refused before the old secret is replaced: a new one that cannot be
    // written would be lost at every start.
    if renew
        && write_path(keys, fallback).starts_with(keys.dir())
        && !crate::dir_is_writable(keys.dir())
    {
        return Err(Error::Config(format!(
            "rauthy refuses the {OPERATOR_TOKEN_FILE} in the read-only key set {}; remove it \
             from the Secret and the next start mints one on the volume",
            keys.dir().display()
        )));
    }

    let mut session = AdminSession::new(base)?;
    session.login(&passkey).await?;
    let access: Value = serde_json::from_str(rauthy_env::OPERATOR_KEY_ACCESS)
        .map_err(|err| Error::Config(format!("the operator key access is not JSON: {err}")))?;
    let request = json!({ "name": OPERATOR_KEY_NAME, "exp": null, "access": access });

    if renew && !key_exists(&mut session).await? {
        let minted = administer(&mut session, Method::POST, API_KEYS_PATH, Some(&request)).await?;
        write_token(keys, fallback, minted_token(&minted)?)?;
        return Ok(Ensured::Created);
    }
    let key = format!("{API_KEYS_PATH}/{OPERATOR_KEY_NAME}");
    administer(&mut session, Method::PUT, &key, Some(&request)).await?;
    if !renew {
        return Ok(Ensured::AccessReset);
    }
    let minted = administer(&mut session, Method::PUT, &format!("{key}/secret"), None).await?;
    write_token(keys, fallback, minted_token(&minted)?)?;
    Ok(Ensured::Renewed)
}

/// Whether rauthy lists a key of this name. The listing decides it, rather
/// than a creation that fails: rauthy answers a duplicate name with a
/// database error it does not distinguish (058 D-6).
async fn key_exists(session: &mut AdminSession) -> Result<bool> {
    #[derive(Deserialize)]
    struct Keys {
        keys: Vec<Named>,
    }
    #[derive(Deserialize)]
    struct Named {
        name: String,
    }
    let body = administer(session, Method::GET, API_KEYS_PATH, None).await?;
    let listed: Keys = serde_json::from_str(&body)
        .map_err(|err| Error::Upstream(format!("rauthy's API key list does not parse: {err}")))?;
    Ok(listed.keys.iter().any(|k| k.name == OPERATOR_KEY_NAME))
}

/// One key administration call through the backup admin's session.
async fn administer(
    session: &mut AdminSession,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Result<String> {
    let what = format!("{method} {path}");
    let (status, text) = session.call(method, path, body).await?;
    answered(status, text, &what)
}

/// The token rauthy minted: its answer is the whole `name$secret`. The
/// answer is a secret, so a bad one is reported without being quoted.
fn minted_token(answer: &str) -> Result<&str> {
    let token = answer.trim();
    if well_formed(token) {
        return Ok(token);
    }
    Err(Error::Upstream(format!(
        "rauthy answered a new {OPERATOR_KEY_NAME} secret that is not {OPERATOR_KEY_NAME}$<secret>"
    )))
}

fn well_formed(token: &str) -> bool {
    token
        .strip_prefix(OPERATOR_KEY_NAME)
        .and_then(|rest| rest.strip_prefix('$'))
        .is_some_and(|secret| !secret.is_empty() && secret.chars().all(|c| c.is_ascii_graphic()))
}

/// `text` when rauthy accepted, else rauthy's status and body (B-4).
fn answered(status: StatusCode, text: String, what: &str) -> Result<String> {
    if status.is_success() {
        return Ok(text);
    }
    let said = format!("rauthy answered {status} to {what}: {text}");
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(Error::Unauthorized(said));
    }
    Err(Error::Upstream(said))
}

/// An access list as a set of rights per group, so order and repetition do
/// not read as a difference.
type Access = BTreeMap<String, BTreeSet<String>>;

#[derive(Deserialize)]
struct Grant {
    group: String,
    access_rights: Vec<String>,
}

fn access_of(grants: Vec<Grant>) -> Access {
    let mut access = Access::new();
    for grant in grants {
        access
            .entry(grant.group)
            .or_default()
            .extend(grant.access_rights);
    }
    access.retain(|_, rights| !rights.is_empty());
    access
}

/// One blacklisted address.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Block {
    /// The address, as rauthy keys it.
    pub ip: String,
    /// When the block ends, in seconds since the epoch.
    pub exp: i64,
}

impl Block {
    /// When the block ends, as a UTC stamp.
    #[must_use]
    pub fn expires(&self) -> String {
        crate::utc_stamp(u64::try_from(self.exp).unwrap_or(0))
    }
}

/// A user, as `delete-user` shows it before it acts.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct User {
    /// rauthy's id, the principal's `sub`.
    pub id: String,
    /// The login name.
    pub email: String,
}

/// A rauthy user id as this chassis puts it in a path: one segment, so no
/// value reaches a route other than the one B-4 names (B-5).
///
/// # Errors
///
/// [`Error::Validation`] when `id` is empty or holds anything but ASCII
/// letters, digits, `-` and `_`.
pub fn check_user_id(id: &str) -> Result<()> {
    if !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Ok(());
    }
    Err(Error::Validation(format!("{id:?} is not a rauthy user id")))
}

/// rauthy with the operator token: the calls the three verbs make (B-4).
pub struct Operator {
    base: String,
    token: String,
    client: reqwest::Client,
}

impl std::fmt::Debug for Operator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Operator")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Operator {
    /// The operator of rauthy at `base`, with the token `keys` or `fallback`
    /// custodies.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] naming `operator_token` when neither holds one;
    /// otherwise as [`token`].
    pub fn open(base: &str, keys: &KeySet, fallback: &Path) -> Result<Self> {
        let Some(token) = token(keys, fallback)? else {
            return Err(Error::Config(format!(
                "no {OPERATOR_TOKEN_FILE} in {} or {}: `rahi supervise` mints it at start, and \
                 says why on its own output when it cannot (spec 058 B-3)",
                keys.dir().display(),
                fallback.display()
            )));
        };
        Self::with_token(base, &token)
    }

    fn with_token(base: &str, token: &str) -> Result<Self> {
        let client = rahi_idp::back_channel::builder()?
            .timeout(CALL_TIMEOUT)
            .user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| Error::Config(format!("the loopback client cannot be built: {err}")))?;
        Ok(Self {
            base: base.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            client,
        })
    }

    async fn send(&self, method: Method, path: &str) -> Result<(StatusCode, String)> {
        let url = format!("{}{path}", self.base);
        let response = self
            .client
            .request(method, &url)
            .header(
                reqwest::header::AUTHORIZATION,
                format!("{} {}", rahi_idp::API_KEY_SCHEME, self.token),
            )
            .send()
            .await
            .map_err(|err| Error::Upstream(format!("rauthy is unreachable at {url}: {err}")))?;
        let status = response.status();
        let text = response.text().await.map_err(|err| {
            Error::Upstream(format!("rauthy's answer at {url} cannot be read: {err}"))
        })?;
        Ok((status, text))
    }

    async fn call(&self, method: Method, path: &str) -> Result<String> {
        let what = format!("{method} {path}");
        let (status, text) = self.send(method, path).await?;
        answered(status, text, &what)
    }

    /// What rauthy says of this token (B-3's `test` route).
    async fn standing(&self) -> Result<Standing> {
        #[derive(Deserialize)]
        struct Tested {
            expires: Option<i64>,
            access: Vec<Grant>,
        }
        if !well_formed(&self.token) {
            return Ok(Standing::Refused);
        }
        let path = format!("{API_KEYS_PATH}/{OPERATOR_KEY_NAME}/test");
        let (status, text) = self.send(Method::GET, &path).await?;
        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            return Ok(Standing::Refused);
        }
        let text = answered(status, text, &format!("GET {path}"))?;
        let tested: Tested = serde_json::from_str(&text).map_err(|err| {
            Error::Upstream(format!(
                "rauthy's answer to GET {path} does not parse: {err}"
            ))
        })?;
        let wanted: Vec<Grant> = serde_json::from_str(rauthy_env::OPERATOR_KEY_ACCESS)
            .map_err(|err| Error::Config(format!("the operator key access is not JSON: {err}")))?;
        if tested.expires.is_none() && access_of(tested.access) == access_of(wanted) {
            return Ok(Standing::Exact);
        }
        Ok(Standing::OtherAccess)
    }

    /// Every blacklisted address (`GET /auth/v1/blacklist`).
    ///
    /// # Errors
    ///
    /// [`Error::Unauthorized`] or [`Error::Upstream`] with rauthy's status
    /// and body when it refuses.
    pub async fn blocks(&self) -> Result<Vec<Block>> {
        #[derive(Deserialize)]
        struct Listed {
            ips: Vec<Block>,
        }
        let body = self.call(Method::GET, BLACKLIST_PATH).await?;
        serde_json::from_str::<Listed>(&body)
            .map(|listed| listed.ips)
            .map_err(|err| Error::Upstream(format!("rauthy's blacklist does not parse: {err}")))
    }

    /// Lift the block on `ip` (`DELETE /auth/v1/blacklist/{ip}`). rauthy
    /// accepts an address it does not block.
    ///
    /// # Errors
    ///
    /// As [`Operator::blocks`].
    pub async fn unblock(&self, ip: IpAddr) -> Result<()> {
        self.call(Method::DELETE, &format!("{BLACKLIST_PATH}/{ip}"))
            .await
            .map(|_| ())
    }

    /// The user with this id (`GET /auth/v1/users/{id}`).
    ///
    /// # Errors
    ///
    /// As [`check_user_id`] and [`Operator::blocks`].
    pub async fn user(&self, id: &str) -> Result<User> {
        check_user_id(id)?;
        let body = self
            .call(Method::GET, &format!("{USERS_PATH}/{id}"))
            .await?;
        serde_json::from_str(&body)
            .map_err(|err| Error::Upstream(format!("rauthy's user record does not parse: {err}")))
    }

    /// Delete the user with this id (`DELETE /auth/v1/users/{id}`).
    ///
    /// # Errors
    ///
    /// As [`Operator::user`].
    pub async fn delete_user(&self, id: &str) -> Result<()> {
        check_user_id(id)?;
        self.call(Method::DELETE, &format!("{USERS_PATH}/{id}"))
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Access {
        access_of(serde_json::from_str(text).expect("the access is JSON"))
    }

    /// FR-001: exactly B-1's groups and rights, so a widening is a
    /// deliberate edit here.
    #[test]
    fn the_operator_access_is_exactly_b1s() {
        let rights = || BTreeSet::from(["read".to_owned(), "delete".to_owned()]);
        assert_eq!(
            parsed(rauthy_env::OPERATOR_KEY_ACCESS),
            Access::from([
                ("Blacklist".to_owned(), rights()),
                ("Users".to_owned(), rights()),
            ])
        );
    }

    /// FR-002: the app key's access is what it was before this spec.
    #[test]
    fn the_app_access_is_unchanged_and_holds_none_of_the_operators_rights() {
        assert_eq!(
            rauthy_env::API_KEY_ACCESS,
            r#"[{"group":"Clients","access_rights":["read","create","update"]},{"group":"Secrets","access_rights":["read"]},{"group":"Users","access_rights":["read","create","update"]},{"group":"Roles","access_rights":["read","create"]},{"group":"Scopes","access_rights":["read","create"]},{"group":"Sessions","access_rights":["delete"]}]"#
        );
        let app = parsed(rauthy_env::API_KEY_ACCESS);
        assert!(!app.contains_key("Blacklist"));
        assert!(!app.contains_key("ApiKeys"));
        assert!(!app.get("Users").expect("Users").contains("delete"));
    }

    #[test]
    fn a_user_id_is_one_path_segment() {
        assert!(check_user_id("aB3-_x").is_ok());
        for bad in ["", "a/b", "..", "a?b", "a%2Fb", "a b"] {
            assert!(check_user_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_bad_minted_answer_is_not_quoted() {
        assert_eq!(
            minted_token("rahi-operator$abc\n").expect("a token"),
            "rahi-operator$abc"
        );
        let err = minted_token("rahi$leaked").expect_err("the wrong key");
        assert!(!err.to_string().contains("leaked"), "{err}");
    }
}
