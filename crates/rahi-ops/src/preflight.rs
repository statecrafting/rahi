//! The preflight verb (B-3): every check by name, and nothing mutated.
//!
//! Preflight answers "would `serve` start here, and why not" without
//! starting it. Each check is reported pass or fail with a reason; the verb
//! exits `1` on any failure. A check whose precondition failed is reported
//! as skipped rather than silently omitted, so the list is the same length
//! on every run and a reader can diff two of them.

use std::fmt;

use rahi_idp::IdpConfig;
use rahi_idp::registration::{
    ENV_REGISTRATION, RAUTHY_ALLOWED_RESOURCES_SINCE, RAUTHY_ALLOWED_RESOURCES_VAR,
    RAUTHY_DEFAULT_TOKEN_ALG_SINCE, RAUTHY_ENABLE_VAR, RAUTHY_TOKEN_VAR, Registration,
};
use rahi_kernel::Manifest;
use rahi_ledger::Ledger;
use rahi_store::Store;
use rahi_types::{Config, EnvReader, Error, Result};

use crate::KeySet;
use crate::preflight_app::{self, AppCheck, AppLine, Ground, Ready};
use crate::rauthy_api::RauthyApi;

/// The least free space the volume may have, in bytes (512 MiB).
pub const MIN_FREE_BYTES: u64 = 512 * 1024 * 1024;

/// The check names, in the order they are reported.
pub const CHECKS: [&str; 14] = [
    "config",
    "cell",
    "data_dir",
    "keys",
    "restore_env",
    "hiqlite",
    "engine",
    "rauthy",
    "tokens",
    "registration",
    "ledger",
    "coverage",
    "backup_egress",
    "disk",
];

/// One check's verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The check passed; the detail says what was observed.
    Pass(String),
    /// The check passed with something the operator should see. The
    /// `registration` check emits it for a sub-hour open registration interval
    /// (spec 062 B-4); a cell's checks may too (spec 049 B-4, D-6).
    Warn(String),
    /// The check failed; the detail says why.
    Fail(String),
    /// The check could not run because an earlier one failed.
    Skipped(String),
}

impl Verdict {
    /// The printed line for a check named `name`.
    pub(crate) fn line(&self, name: &str) -> String {
        let (word, detail) = match self {
            Self::Pass(d) => ("PASS", d),
            Self::Warn(d) => ("WARN", d),
            Self::Fail(d) => ("FAIL", d),
            Self::Skipped(d) => ("SKIP", d),
        };
        format!("{word} {name}: {detail}")
    }
}

/// One named check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// One of [`CHECKS`].
    pub name: &'static str,
    /// What happened.
    pub verdict: Verdict,
}

impl Check {
    fn pass(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            verdict: Verdict::Pass(detail.into()),
        }
    }

    fn fail(name: &'static str, detail: impl Into<String>) -> Self {
        Self {
            name,
            verdict: Verdict::Fail(detail.into()),
        }
    }

    fn skipped(name: &'static str, because: &str) -> Self {
        let because = because.strip_prefix("skipped: ").unwrap_or(because);
        Self {
            name,
            verdict: Verdict::Skipped(format!("skipped: {because}")),
        }
    }

    fn of(name: &'static str, result: Result<String>) -> Self {
        match result {
            Ok(detail) => Self::pass(name, detail),
            Err(err) => Self::fail(name, err.to_string()),
        }
    }

    /// The check did not fail.
    #[must_use]
    pub fn ok(&self) -> bool {
        !matches!(self.verdict, Verdict::Fail(_))
    }
}

impl fmt::Display for Check {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.verdict.line(self.name))
    }
}

/// The whole report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Every check, in [`CHECKS`] order.
    pub checks: Vec<Check>,
    /// The cell's own checks, after the chassis's, in declaration order
    /// (spec 049 B-5). Empty for a cell that declares none.
    pub app: Vec<AppLine>,
    /// The cell's gate refused the volume as stale, a patched-era volume
    /// among them (spec 053 B-10): the verb answers exit `2` with this
    /// message after printing the report, not the exit `1` of a failed check.
    pub refused: Option<String>,
}

impl Report {
    /// No check failed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.checks.iter().all(Check::ok) && self.app.iter().all(AppLine::ok)
    }

    /// The check named `name`.
    #[must_use]
    pub fn check(&self, name: &str) -> Option<&Check> {
        self.checks.iter().find(|c| c.name == name)
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for check in &self.checks {
            writeln!(f, "{check}")?;
        }
        for line in &self.app {
            writeln!(f, "{line}")?;
        }
        write!(
            f,
            "preflight: {}",
            if self.passed() { "ok" } else { "failed" }
        )
    }
}

/// Run every check against `env` for the cell whose manifest is
/// `manifest_text`.
pub async fn run(env: &dyn EnvReader, manifest_text: &str) -> Report {
    run_inner(env, manifest_text, Vec::new()).await
}

/// [`run`], then the cell's own `checks` after the chassis's (spec 049).
pub async fn run_with_checks(
    env: &dyn EnvReader,
    manifest_text: &str,
    checks: Vec<AppCheck>,
) -> Report {
    run_inner(env, manifest_text, checks).await
}

