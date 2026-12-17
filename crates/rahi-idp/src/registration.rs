//! Dynamic client registration is rauthy's, and this is only how it is told
//! (spec 025 B-7, B-8).
//!
//! A command line tool or an agent runtime that has never seen this
//! deployment needs a client id before it can start an authorization code
//! flow, and RFC 7591 is how it gets one. rauthy implements that endpoint;
//! this crate does not reimplement it, does not proxy it a second time, and
//! does not mint anything of its own on the way. What lives here is the one
//! setting that decides whether the endpoint is open, gated by a token, or
//! off, plus the two derived facts that follow from it: what
//! [`crate::resource`] advertises, and what the packaging spec must put in
//! rauthy's environment.
//!
//! The default is [`Registration::Token`] and that is a security position,
//! not a convenience: an open registration endpoint on a public origin
//! accepts a client from anybody who can reach it, and the abuse that
//! follows is registered clients nobody asked for, sitting in the IdP's
//! database, each one a name a user might be asked to trust.
//!
//! **The device code grant is rauthy's too** (B-8). It is published in
//! rauthy's discovery document at [`DEVICE_AUTHORIZATION_PATH`] under this
//! cell's own origin, reachable through the raw proxy of spec 021, and it is
//! the supported flow for a client that cannot open a browser redirect.
//! Nothing in this chassis implements a leg of it.

use std::collections::BTreeSet;

use rahi_types::{EnvReader, Error, Result};
use serde::{Deserialize, Serialize};

use crate::resource::Resource;