async fn run_inner(env: &dyn EnvReader, manifest_text: &str, apps: Vec<AppCheck>) -> Report {
    let mut checks = Vec::with_capacity(CHECKS.len());

    let config = match Config::from_env(env) {
        Ok(config) => {
            checks.push(Check::pass(
                "config",
                format!("public_url {}", config.public_url.as_str()),
            ));
            config
        }
        Err(err) => {
            checks.push(Check::fail("config", err.to_string()));
            for name in CHECKS.iter().skip(1) {
                checks.push(Check::skipped(name, "config did not parse"));
            }
            let app =
                preflight_app::run(apps, Ground::Skip("the store did not open".to_owned())).await;
            return Report {
                checks,
                app,
                refused: None,
            };
        }
    };

    // Spec 043 B-4a: the gate before anything on the volume is touched.
    // Preflight opens the store and never attaches, so it owns the cell or
    // reports why not; the volume checks are skipped when it cannot.
    let gate = crate::cell_lock::gate(
        &config,
        crate::cell_lock::Entry::Store { may_attach: false },
    );
    let gated = gate.is_ok();
    let refused = match &gate {
        Err(Error::Stale(said)) => Some(said.clone()),
        _ => None,
    };
    checks.push(Check::of(
        "cell",
        gate.as_ref()
            .map(|g| {
                let debris = g.debris().len();
                if debris == 0 {
                    "the cell's locks are held and the layout is current".to_owned()
                } else {
                    format!(
                        "the cell's locks are held and the layout is current; {debris} debris \
                         entr(ies) beside the fence, left in place"
                    )
                }
            })
            .map_err(Clone::clone),
    ));

    if gated {
        checks.push(Check::of("data_dir", data_dir_writable(&config)));
    } else {
        checks.push(Check::skipped("data_dir", "the cell's gate refused"));
    }

    let keys = KeySet::of(&config);
    // `keys_ok` is the key-set presence/mode result the downstream store-open
    // checks gate on; the reported `keys` verdict additionally refuses a
    // classic backup.key (spec 056 B-6), which the store-open path does not
    // depend on.
    let keys_ok = keys.check();
    checks.push(Check::of("keys", keys_verdict(&keys)));

    let restore_ok = crate::refuse_env_restore();
    checks.push(Check::of(
        "restore_env",
        restore_ok
            .as_ref()
            .map(|()| format!("{} is not set", crate::RESTORE_ENV_VAR))
            .map_err(Clone::clone),
    ));

    // The node is opened only when nothing above refused: hiqlite reads the
    // restore variable at start and would apply it, and a key set that does
    // not read cannot open the store anyway.
    let store = match (&keys_ok, &restore_ok) {
        (Err(_), _) => Err(Error::Config(
            "skipped: the key set did not check".to_owned(),
        )),
        (_, Err(_)) => Err(Error::Config(format!(
            "skipped: {} is set",
            crate::RESTORE_ENV_VAR
        ))),
        _ if !gated => Err(Error::Config("skipped: the cell's gate refused".to_owned())),
        (Ok(()), Ok(())) => open_store(&config, env, &keys).await,
    };
    match &store {
        Ok((_, detail)) => checks.push(Check::pass("hiqlite", detail.clone())),
        Err(err) if !gated || keys_ok.is_err() || restore_ok.is_err() => {
            checks.push(Check::skipped("hiqlite", err.message()));
        }
        Err(err) => checks.push(Check::fail("hiqlite", err.to_string())),
    }
    let store = store.ok().map(|(s, _)| s);

    match &store {
        Some(store) => checks.push(Check::pass("engine", store.engine_report().to_string())),
        None => checks.push(Check::skipped("engine", "the store did not open")),
    }

    let mut rauthy_answers = false;
    match keys.admin_token() {
        Ok(token) => {
            let rauthy = RauthyApi::new(rahi_idp::back_channel::base(&config), token)
                .map_err(|err| err.to_string());
            let verdict = match rauthy {
                Ok(api) => api
                    .health()
                    .await
                    .map(|()| format!("answers at {}", api.base())),
                Err(err) => Err(Error::Config(err)),
            };
            rauthy_answers = verdict.is_ok();
            checks.push(Check::of("rauthy", verdict));
        }
        Err(_) => checks.push(Check::skipped("rauthy", "no admin token")),
    }

    // Spec 038 B-6: the bound an operator reasons about during an incident,
    // read back from rauthy rather than repeated from the manifest. The two
    // are the same only until somebody changes one of them, and a lifetime
    // longer than the deny-list's memory is a revoked token that comes back.
    match (
        rauthy_answers.then(|| keys.admin_token().ok()).flatten(),
        Manifest::parse(manifest_text),
    ) {
        (Some(token), Ok(manifest)) => {
            checks.push(Check::of(
                "tokens",
                token_bounds(&config, &manifest, &token).await,
            ));
        }
        (None, _) => checks.push(Check::skipped("tokens", "rauthy did not answer")),
        (_, Err(err)) => checks.push(Check::skipped("tokens", err.message())),
    }

    // Spec 052 FR-002: what the metadata advertises, what the supervisor
    // hands rauthy, and what the rauthy that answers is actually serving,
    // held to one another.
    checks.push(Check {
        name: "registration",
        verdict: registration(
            &config,
            env,
            manifest_text,
            keys_ok.is_ok().then_some(&keys),
            rauthy_answers,
        )
        .await,
    });

    match &store {
        Some(store) => {
            let (ledger, coverage) = verify_ledger(store, &keys, manifest_text).await;
            checks.push(Check::of("ledger", ledger));
            checks.push(Check::of("coverage", coverage));
        }
        None => {
            checks.push(Check::skipped("ledger", "the store did not open"));
            checks.push(Check::skipped("coverage", "the store did not open"));
        }
    }

    // Spec 072 B-6: a bucket backup the ceiling would refuse, told before the
    // nightly job finds out.
    checks.push(match Manifest::parse(manifest_text) {
        Ok(manifest) => Check {
            name: "backup_egress",
            verdict: crate::backup_egress::preflight(&manifest, env),
        },
        Err(err) => Check::skipped("backup_egress", err.message()),
    });

    checks.push(Check::of("disk", free_disk(&config)));

    // Spec 049 B-5, B-6: the cell's checks, after every chassis check and
    // only on a store this verb opened; every task they spawn is joined
    // before the store is shut down below (048 I-2).
    let ground = match (&store, Manifest::parse(manifest_text), env.snapshot()) {
        (None, _, _) => Ground::Skip("the store did not open".to_owned()),
        (Some(_), Err(err), _) => {
            Ground::Skip(format!("the manifest did not parse: {}", err.message()))
        }
        (Some(_), Ok(_), None) => Ground::Refuse(
            "the environment reader given to preflight cannot be shared with app checks".to_owned(),
        ),
        (Some(store), Ok(manifest), Some(env)) => Ground::Ready(Box::new(Ready {
            store: store.handle(),
            manifest,
            env,
        })),
    };
    let app = preflight_app::run(apps, ground).await;

    if let Some(store) = store {
        let _ = store.shutdown().await;
    }
    drop(gate);
    Report {
        checks,
        app,
        refused,
    }
}

/// The token lifetimes rauthy is applying, and the deny-list's memory
/// (spec 038 B-6).
///
/// Every client this cell declares is read back: its own, and each native
/// client. A lifetime above the manifest's is a failure, not a note, because
/// the deny-list's TTL is computed from the manifest's (038 D-7) and a token
/// that outlives its own revocation is the one thing revocation exists to
/// prevent.
async fn token_bounds(config: &Config, manifest: &Manifest, admin_token: &str) -> Result<String> {
    let idp = IdpConfig::derive(config, manifest.app.name.as_str())?;
    let declared = manifest.access_token_lifetime_secs();
    let ttl = rahi_idp::denylist_ttl(std::time::Duration::from_secs(declared)).as_secs();

    let mut said = Vec::new();
    let mut over: Vec<String> = Vec::new();
    let mut ids = vec![manifest.app.name.as_str().to_owned()];
    ids.extend(
        manifest
            .native_clients()
            .iter()
            .map(|client| client.id.clone()),
    );
    for id in ids {
        match rahi_idp::read_lifetime(&idp, admin_token, &id).await {
            Ok(applied) => {
                said.push(format!("{id} {applied}s"));
                if applied > declared {
                    over.push(format!("{id} {applied}s"));
                }
            }
            Err(Error::NotFound(_)) => said.push(format!("{id} not registered yet")),
            Err(err) => return Err(err),
        }
    }
    if !over.is_empty() {
        return Err(Error::Validation(format!(
            "rauthy applies a longer access token lifetime than this manifest declares \
             ({declared}s) to: {}; a token that outlives the deny-list's memory of {ttl}s \
             comes back to life after it is revoked",
            over.join(", ")
        )));
    }
    Ok(format!(
        "lifetimes {} (manifest {declared}s); revocation remembered for {ttl}s",
        said.join(", ")
    ))
}

/// The variable `serve` reads to decide whether identity is mounted
/// (`rahi_cli::serve::ENV_RAUTHY_MODE`, spec 030); under `none` it mounts no
/// identity and publishes no resource metadata, so there is no registration
/// endpoint to hold to anything.
const RAUTHY_MODE_VAR: &str = "RAHI_RAUTHY_MODE";

/// rauthy's version route, relative to the loopback base: unauthenticated,
/// and answered from rauthy's own build constant.
pub const VERSION_PATH: &str = "/auth/v1/version";

/// What a running rauthy says of itself, for the registration check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedRauthy {
    /// The version it reports at [`VERSION_PATH`].
    pub version: String,
    /// The `registration_endpoint` of its discovery document, which rauthy
    /// publishes exactly when dynamic registration is enabled.
    pub registration_endpoint: Option<String>,
}

/// The registration check (spec 052 FR-002).
///
/// Three things have to agree: what the resource metadata advertises (the
/// setting in `env`), what the supervisor hands rauthy
/// ([`crate::rauthy_env::dynamic_clients`]), and what the rauthy that answers
/// is serving. The first two are derived here from the same inputs `serve`
/// and `supervise` read; the third is asked of rauthy, because a rauthy
/// started by an older supervisor, or a standalone one whose Secret predates
/// the setting, is exactly the configuration this check exists to name.
///
/// A setting nobody defined fails whatever else is true. A cell that mounts
/// no identity advertises nothing and passes. The rest is
/// skipped when the key set did not check (`keys` is `None`), because the
/// `keys` check has already said why and the registration token cannot be
/// derived without it, and when rauthy's key file does not read and rauthy
/// does not answer.
async fn registration(
    config: &Config,
    env: &dyn EnvReader,
    manifest_text: &str,
    keys: Option<&KeySet>,
    rauthy_answers: bool,
) -> Verdict {
    let setting = match Registration::from_env(env) {
        Ok(setting) => setting,
        Err(err) => return Verdict::Fail(err.to_string()),
    };
    if env.get(RAUTHY_MODE_VAR).as_deref() == Some("none") {
        return Verdict::Pass(format!(
            "{RAUTHY_MODE_VAR} is none: no identity is mounted, so no resource metadata \
             advertises a registration endpoint"
        ));
    }
    let Some(keys) = keys else {
        return Verdict::Skipped("skipped: the key set did not check".to_owned());
    };
    // rauthy's key file is what the token is derived from and what rauthy
    // itself is started with. A volume without it whose rauthy does not
    // answer runs no rauthy here, as the `tokens` check also concludes; one
    // whose rauthy answers cannot be configured as it should be.
    let secrets = match keys.rauthy_secrets() {
        Ok(secrets) => secrets,
        Err(err) if rauthy_answers => return Verdict::Fail(err.to_string()),
        Err(_) => {
            return Verdict::Skipped(
                "skipped: rauthy's key file did not read and rauthy did not answer".to_owned(),
            );
        }
    };
    let derived = (|| {
        let manifest = Manifest::parse(manifest_text)?;
        let settings = crate::rauthy_env::dynamic_clients(config, env, &manifest, &secrets)?;
        let idp = IdpConfig::derive(config, manifest.app.name.as_str())?;
        let resource = rahi_idp::Resource::derive(&idp)?;
        Ok::<_, Error>((settings, resource))
    })();
    let (settings, resource) = match derived {
        Ok(derived) => derived,
        Err(err) => return Verdict::Fail(err.to_string()),
    };
    // The pinned build first: what the packaged image declares it copied
    // rauthy from, which holds whether or not rauthy is up.
    if setting.is_advertised()
        && let Some(image) = env.get(crate::binding::ENV_RAUTHY_IMAGE)
        && let Some(refused) = pinned_rauthy_refusal(&image)
    {
        return Verdict::Fail(refused);
    }
    let observed = if rauthy_answers {
        match observe_rauthy(config).await {
            Ok(observed) => Some(observed),
            Err(err) => return Verdict::Fail(err.to_string()),
        }
    } else {
        None
    };
    let verdict = registration_verdict(setting, &settings, &resource, observed.as_ref());
    // Spec 062 B-4: a sub-hour interval with registration open is an
    // observation beside a passing check, never a failure, on any origin. The
    // configured interval is the value the supervisor would hand rauthy. The
    // origin counts as public when it is https, the signal the chassis already
    // uses for Secure cookies, which only words how the notice names it (D-4).
    if let Verdict::Pass(detail) = &verdict {
        let interval = settings
            .iter()
            .find(|(name, _)| *name == rahi_idp::registration::RAUTHY_RATE_LIMIT_REG_VAR)
            .map(|(_, value)| value.as_str())
            .unwrap_or_default();
        if let Some(notice) = rahi_idp::registration::sub_hour_open_registration_notice(
            setting,
            interval,
            config.public_url.as_str(),
            config.public_url.is_https(),
        ) {
            return Verdict::Warn(format!("{detail}; {notice}"));
        }
    }
    verdict
}