/// rauthy's dynamic client registration endpoint, under the issuer path.
pub const REGISTRATION_PATH: &str = "/auth/v1/clients_dyn";
/// rauthy's device authorization endpoint, under the issuer path (B-8).
pub const DEVICE_AUTHORIZATION_PATH: &str = "/auth/v1/oidc/device";
/// The variable an operator sets to move off the default.
pub const ENV_REGISTRATION: &str = "RAHI_IDP_REGISTRATION";
/// rauthy's own switch for the endpoint.
pub const RAUTHY_ENABLE_VAR: &str = "ENABLE_DYN_CLIENT_REG";
/// rauthy's own variable for the registration token.
pub const RAUTHY_TOKEN_VAR: &str = "DYN_CLIENT_REG_TOKEN";
/// rauthy's allow-list of RFC 8707 resources a dynamic client may ask for
/// (`dynamic_clients.allowed_resources`, spec 052 B-2). One value per line,
/// matched verbatim, empty by default.
pub const RAUTHY_ALLOWED_RESOURCES_VAR: &str = "DYN_CLIENT_ALLOWED_RESOURCES";
/// The scopes a dynamic client is registered with, which is every scope it
/// can ever be granted (`dynamic_clients.allowed_scopes`, spec 052 B-4). One
/// value per line.
pub const RAUTHY_ALLOWED_SCOPES_VAR: &str = "DYN_CLIENT_ALLOWED_SCOPES";
/// The scopes a dynamic client is granted without asking
/// (`dynamic_clients.default_scopes`). One value per line.
pub const RAUTHY_DEFAULT_SCOPES_VAR: &str = "DYN_CLIENT_DEFAULT_SCOPES";
/// The access token lifetime a dynamic client is registered with
/// (`dynamic_clients.default_token_lifetime`, spec 052 B-4): a number and a
/// unit, because rauthy reads a duration by its last character.
pub const RAUTHY_TOKEN_LIFETIME_VAR: &str = "DYN_CLIENT_DEFAULT_TOKEN_LIFETIME";
/// How often one address may register a client when no registration token
/// is required (`dynamic_clients.rate_limit_reg`, spec 052 D-13): rauthy
/// applies it only to an open endpoint.
pub const RAUTHY_RATE_LIMIT_REG_VAR: &str = "DYN_CLIENT_RATE_LIMIT_REG";
/// The value [`RAUTHY_RATE_LIMIT_REG_VAR`] is pinned to: rauthy `v0.38.2`'s
/// own default, one registration per address per hour, which 052 D-8 keeps.
/// Pinned rather than left unset, because rauthy takes an environment value
/// over its configuration file, so neither the rendered environment nor the
/// file can lower it.
pub const RAUTHY_RATE_LIMIT_REG: &str = "1h";
/// The algorithm a dynamic client's access and id tokens are signed with
/// when its registration requests none
/// (`dynamic_clients.default_token_alg`, spec 052 B-3, D-18): rauthy
/// `v0.38.4` and later, default `EdDSA`. RFC 7591 has no field for the
/// access token algorithm, so a standards-only client always gets this one.
pub const RAUTHY_DEFAULT_TOKEN_ALG_VAR: &str = "DYN_CLIENT_DEFAULT_TOKEN_ALG";
/// The value [`RAUTHY_DEFAULT_TOKEN_ALG_VAR`] is pinned to: the one
/// algorithm the resource server verifies (025 B-3), which stays the only
/// one it verifies.
pub const RAUTHY_DEFAULT_TOKEN_ALG: &str = "RS256";
/// Every rauthy variable [`Registration::rauthy_env`] may set, and
/// [`RAUTHY_TOKEN_VAR`], which the packaging adds beside them. A supervisor
/// clears all of them before applying the rendered set, so a value nobody
/// derived never reaches rauthy.
pub const RAUTHY_DYNAMIC_CLIENT_VARS: [&str; 8] = [
    RAUTHY_ENABLE_VAR,
    RAUTHY_TOKEN_VAR,
    RAUTHY_ALLOWED_RESOURCES_VAR,
    RAUTHY_ALLOWED_SCOPES_VAR,
    RAUTHY_DEFAULT_SCOPES_VAR,
    RAUTHY_TOKEN_LIFETIME_VAR,
    RAUTHY_RATE_LIMIT_REG_VAR,
    RAUTHY_DEFAULT_TOKEN_ALG_VAR,
];
/// The one scope every dynamic client holds: without it rauthy issues no id
/// token and the authorization code flow has nothing to return.
pub const SCOPE_OPENID: &str = "openid";
/// The first rauthy release that reads [`RAUTHY_ALLOWED_RESOURCES_VAR`]
/// (upstream `0eb1b589`, released in `v0.37.0`). An older rauthy ignores the
/// variable and refuses every `resource` from a dynamic client.
pub const RAUTHY_ALLOWED_RESOURCES_SINCE: (u64, u64, u64) = (0, 37, 0);
/// The first rauthy release that reads [`RAUTHY_DEFAULT_TOKEN_ALG_VAR`]
/// (sebadob/rauthy#2094, pull request #2097, released in `v0.38.4`). An
/// older rauthy ignores the variable and signs a client that requested no
/// algorithm `EdDSA`, which the resource server refuses (spec 052 B-3, D-19).
pub const RAUTHY_DEFAULT_TOKEN_ALG_SINCE: (u64, u64, u64) = (0, 38, 4);
/// The longest lifetime rauthy's duration parser takes, in seconds: it
/// reads the number as a `u32`.
const MAX_RAUTHY_DURATION_SECS: u64 = u32::MAX as u64;

/// What a client that registers itself may obtain (spec 052 B-2, B-4): the
/// one resource it may name, the scopes it may be granted, and how long its
/// access token lives.
///
/// Built from the cell's own published resource and its manifest, never
/// from a request. Everything here is a ceiling on an anonymous party, so
/// the constructor refuses a value it cannot render exactly: rauthy reads
/// its lists one entry per line, and a stray line break inside a value
/// would be a second entry nobody declared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicClients {
    resource: String,
    scopes: BTreeSet<String>,
    token_lifetime_secs: u64,
}