/// Ask rauthy for its version and whether it serves a registration endpoint.
async fn observe_rauthy(config: &Config) -> Result<ObservedRauthy> {
    let base = rahi_idp::back_channel::base(config);
    let http = rahi_idp::back_channel::builder()?
        .timeout(crate::rauthy_api::HEALTH_TIMEOUT)
        .build()
        .map_err(|err| Error::Config(format!("the loopback client cannot be built: {err}")))?;
    let read = |path: &'static str| {
        let url = format!("{base}{path}");
        let http = http.clone();
        async move {
            let response =
                http.get(&url).send().await.map_err(|err| {
                    Error::Upstream(format!("rauthy is unreachable at {url}: {err}"))
                })?;
            let status = response.status();
            if !status.is_success() {
                return Err(Error::Upstream(format!(
                    "rauthy answered {status} at {url}"
                )));
            }
            response.json::<serde_json::Value>().await.map_err(|err| {
                Error::Upstream(format!("rauthy's answer at {url} is not JSON: {err}"))
            })
        }
    };
    let version = read(VERSION_PATH).await?;
    let discovery = read(rahi_idp::config::DISCOVERY_PATH).await?;
    Ok(ObservedRauthy {
        version: version
            .get("current")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        registration_endpoint: discovery
            .get("registration_endpoint")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    })
}

/// The key-set verdict (030, extended by spec 056 B-6). The key set must be
/// present with the right modes, and then `backup.key` must be a post-quantum
/// age identity. A classic X25519 `backup.key` fails this check by name, the
/// same message the `backup` and `restore` verbs give, so a key set that
/// predates spec 056 is caught at preflight rather than at the first backup
/// or restore. The success detail is unchanged from 030, so the key check
/// stays one check with one report line.
fn keys_verdict(keys: &KeySet) -> Result<String> {
    keys.check()?;
    backup_key_verdict(keys)?;
    Ok(format!(
        "{} files with mode 0600 under {}",
        KeySet::REQUIRED.len(),
        keys.dir().display()
    ))
}

/// Spec 056 B-6: `backup.key` must be a post-quantum age identity. Returns
/// [`KeySet::backup_identity`]'s own by-name refusal for a classic X25519
/// key, folded into [`keys_verdict`] so preflight gains no extra check.
fn backup_key_verdict(keys: &KeySet) -> Result<()> {
    keys.backup_identity().map(|_| ())
}

/// The registration verdict, from the setting, the settings derived for
/// rauthy, this cell's resource, and what rauthy said of itself (`None`
/// when it did not answer).
///
/// Every disagreement is a failure, in either direction: an endpoint that is
/// advertised and not served sends every new client into a `404`, and an
/// endpoint that is served and not advertised is a door nobody decided to
/// open. A rauthy older than [`RAUTHY_ALLOWED_RESOURCES_SINCE`] ignores the
/// allow-list and refuses every `resource` from a client that registered
/// itself; one older than [`RAUTHY_DEFAULT_TOKEN_ALG_SINCE`] signs such a
/// client `EdDSA`, which the resource server refuses (052 D-19). A version
/// that cannot be read is not assumed to be new enough.
#[must_use]
pub fn registration_verdict(
    setting: Registration,
    settings: &[(&'static str, String)],
    resource: &rahi_idp::Resource,
    observed: Option<&ObservedRauthy>,
) -> Verdict {
    let value = |key: &str| {
        settings
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.as_str())
    };
    let mode = setting.as_str();
    let enabled = value(RAUTHY_ENABLE_VAR) == Some("true");
    let endpoint = setting.endpoint(resource.as_str());

    // What the cell would say and what it would hand rauthy.
    match (&endpoint, enabled) {
        (Some(endpoint), false) => {
            return Verdict::Fail(format!(
                "{ENV_REGISTRATION} is {mode}, so the resource metadata advertises {endpoint}, \
                 and the environment rauthy is given does not enable dynamic registration \
                 ({RAUTHY_ENABLE_VAR} is {:?})",
                value(RAUTHY_ENABLE_VAR).unwrap_or("unset")
            ));
        }
        (None, true) => {
            return Verdict::Fail(format!(
                "{ENV_REGISTRATION} is {mode}, so no registration endpoint is advertised, and \
                 the environment rauthy is given enables dynamic registration all the same"
            ));
        }
        _ => {}
    }
    if enabled {
        let allowed: Vec<&str> = value(RAUTHY_ALLOWED_RESOURCES_VAR)
            .map(|list| list.lines().collect())
            .unwrap_or_default();
        if !allowed.iter().copied().eq(resource.forms()) {
            return Verdict::Fail(format!(
                "dynamic registration is enabled and {RAUTHY_ALLOWED_RESOURCES_VAR} is \
                 {allowed:?}, which is not exactly this cell's resource {:?}",
                resource.as_str()
            ));
        }
        if setting.needs_token() != value(RAUTHY_TOKEN_VAR).is_some() {
            return Verdict::Fail(format!(
                "{ENV_REGISTRATION} is {mode} and the registration token is {} the \
                 environment rauthy is given",
                if setting.needs_token() {
                    "absent from"
                } else {
                    "present in"
                }
            ));
        }
    }

    // What the rauthy that answers is doing.
    let Some(observed) = observed else {
        return Verdict::Skipped("skipped: rauthy did not answer".to_owned());
    };
    let serving = observed.registration_endpoint.is_some();
    match (&endpoint, serving) {
        (Some(endpoint), false) => {
            return Verdict::Fail(format!(
                "{ENV_REGISTRATION} is {mode}, so the resource metadata advertises {endpoint}, \
                 and the rauthy that answers is not serving it (its discovery document names no \
                 registration endpoint): it was started with an environment that does not \
                 enable dynamic registration. Restart it under `supervise`, or re-render a \
                 standalone Rauthy's Secret with `first-boot --export`"
            ));
        }
        (None, true) => {
            return Verdict::Fail(format!(
                "{ENV_REGISTRATION} is {mode} and the rauthy that answers still serves dynamic \
                 registration at {}. Restart it under `supervise`, or re-render a standalone \
                 Rauthy's Secret with `first-boot --export`",
                observed
                    .registration_endpoint
                    .as_deref()
                    .unwrap_or_default()
            ));
        }
        _ => {}
    }
    if !enabled {
        return Verdict::Pass(format!(
            "{mode}: no registration endpoint is advertised and rauthy {} serves none",
            observed.version
        ));
    }
    let (major, minor, patch) = RAUTHY_ALLOWED_RESOURCES_SINCE;
    match parse_version(&observed.version) {
        None => Verdict::Fail(format!(
            "dynamic registration is enabled and rauthy reports the version {:?}, which cannot \
             be read, so its support for dynamic_clients.allowed_resources (first in \
             {major}.{minor}.{patch}) cannot be confirmed",
            observed.version
        )),
        Some(version) if version < RAUTHY_ALLOWED_RESOURCES_SINCE => Verdict::Fail(format!(
            "dynamic registration is enabled on rauthy {}, which has no \
             dynamic_clients.allowed_resources (first in {major}.{minor}.{patch}): it refuses \
             every resource a client that registered itself asks for, so no such client can \
             be issued a token for this cell",
            observed.version
        )),
        Some(version) if version < RAUTHY_DEFAULT_TOKEN_ALG_SINCE => Verdict::Fail(
            default_token_alg_refusal(&format!("rauthy {}", observed.version)),
        ),
        Some(_) => Verdict::Pass(format!(
            "{mode}: {} is advertised and served by rauthy {}; a self-registered client may \
             name {:?} and nothing else",
            endpoint.unwrap_or_default(),
            observed.version,
            resource.as_str()
        )),
    }
}

/// Why the rauthy `image` the packaged build pins cannot serve a client
/// that registers itself (spec 052 FR-002, D-19), or `None` when its tag is
/// at least [`RAUTHY_DEFAULT_TOKEN_ALG_SINCE`], which is later than
/// [`RAUTHY_ALLOWED_RESOURCES_SINCE`].
///
/// The version is the image reference's tag (`name:tag@sha256:...`). An
/// image with no tag, or a tag that is not a version, is not assumed new
/// enough.
#[must_use]
pub fn pinned_rauthy_refusal(image: &str) -> Option<String> {
    let (major, minor, patch) = RAUTHY_ALLOWED_RESOURCES_SINCE;
    let name = image.split('@').next().unwrap_or_default();
    let last = name.rsplit('/').next().unwrap_or_default();
    let tag = last.split_once(':').map(|(_, tag)| tag);
    match tag.and_then(parse_version) {
        None => Some(format!(
            "dynamic registration is enabled and the pinned rauthy image {image:?} names no \
             version, so its support for dynamic_clients.allowed_resources (first in \
             {major}.{minor}.{patch}) cannot be confirmed"
        )),
        Some(version) if version < RAUTHY_ALLOWED_RESOURCES_SINCE => Some(format!(
            "dynamic registration is enabled and the pinned rauthy image {image:?} has no \
             dynamic_clients.allowed_resources (first in {major}.{minor}.{patch}): it refuses \
             every resource a client that registered itself asks for"
        )),
        Some(version) if version < RAUTHY_DEFAULT_TOKEN_ALG_SINCE => Some(
            default_token_alg_refusal(&format!("the pinned rauthy image {image:?}")),
        ),
        Some(_) => None,
    }
}

/// Why `which` rauthy cannot sign a client that registered itself the way
/// the resource server verifies (spec 052 B-3, D-19).
fn default_token_alg_refusal(which: &str) -> String {
    let (major, minor, patch) = RAUTHY_DEFAULT_TOKEN_ALG_SINCE;
    format!(
        "dynamic registration is enabled and {which} has no \
         dynamic_clients.default_token_alg (first in {major}.{minor}.{patch}): it signs a \
         client that registered itself and requested no algorithm EdDSA, which the resource \
         server refuses"
    )
}

/// `major.minor.patch` from a version string, ignoring a pre-release or
/// build suffix. `None` when the three numbers are not there.
fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let core = version
        .trim()
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()?;
    let mut parts = core.split('.');
    let triple = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(triple)
}