impl DynamicClients {
    /// The settings for `resource`, the scopes the manifest declares, and
    /// the cell's access token lifetime in seconds.
    ///
    /// [`SCOPE_OPENID`] is always among the scopes. The resource is the
    /// published one and nothing else: no wildcard, no second form.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when the resource or a scope is empty or holds
    /// whitespace or a control character, or when the lifetime is zero or
    /// longer than rauthy can read.
    pub fn new<I, S>(resource: &Resource, scopes: I, token_lifetime_secs: u64) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let resource = resource.as_str();
        if !is_one_entry(resource) {
            return Err(Error::Config(format!(
                "the resource {resource:?} cannot be allow-listed for dynamic clients: it is \
                 empty or holds whitespace or a control character"
            )));
        }
        let mut granted = BTreeSet::from([SCOPE_OPENID.to_owned()]);
        for scope in scopes {
            let scope: String = scope.into();
            if !is_one_entry(&scope) {
                return Err(Error::Config(format!(
                    "the scope {scope:?} cannot be allowed for dynamic clients: it is empty or \
                     holds whitespace or a control character"
                )));
            }
            granted.insert(scope);
        }
        if token_lifetime_secs == 0 || token_lifetime_secs > MAX_RAUTHY_DURATION_SECS {
            return Err(Error::Config(format!(
                "a dynamic client's access token lifetime of {token_lifetime_secs}s is not \
                 between 1 and {MAX_RAUTHY_DURATION_SECS} seconds"
            )));
        }
        Ok(Self {
            resource: resource.to_owned(),
            scopes: granted,
            token_lifetime_secs,
        })
    }

    /// The one resource a dynamic client may name (B-2).
    #[must_use]
    pub fn resource(&self) -> &str {
        &self.resource
    }

    /// The scopes a dynamic client may be granted (B-4), ordered.
    #[must_use]
    pub const fn scopes(&self) -> &BTreeSet<String> {
        &self.scopes
    }

    /// A dynamic client's access token lifetime, in seconds (B-4).
    #[must_use]
    pub const fn token_lifetime_secs(&self) -> u64 {
        self.token_lifetime_secs
    }
}