fn data_dir_writable(config: &Config) -> Result<String> {
    let dir = &config.data_dir;
    if !dir.is_dir() {
        return Err(Error::Io(format!("{} is not a directory", dir.display())));
    }
    let probe = dir.join(format!(".preflight-{}", std::process::id()));
    std::fs::write(&probe, b"")
        .map_err(|err| Error::Io(format!("{} is not writable: {err}", dir.display())))?;
    let _ = std::fs::remove_file(&probe);
    Ok(format!("{} is writable", dir.display()))
}

async fn open_store(
    config: &Config,
    env: &dyn EnvReader,
    keys: &KeySet,
) -> Result<(Store, String)> {
    let lock = crate::app_lock_file(config);
    if lock.exists() {
        return Err(Error::Conflict(format!(
            "{} exists: the node is running, or did not shut down cleanly",
            lock.display()
        )));
    }
    let secrets = keys.store_secrets()?;
    let cfg = crate::store_config(config, env, secrets)?;
    let store = Store::open(&cfg).await?;
    // Spec 048 B-5: a failure after the node started stops it first, or the
    // check that reported it would leave the marker that fails the next.
    if let Err(unhealthy) = store.health().await {
        let _ = store.shutdown().await;
        return Err(unhealthy);
    }
    let role = if store.is_leader().await {
        "leader"
    } else {
        "follower"
    };
    let detail = format!(
        "node {} of {} opened at {} and is {role}",
        cfg.node_id,
        cfg.nodes.len().max(1),
        cfg.api_addr
    );
    Ok((store, detail))
}

/// The chain, and what this binary can prove about the ids in it
/// (spec 030 B-3, spec 042 B-10).
///
/// Two verdicts because there are two questions, and spec 042 D-8 keeps them
/// apart deliberately: whether the chain verifies, and whether its lifetime
/// identity index accounts for every record in it. The first is damage and
/// the second is a missing upgrade step, and an operator told the wrong one
/// chases the wrong thing.
///
/// This never constructs a repair handle: `preflight` is not one of the
/// three verbs spec 042 B-15 gives one to. It opens the chain the ordinary
/// way, and reads B-10's refusal for what it is. Since that refusal is
/// raised only after verification has already passed, an `Error::Stale` here
/// is itself the evidence that the chain verified.
async fn verify_ledger(
    store: &Store,
    keys: &KeySet,
    manifest_text: &str,
) -> (Result<String>, Result<String>) {
    match verify_ledger_inner(store, keys, manifest_text).await {
        Ok(pair) => pair,
        Err(Error::Stale(said)) => (
            Ok("verified at resident depth; the chain opened as far as verification".to_owned()),
            Err(Error::Stale(said)),
        ),
        Err(err) => (
            Err(err.clone()),
            Err(Error::Validation(format!(
                "not established: the chain did not open ({})",
                err.message()
            ))),
        ),
    }
}

async fn verify_ledger_inner(
    store: &Store,
    keys: &KeySet,
    manifest_text: &str,
) -> Result<(Result<String>, Result<String>)> {
    let signer = keys.ledger_signer()?;
    let manifest = Manifest::parse(manifest_text)?;
    let hash = manifest.hash()?;
    #[derive(serde::Deserialize)]
    struct Name {
        name: String,
    }
    // A leader-side read fault inside this statement comes back as no rows
    // (spec 016 D-2 records the quirk), which reads as "no chain yet". The
    // probe is a fixed lookup against sqlite_master, and serve's own open
    // verifies the chain for real; preflight reports, it does not gate.
    let tables: Vec<Name> = store
        .query_consistent(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'kernel_decisions'",
            Vec::new(),
        )
        .await?;
    if !tables.iter().any(|t| t.name == "kernel_decisions") {
        return Ok((
            Ok("no chain yet; serve writes genesis".to_owned()),
            Ok("no chain yet; a chain with no history has nothing to account for".to_owned()),
        ));
    }
    #[derive(serde::Deserialize)]
    struct Id {
        id: String,
    }
    let rows: Vec<Id> = store
        .query_consistent("SELECT id FROM kernel_decisions LIMIT 1", Vec::new())
        .await?;
    if rows.iter().all(|r| r.id.is_empty()) {
        return Ok((
            Ok("chain table is empty; serve writes genesis".to_owned()),
            Ok(
                "chain table is empty; a chain with no history has nothing to account for"
                    .to_owned(),
            ),
        ));
    }
    let ledger = Ledger::open(store.handle(), signer, hash).await?;
    let count = ledger.count().await?;
    let segments = ledger.segment_count().await?;
    // Spec 042 B-7: `preflight` is one of the two commands that pay for the
    // lifetime aggregates, because an operator asked for the number.
    let coverage = ledger.coverage().await?;
    let totals = ledger.identity_totals().await?;
    let said = format!(
        "{} uncovered segment(s), {} unstamped resident record(s), {} identity row(s), {} \
         collision(s)",
        coverage.uncovered().len(),
        coverage.unstamped_resident(),
        totals.identity_rows,
        totals.collisions
    );
    // A recorded collision does not make coverage incomplete and does not
    // stop `serve` (spec 042 B-12, D-4), so it is reported rather than
    // failed on: the containment is per affected id.
    let coverage = if coverage.is_complete() {
        Ok(said)
    } else {
        Err(Error::Stale(format!("{said}: {}", coverage.why())))
    };
    Ok((
        Ok(format!(
            "verified at resident depth: {count} resident record(s), {segments} sealed segment(s)"
        )),
        coverage,
    ))
}