/// Whether `value` is exactly one entry of a list rauthy reads line by line:
/// not empty, and free of whitespace and control characters.
fn is_one_entry(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Whether a client may register itself, and on what terms (B-7).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Registration {
    /// No registration endpoint. Clients are registered by an operator.
    Off,
    /// Registration requires a bearer token communicated in advance. The
    /// default, because an open endpoint on a public origin is an abuse
    /// surface.
    #[default]
    Token,
    /// Anybody who can reach the origin may register a client.
    Open,
}

impl Registration {
    /// The wire name, which is also what [`Registration::parse`] accepts.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Token => "token",
            Self::Open => "open",
        }
    }

    /// Parse one of `off`, `token`, `open`.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] for anything else. A misspelled setting is refused
    /// rather than defaulted: silently reading `toke` as the default would be
    /// indistinguishable from reading it as `open`.
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(Self::Off),
            "token" => Ok(Self::Token),
            "open" => Ok(Self::Open),
            other => Err(Error::Config(format!(
                "{ENV_REGISTRATION} must be one of off, token, open; got {other:?}"
            ))),
        }
    }

    /// Read the setting from the environment, defaulting to
    /// [`Registration::Token`].
    ///
    /// # Errors
    ///
    /// As [`Registration::parse`].
    pub fn from_env(reader: &dyn EnvReader) -> Result<Self> {
        match reader
            .get(ENV_REGISTRATION)
            .map(|raw| raw.trim().to_owned())
            .filter(|raw| !raw.is_empty())
        {
            None => Ok(Self::default()),
            Some(raw) => Self::parse(&raw),
        }
    }

    /// Whether the metadata document names a registration endpoint (B-7).
    ///
    /// `off` advertises nothing, because a document that names an endpoint
    /// rauthy will refuse sends every new client into a 404 it cannot
    /// interpret.
    #[must_use]
    pub const fn is_advertised(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Whether the packaging must custody a registration token for rauthy.
    #[must_use]
    pub const fn needs_token(self) -> bool {
        matches!(self, Self::Token)
    }

    /// What rauthy is configured with for this setting (025 B-7, 052 B-1 to
    /// B-4).
    ///
    /// `off` is the switch and nothing else: with no allow-list rauthy
    /// refuses every `resource` from a dynamic client. `token` and `open`
    /// enable the endpoint and bound what a client that used it can obtain:
    /// the one resource it may name, the scopes it may hold, the scope it
    /// holds unasked, and its access token lifetime. Both also pin the
    /// registration rate limit (D-13), which rauthy applies only to `open`,
    /// and the algorithm a client that requests none is signed with (B-3,
    /// D-18), to the one the resource server verifies.
    ///
    /// The packaging applies these to rauthy and, when
    /// [`Registration::needs_token`] is true, adds [`RAUTHY_TOKEN_VAR`] from
    /// the key set: the token itself is a secret and this crate never holds
    /// one.
    #[must_use]
    pub fn rauthy_env(self, settings: &DynamicClients) -> Vec<(&'static str, String)> {
        match self {
            Self::Off => vec![(RAUTHY_ENABLE_VAR, "false".to_owned())],
            Self::Token | Self::Open => vec![
                (RAUTHY_ENABLE_VAR, "true".to_owned()),
                (RAUTHY_ALLOWED_RESOURCES_VAR, settings.resource.clone()),
                (
                    RAUTHY_ALLOWED_SCOPES_VAR,
                    settings
                        .scopes
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
                (RAUTHY_DEFAULT_SCOPES_VAR, SCOPE_OPENID.to_owned()),
                (
                    RAUTHY_TOKEN_LIFETIME_VAR,
                    format!("{}s", settings.token_lifetime_secs),
                ),
                (RAUTHY_RATE_LIMIT_REG_VAR, RAUTHY_RATE_LIMIT_REG.to_owned()),
                (
                    RAUTHY_DEFAULT_TOKEN_ALG_VAR,
                    RAUTHY_DEFAULT_TOKEN_ALG.to_owned(),
                ),
            ],
        }
    }

    /// The registration endpoint on `origin`, when there is one to advertise.
    #[must_use]
    pub fn endpoint(self, origin: &str) -> Option<String> {
        self.is_advertised()
            .then(|| format!("{origin}{REGISTRATION_PATH}"))
    }

    /// The device authorization endpoint on `origin` (B-8).
    ///
    /// Documented rather than implemented: a client with no browser uses
    /// rauthy's device code grant through the proxy, and this chassis has no
    /// leg of that flow to contribute.
    #[must_use]
    pub fn device_endpoint(origin: &str) -> String {
        format!("{origin}{DEVICE_AUTHORIZATION_PATH}")
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn the_default_is_the_gated_one() {
        assert_eq!(Registration::default(), Registration::Token);
        let empty: BTreeMap<&str, &str> = BTreeMap::new();
        assert_eq!(
            Registration::from_env(&empty).expect("the default needs no setting"),
            Registration::Token
        );
    }

    #[test]
    fn every_accepted_value_round_trips_and_the_rest_are_refused() {
        for value in [Registration::Off, Registration::Token, Registration::Open] {
            assert_eq!(
                Registration::parse(value.as_str()).expect("its own name parses"),
                value
            );
        }
        assert_eq!(
            Registration::parse("OPEN").expect("the case is not the setting"),
            Registration::Open
        );
        let err = Registration::parse("toke").expect_err("a typo is not a default");
        assert_eq!(err.kind(), "config");
    }

    #[test]
    fn the_environment_is_read_and_a_bad_value_is_a_config_error() {
        let env = BTreeMap::from([(ENV_REGISTRATION, "off")]);
        assert_eq!(
            Registration::from_env(&env).expect("off is a setting"),
            Registration::Off
        );
        let bad = BTreeMap::from([(ENV_REGISTRATION, "yes")]);
        assert_eq!(
            Registration::from_env(&bad)
                .expect_err("a value nobody defined")
                .kind(),
            "config"
        );
    }

    #[test]
    fn off_advertises_nothing_and_the_other_two_advertise_rauthys_endpoint() {
        let origin = "https://cell.example.com";
        assert_eq!(Registration::Off.endpoint(origin), None);
        assert_eq!(
            Registration::Token.endpoint(origin).as_deref(),
            Some("https://cell.example.com/auth/v1/clients_dyn")
        );
        assert_eq!(
            Registration::Open.endpoint(origin),
            Registration::Token.endpoint(origin),
            "the endpoint is rauthy's either way; what differs is who may use it"
        );
    }

    fn settings(scopes: &[&str], lifetime: u64) -> Result<DynamicClients> {
        let config = rahi_types::Config::from_env(&BTreeMap::from([(
            "RAHI_PUBLIC_URL",
            "https://cell.example.com",
        )]))
        .expect("the fixture environment is well formed");
        let idp = crate::IdpConfig::derive(&config, "cell").expect("the identity derives");
        let resource = Resource::derive(&idp).expect("the resource derives");
        DynamicClients::new(&resource, scopes.iter().copied(), lifetime)
    }

    fn value<'a>(env: &'a [(&'static str, String)], key: &str) -> Option<&'a str> {
        env.iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn rauthy_is_told_the_setting_and_only_token_needs_a_secret() {
        let settings = settings(&["notes:write"], 600).expect("the settings build");
        assert_eq!(
            Registration::Off.rauthy_env(&settings),
            vec![(RAUTHY_ENABLE_VAR, "false".to_owned())],
            "off is the switch and no allow-list at all"
        );
        for mode in [Registration::Token, Registration::Open] {
            let env = mode.rauthy_env(&settings);
            assert_eq!(value(&env, RAUTHY_ENABLE_VAR), Some("true"));
            assert_eq!(
                value(&env, RAUTHY_TOKEN_VAR),
                None,
                "the token is the packaging's to add; this crate never holds it"
            );
        }
        assert!(Registration::Token.needs_token());
        assert!(!Registration::Open.needs_token());
        assert!(!Registration::Off.needs_token());
    }

    #[test]
    fn an_enabled_endpoint_bounds_what_a_self_registered_client_obtains() {
        let settings = settings(&["notes:write", "notes:read", "notes:write"], 600)
            .expect("the settings build");
        let env = Registration::Open.rauthy_env(&settings);
        assert_eq!(
            value(&env, RAUTHY_ALLOWED_RESOURCES_VAR),
            Some("https://cell.example.com"),
            "the published resource and nothing else: one line, no wildcard, no second form"
        );
        assert_eq!(
            value(&env, RAUTHY_ALLOWED_SCOPES_VAR),
            Some("notes:read\nnotes:write\nopenid"),
            "one scope per line, which is how rauthy reads a list from its environment"
        );
        assert_eq!(value(&env, RAUTHY_DEFAULT_SCOPES_VAR), Some("openid"));
        assert_eq!(
            value(&env, RAUTHY_TOKEN_LIFETIME_VAR),
            Some("600s"),
            "rauthy reads a duration by its last character, so the unit is part of the value"
        );
        assert_eq!(
            value(&env, RAUTHY_RATE_LIMIT_REG_VAR),
            Some("1h"),
            "an open endpoint keeps rauthy's default limit, pinned so nothing can lower it (D-13)"
        );
        for mode in [Registration::Token, Registration::Open] {
            assert_eq!(
                value(&mode.rauthy_env(&settings), RAUTHY_DEFAULT_TOKEN_ALG_VAR),
                Some("RS256"),
                "a client that requests no algorithm is signed with the one the resource server verifies (B-3, D-18)"
            );
        }
        for (name, _) in &env {
            assert!(
                RAUTHY_DYNAMIC_CLIENT_VARS.contains(name),
                "{name} is set and a supervisor would not clear it"
            );
        }
    }

    #[test]
    fn no_scope_declared_is_openid_alone() {
        let settings = settings(&[], 600).expect("the settings build");
        let env = Registration::Token.rauthy_env(&settings);
        assert_eq!(value(&env, RAUTHY_ALLOWED_SCOPES_VAR), Some("openid"));
    }

    #[test]
    fn a_value_that_would_render_as_a_second_entry_is_refused() {
        for scope in ["", "notes write", "notes:write\nadmin", "a\tb", "a\u{0}b"] {
            let err = settings(&[scope], 600).expect_err("not one entry");
            assert_eq!(err.kind(), "config", "{scope:?}");
        }
        for lifetime in [0, u64::from(u32::MAX) + 1] {
            let err = settings(&[], lifetime).expect_err("not a lifetime rauthy reads");
            assert_eq!(err.kind(), "config", "{lifetime}");
        }
    }

    #[test]
    fn the_metadata_advertises_registration_exactly_when_rauthy_serves_it() {
        let settings = settings(&[], 600).expect("the settings build");
        for mode in [Registration::Off, Registration::Token, Registration::Open] {
            let env = mode.rauthy_env(&settings);
            assert_eq!(
                mode.is_advertised(),
                value(&env, RAUTHY_ENABLE_VAR) == Some("true"),
                "{mode:?}: an endpoint is advertised exactly when rauthy is told to serve it"
            );
        }
    }

    #[test]
    fn the_device_grant_is_named_and_not_implemented() {
        assert_eq!(
            Registration::device_endpoint("https://cell.example.com"),
            "https://cell.example.com/auth/v1/oidc/device"
        );
    }
}