fn free_disk(config: &Config) -> Result<String> {
    let free = fs4::available_space(&config.data_dir).map_err(|err| {
        Error::Io(format!(
            "free space of {} unknown: {err}",
            config.data_dir.display()
        ))
    })?;
    if free < MIN_FREE_BYTES {
        return Err(Error::Io(format!(
            "{} bytes free under {}, below the {} byte floor",
            free,
            config.data_dir.display(),
            MIN_FREE_BYTES
        )));
    }
    Ok(format!(
        "{free} bytes free under {}",
        config.data_dir.display()
    ))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const ORIGIN: &str = "https://cell.example.com";

    fn resource() -> rahi_idp::Resource {
        let config = Config::from_env(&BTreeMap::from([("RAHI_PUBLIC_URL", ORIGIN)]))
            .expect("the fixture environment is well formed");
        let idp = IdpConfig::derive(&config, "ops-fixture").expect("the identity derives");
        rahi_idp::Resource::derive(&idp).expect("the resource derives")
    }

    /// What the supervisor derives for `setting`.
    fn derived(setting: Registration) -> Vec<(&'static str, String)> {
        let settings =
            rahi_idp::registration::DynamicClients::new(&resource(), ["notes:write"], 600)
                .expect("the settings build");
        let mut pairs = setting.rauthy_env(&settings);
        if setting.needs_token() {
            pairs.push((RAUTHY_TOKEN_VAR, "a-registration-token".to_owned()));
        }
        pairs
    }

    fn rauthy(version: &str, serving: bool) -> ObservedRauthy {
        ObservedRauthy {
            version: version.to_owned(),
            registration_endpoint: serving.then(|| format!("{ORIGIN}/auth/v1/clients_dyn")),
        }
    }

    fn failure(verdict: &Verdict) -> &str {
        match verdict {
            Verdict::Fail(why) => why,
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    /// FR-002, first clause: registration is advertised and the environment
    /// rauthy is given does not enable it.
    #[test]
    fn an_advertised_endpoint_the_environment_does_not_enable_fails() {
        for setting in [Registration::Token, Registration::Open] {
            let verdict = registration_verdict(
                setting,
                &derived(Registration::Off),
                &resource(),
                Some(&rauthy("0.38.2", false)),
            );
            let why = failure(&verdict);
            assert!(why.contains("advertises"), "{why}");
            assert!(
                why.contains("does not enable dynamic registration"),
                "{why}"
            );
            // The same, said without rauthy answering: it is a fact about
            // the configuration, not about a process.
            let unanswered =
                registration_verdict(setting, &derived(Registration::Off), &resource(), None);
            assert!(matches!(unanswered, Verdict::Fail(_)), "{unanswered:?}");
        }
    }

    /// FR-002, first clause, as a running rauthy shows it: the environment
    /// derives correctly and the rauthy that answers was started without it.
    #[test]
    fn an_advertised_endpoint_rauthy_is_not_serving_fails() {
        for setting in [Registration::Token, Registration::Open] {
            let verdict = registration_verdict(
                setting,
                &derived(setting),
                &resource(),
                Some(&rauthy("0.38.2", false)),
            );
            let why = failure(&verdict);
            assert!(why.contains("is not serving it"), "{why}");
            assert!(why.contains("/auth/v1/clients_dyn"), "{why}");
        }
    }

    /// FR-002, second clause: registration enabled on a rauthy that has no
    /// `dynamic_clients.allowed_resources`.
    #[test]
    fn registration_on_a_rauthy_without_the_allow_list_fails() {
        for version in ["0.36.2", "0.36.2-patched.3", "0.36.99", "v0.1.0"] {
            let verdict = registration_verdict(
                Registration::Open,
                &derived(Registration::Open),
                &resource(),
                Some(&rauthy(version, true)),
            );
            let why = failure(&verdict);
            assert!(
                why.contains("has no dynamic_clients.allowed_resources"),
                "{why}"
            );
            assert!(why.contains(version), "{why}");
        }
        for unreadable in ["", "latest", "0.38", "0.38.2.1", "x.y.z"] {
            let verdict = registration_verdict(
                Registration::Open,
                &derived(Registration::Open),
                &resource(),
                Some(&rauthy(unreadable, true)),
            );
            assert!(
                failure(&verdict).contains("cannot be read"),
                "a version nobody can read is not assumed new enough: {unreadable:?}"
            );
        }
    }

    /// 052 D-19: a rauthy with the allow-list and without
    /// `dynamic_clients.default_token_alg` would issue a standards-only
    /// client an `EdDSA` token the resource server refuses.
    #[test]
    fn registration_on_a_rauthy_without_the_default_token_alg_fails() {
        for version in ["0.37.0", "0.38.2", "0.38.3", "0.38.3-20261210"] {
            for setting in [Registration::Token, Registration::Open] {
                let verdict = registration_verdict(
                    setting,
                    &derived(setting),
                    &resource(),
                    Some(&rauthy(version, true)),
                );
                let why = failure(&verdict);
                assert!(
                    why.contains("has no dynamic_clients.default_token_alg (first in 0.38.4)"),
                    "{why}"
                );
                assert!(why.contains(version), "{why}");
            }
        }
    }

    #[test]
    fn a_rauthy_with_the_allow_list_serving_what_is_advertised_passes() {
        for version in ["0.38.4", "0.38.4-20261215", "0.39.0", "1.0.0"] {
            for setting in [Registration::Token, Registration::Open] {
                let verdict = registration_verdict(
                    setting,
                    &derived(setting),
                    &resource(),
                    Some(&rauthy(version, true)),
                );
                assert!(
                    matches!(verdict, Verdict::Pass(_)),
                    "{version}: {verdict:?}"
                );
            }
        }
    }

    /// The other direction is a failure too: an endpoint nobody advertised
    /// is a door nobody decided to open.
    #[test]
    fn off_fails_while_rauthy_still_serves_registration() {
        let serving = registration_verdict(
            Registration::Off,
            &derived(Registration::Off),
            &resource(),
            Some(&rauthy("0.38.2", true)),
        );
        assert!(failure(&serving).contains("still serves dynamic registration"));
        let enabled_anyway = registration_verdict(
            Registration::Off,
            &derived(Registration::Open),
            &resource(),
            Some(&rauthy("0.38.2", false)),
        );
        assert!(failure(&enabled_anyway).contains("enables dynamic registration all the same"));
        let quiet = registration_verdict(
            Registration::Off,
            &derived(Registration::Off),
            &resource(),
            Some(&rauthy("0.36.2", false)),
        );
        assert!(
            matches!(quiet, Verdict::Pass(_)),
            "off asks nothing of rauthy's version: {quiet:?}"
        );
    }

    /// An allow-list that is not exactly this cell's resource, or a token
    /// where the setting does not want one, is refused before rauthy is
    /// asked anything.
    #[test]
    fn a_widened_environment_fails() {
        let mut second = derived(Registration::Open);
        for (name, value) in &mut second {
            if *name == RAUTHY_ALLOWED_RESOURCES_VAR {
                value.push_str("\nhttps://elsewhere.example.com");
            }
        }
        let verdict = registration_verdict(Registration::Open, &second, &resource(), None);
        assert!(failure(&verdict).contains("not exactly this cell's resource"));

        // Spec 052 D-4: the origin and the origin plus `/` are the whole
        // list. One of them alone, or a form with a path, is not it.
        for list in [
            resource().as_str().to_owned(),
            format!("{}/", resource().as_str()),
            format!("{0}\n{0}/mcp", resource().as_str()),
        ] {
            let other: Vec<(&'static str, String)> = derived(Registration::Open)
                .into_iter()
                .map(|(name, value)| {
                    if name == RAUTHY_ALLOWED_RESOURCES_VAR {
                        (name, list.clone())
                    } else {
                        (name, value)
                    }
                })
                .collect();
            let verdict = registration_verdict(Registration::Open, &other, &resource(), None);
            assert!(
                failure(&verdict).contains("not exactly this cell's resource"),
                "{list:?}"
            );
        }

        let tokenless: Vec<(&'static str, String)> = derived(Registration::Token)
            .into_iter()
            .filter(|(name, _)| *name != RAUTHY_TOKEN_VAR)
            .collect();
        let verdict = registration_verdict(Registration::Token, &tokenless, &resource(), None);
        assert!(failure(&verdict).contains("the registration token is absent"));
    }

    #[test]
    fn a_rauthy_that_does_not_answer_skips_what_only_it_can_say() {
        let verdict = registration_verdict(
            Registration::Token,
            &derived(Registration::Token),
            &resource(),
            None,
        );
        assert_eq!(
            verdict,
            Verdict::Skipped("skipped: rauthy did not answer".to_owned())
        );
    }

    /// FR-002, "read from the pinned version": the image the packaged build
    /// declares, by its tag, is held to the release that carries both the
    /// allow-list (0.37.0) and the default token algorithm (0.38.4, D-19).
    #[test]
    fn the_pinned_image_is_held_to_the_default_token_alg_release() {
        for new_enough in [
            "ghcr.io/sebadob/rauthy:0.38.4@sha256:59681c630b6665947a28561fd25267741c6163663eb5ec7acd048bb2846fe51c",
            "ghcr.io/sebadob/rauthy:0.38.4",
            "localhost:5000/rauthy:1.0.0-20270101",
        ] {
            assert_eq!(pinned_rauthy_refusal(new_enough), None, "{new_enough}");
        }
        for (old, saying) in [
            (
                "ghcr.io/bartekus/rauthy-patched:0.36.2-patched.3@sha256:00",
                "has no dynamic_clients.allowed_resources",
            ),
            (
                "ghcr.io/sebadob/rauthy:0.38.2@sha256:a26b74e0df2d2f0c831f4c2e206dfc60071fec73deeff1e66d8759569e87d62d",
                "has no dynamic_clients.default_token_alg",
            ),
            (
                "ghcr.io/sebadob/rauthy:0.37.0",
                "has no dynamic_clients.default_token_alg",
            ),
            ("ghcr.io/sebadob/rauthy@sha256:00", "names no version"),
            ("localhost:5000/rauthy", "names no version"),
            ("ghcr.io/sebadob/rauthy:latest", "names no version"),
        ] {
            let why = pinned_rauthy_refusal(old).expect("refused");
            assert!(why.contains(saying), "{old}: {why}");
        }
    }

    #[test]
    fn versions_are_read_as_three_numbers() {
        assert_eq!(parse_version("0.38.2"), Some((0, 38, 2)));
        assert_eq!(parse_version("v0.37.0"), Some((0, 37, 0)));
        assert_eq!(parse_version("0.36.2-patched.3"), Some((0, 36, 2)));
        assert_eq!(parse_version("1.2.3+build.7"), Some((1, 2, 3)));
        for bad in ["", "0.38", "0.38.2.1", "a.b.c", "0.38.x"] {
            assert_eq!(parse_version(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn preflight_passes_the_backup_key_check_on_a_post_quantum_key() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let keys = KeySet::at(dir.path());
        keys.write(
            crate::BACKUP_KEY_FILE,
            crate::generate_backup_identity().as_bytes(),
        )
        .expect("the key writes");
        backup_key_verdict(&keys).expect("a post-quantum backup.key passes preflight");
    }

    #[test]
    fn preflight_fails_the_backup_key_check_on_a_classic_x25519_key() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let keys = KeySet::at(dir.path());
        // The prefix is what the refusal keys on (spec 056 FR-002), so a
        // stand-in with the classic prefix is enough and avoids a real
        // secret in the tree.
        keys.write(
            crate::BACKUP_KEY_FILE,
            b"AGE-SECRET-KEY-1-NOT-A-REAL-KEY-ONLY-THE-PREFIX-MATTERS",
        )
        .expect("the key writes");
        match backup_key_verdict(&keys) {
            Err(Error::Config(message)) => assert!(
                message.contains(crate::CLASSIC_KEY_REFUSED),
                "preflight gives the same by-name refusal the verbs give: {message}"
            ),
            other => {
                panic!("a classic backup.key is a Config refusal at preflight, not: {other:?}")
            }
        }
    }
}
