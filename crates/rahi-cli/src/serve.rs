//! Boot, in the one order every cell boots in (B-2), and the listener.
//!
//! The sequence is fixed: config, the key set, the store, the schema check,
//! the chain (fatal on integrity), the kernel with the manifest's hash,
//! observability, identity, the edge, the listener. Every verb that needs a
//! booted cell shares the front of this sequence through [`Booted`], so a
//! backup and a serve agree about which store and which manifest they mean.

use std::future::{Future, IntoFuture as _};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::HeaderMap;
use rahi_edge::obs::DECISION_TARGET;
use rahi_edge::{
    AppState, Edge, Route, RouteClass, StreamHub, StreamIdentityResolver, StreamOptions,
};
use rahi_idp::{
    AUTH_PREFIX, Discovery, IdpConfig, Jwks, Proxy, Resource, SessionKey, Sessions, proxy_router,
    resource_router, session_router, with_sessions,
};
use rahi_kernel::{Kernel, KernelOptions, Manifest};
use rahi_ledger::{FsArchive, Hash, Ledger};
use rahi_ops::KeySet;
use rahi_ops::cell_lock::{Entry, Gate};
use rahi_ops::stop::{Observed, Reason};
use rahi_store::Store;
use rahi_types::{Config, EnvReader, Error, Result};

use crate::cell::{Cell, OPERATOR_PREFIX};
use crate::service::{self, Cancel, Ended};

/// The address `serve` listens on.
pub const ENV_LISTEN_ADDR: &str = "RAHI_LISTEN_ADDR";

/// The default listen address: every interface, the port spec 031 exposes.
pub const DEFAULT_LISTEN_ADDR: &str = "0.0.0.0:8443";

/// Whether rauthy is expected: `required` (the default) mounts identity and
/// refuses to serve without discovery; `none` serves without identity, the
/// mode spec 033's harness boots when no rauthy is available.
pub const ENV_RAUTHY_MODE: &str = "RAHI_RAUTHY_MODE";

/// Where sealed ledger segments are archived on disk, for `ledger verify
/// --full` (spec 014 B-3's filesystem archive).
pub const ENV_LEDGER_ARCHIVE_DIR: &str = "RAHI_LEDGER_ARCHIVE_DIR";

/// The default ledger archive, relative to the data directory.
pub const DEFAULT_LEDGER_ARCHIVE_DIR: &str = "ledger-archive";

/// The session prefix identity mounts under (spec 022).
pub const SESSION_PREFIX: &str = rahi_idp::session::SESSION_PREFIX;

/// Open streams one identity may hold (spec 026 B-5); the default is four.
pub const ENV_MAX_CONCURRENT_STREAMS: &str = "RAHI_MAX_CONCURRENT_STREAMS";

/// Seconds a shutdown waits for open streams to close (spec 026 B-7); the
/// default is ten.
pub const ENV_STREAM_DRAIN_TIMEOUT: &str = "RAHI_STREAM_DRAIN_TIMEOUT_SECS";

/// Where the static slot serves from, when the deployment names it
/// (spec 039 B-5). It wins over the cell's own `static_dir()`, which names a
/// path in the source tree that an image does not carry.
pub const ENV_STATIC_DIR: &str = "RAHI_STATIC_DIR";

/// The directory the static slot serves, or `None` when neither the
/// environment nor the cell names one (spec 039 B-5).
///
/// A named directory that does not exist is a startup error rather than a
/// slot that answers `404` for every page: the cell was deployed with a page
/// it cannot serve, and the operator finds that out at boot instead of from
/// the first visitor.
///
/// # Errors
///
/// [`Error::Config`] naming the directory and who named it.
pub fn static_dir<C: Cell>(env: &dyn EnvReader) -> Result<Option<PathBuf>> {
    let (dir, named_by) = match env.get(ENV_STATIC_DIR) {
        Some(raw) if !raw.trim().is_empty() => (PathBuf::from(raw.trim()), ENV_STATIC_DIR),
        _ => match C::static_dir() {
            Some(dir) => (dir, "the cell's static_dir()"),
            None => return Ok(None),
        },
    };
    if !dir.is_dir() {
        return Err(Error::Config(format!(
            "{named_by} names the static directory {}, which does not exist; the static slot \
             would answer 404 for every page it was deployed to serve",
            dir.display()
        )));
    }
    Ok(Some(dir))
}

/// Seconds a stop gives the kernel's denial queue to drain before it shuts
/// the store (spec 035 B-1); the default is [`DEFAULT_DENIAL_DRAIN_TIMEOUT`].
pub const ENV_DENIAL_DRAIN_TIMEOUT: &str = "RAHI_DENIAL_DRAIN_TIMEOUT_SECS";

/// The denial drain bound when the environment names none (spec 035 D-1).
pub const DEFAULT_DENIAL_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Read [`ENV_DENIAL_DRAIN_TIMEOUT`].
///
/// # Errors
///
/// [`Error::Config`] when the value is not a number of seconds.
pub fn denial_drain_timeout(env: &dyn EnvReader) -> Result<Duration> {
    let Some(raw) = env.get(ENV_DENIAL_DRAIN_TIMEOUT) else {
        return Ok(DEFAULT_DENIAL_DRAIN_TIMEOUT);
    };
    raw.parse::<u64>().map(Duration::from_secs).map_err(|_| {
        Error::Config(format!(
            "{ENV_DENIAL_DRAIN_TIMEOUT} {raw:?} is not a number of seconds"
        ))
    })
}

/// The stream options the environment describes (spec 026).
///
/// # Errors
///
/// [`Error::Config`] when a value is not a number.
pub fn stream_options(env: &dyn EnvReader) -> Result<StreamOptions> {
    let mut options = StreamOptions::default();
    if let Some(raw) = env.get(ENV_MAX_CONCURRENT_STREAMS) {
        options.max_concurrent_streams = raw.parse().map_err(|_| {
            Error::Config(format!(
                "{ENV_MAX_CONCURRENT_STREAMS} {raw:?} is not a count"
            ))
        })?;
    }
    if let Some(raw) = env.get(ENV_STREAM_DRAIN_TIMEOUT) {
        let secs: u64 = raw.parse().map_err(|_| {
            Error::Config(format!(
                "{ENV_STREAM_DRAIN_TIMEOUT} {raw:?} is not a number of seconds"
            ))
        })?;
        options.drain_timeout = std::time::Duration::from_secs(secs);
    }
    Ok(options)
}

/// The identity a stream counts against (spec 026 B-5): the bearer
/// credential's `(client_id, sub)` pair when spec 025's layer left one on
/// the request, else nothing, so the edge falls back to the principal and
/// then the client address.
fn stream_identity() -> StreamIdentityResolver {
    std::sync::Arc::new(|request: &axum::extract::Request| {
        request
            .extensions()
            .get::<rahi_idp::Bearer>()
            .map(rahi_idp::Bearer::identity)
    })
}

/// How rauthy is treated at boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RauthyMode {
    /// Identity is mounted and discovery must succeed.
    Required,
    /// No identity is mounted.
    None,
    /// Rauthy is its own workload, reached only through the internal
    /// Service over TLS (spec 044 B-1, B-2): `serve` starts without it,
    /// composes identity in the background, and is unready, never dead,
    /// while it is away (B-4 to B-6).
    Remote,
}

impl RauthyMode {
    /// Read [`ENV_RAUTHY_MODE`].
    ///
    /// # Errors
    ///
    /// [`Error::Config`] on a value that is neither `required` nor `none`.
    pub fn from_env(env: &dyn EnvReader) -> Result<Self> {
        match env.get(ENV_RAUTHY_MODE).as_deref() {
            None | Some("") | Some("required") => Ok(Self::Required),
            Some("none") => Ok(Self::None),
            Some("remote") => Ok(Self::Remote),
            Some(other) => Err(Error::Config(format!(
                "{ENV_RAUTHY_MODE} must be required, remote or none, not {other:?}"
            ))),
        }
    }
}

/// The front of the boot sequence, shared by every verb that opens the
/// store.
pub struct Booted {
    /// The configuration tree.
    pub config: Config,
    /// The key set.
    pub keys: KeySet,
    /// The app node.
    pub store: Store,
    /// The cell's manifest, parsed.
    pub manifest: Manifest,
    /// Its hash: the chain's genesis parent.
    pub hash: Hash,
    /// Spec 043 B-4a's gate: the locks this process holds while the store is
    /// open. `None` inside `supervise`, whose own gate outlives this value.
    gate: Option<Gate>,
}

impl Booted {
    /// Config, keys, store, manifest: everything before the chain.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when the environment, the keys, or the manifest are
    /// wrong, or when [`rahi_ops::RESTORE_ENV_VAR`] is set; a store failure
    /// as itself.
    pub async fn open<C: Cell>(env: &dyn EnvReader) -> Result<Self> {
        Self::boot::<C>(env, Entry::Store { may_attach: false }).await
    }

    /// As [`Self::open`], for `serve` alone (spec 043 B-4a): the cell
    /// exclusively and the layout shared for the process's life, at
    /// `floored`, `rauthy-done`, `done` or no transition.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    pub async fn open_serve<C: Cell>(env: &dyn EnvReader) -> Result<Self> {
        Self::boot::<C>(env, Entry::Serve).await
    }

    /// As [`Self::open`], under a gate this process already holds: the
    /// in-process `serve` of `supervise` uses the supervisor's ownership.
    ///
    /// # Errors
    ///
    /// As [`Self::open`].
    pub async fn open_owned<C: Cell>(env: &dyn EnvReader, gate: &Gate) -> Result<Self> {
        if !gate.owns_cell() {
            return Err(Error::Conflict(
                "the supervisor's gate does not own the cell".to_owned(),
            ));
        }
        Self::boot_inner::<C>(env, None).await
    }

    /// As [`Self::open`], for a verb that may run beside a running cluster
    /// (spec 032 B-5 and B-6). With [`rahi_ops::ENV_STORE_CLIENT`] set, the
    /// process is a pure client of the peers in [`rahi_ops::ENV_HIQ_NODES`]
    /// and starts no node: the migration Job. When this data directory's
    /// node is already running in another process (its lock file exists),
    /// it attaches to that node instead of starting a second one: `rahi
    /// backup` inside a replica whose `serve` holds the node. Otherwise it
    /// opens the node as [`Self::open`] does.
    ///
    /// # Errors
    ///
    /// As [`Self::open`]; [`Error::Upstream`] when the running node does
    /// not answer.
    pub async fn open_or_attach<C: Cell>(env: &dyn EnvReader) -> Result<Self> {
        Self::boot::<C>(env, Entry::Store { may_attach: true }).await
    }

    async fn boot<C: Cell>(env: &dyn EnvReader, entry: Entry) -> Result<Self> {
        let config = Config::from_env(env)?;
        // Spec 043 B-4a: the gate before the volume is read, written or
        // opened. It decides attaching too: another process holding the
        // cell's lock is the running node.
        let gate = rahi_ops::cell_lock::gate(&config, entry)?;
        Self::boot_inner::<C>(env, Some(gate)).await
    }

    async fn boot_inner<C: Cell>(env: &dyn EnvReader, gate: Option<Gate>) -> Result<Self> {
        let config = Config::from_env(env)?;
        rahi_ops::refuse_env_restore()?;
        let keys = KeySet::of(&config);
        keys.check()?;
        let manifest = Manifest::parse(C::manifest())?;
        let hash = manifest.hash()?;
        let store_cfg = rahi_ops::store_config(&config, env, keys.store_secrets()?)?;
        let attached = gate.as_ref().is_some_and(|g| !g.owns_cell());
        let may_attach = gate
            .as_ref()
            .is_some_and(|g| g.entry() == Entry::Store { may_attach: true });
        let store = if may_attach && rahi_ops::store_client_requested(env) {
            Store::connect(&store_cfg).await?
        } else if attached {
            Store::attach(&store_cfg).await?
        } else {
            let store = Store::open(&store_cfg).await?;
            // Spec 043 B-6c: the floor a restore owes is raised on the open
            // that owns the node, before anything serves.
            match rahi_ops::restore::raise_pending_floor(&config, &store.handle()).await {
                Ok(_) => store,
                Err(err) => {
                    let _ = store.shutdown().await;
                    return Err(err);
                }
            }
        };
        Ok(Self {
            config,
            keys,
            store,
            manifest,
            hash,
            gate,
        })
    }

    /// The gate this value holds, when it took its own.
    #[must_use]
    pub fn gate(&self) -> Option<&Gate> {
        self.gate.as_ref()
    }

    /// Open the chain and verify it at resident depth (spec 013 B-6).
    ///
    /// # Errors
    ///
    /// [`Error::Integrity`] when the chain does not verify; the caller lets
    /// it end the process.
    pub async fn ledger(&self) -> Result<Ledger> {
        Ledger::open(
            self.store.handle(),
            self.keys.ledger_signer()?,
            self.hash.clone(),
        )
        .await
    }

    /// The filesystem archive sealed segments are kept in.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the directory cannot be created.
    pub fn ledger_archive(&self, env: &dyn EnvReader) -> Result<FsArchive> {
        let dir = env.get(ENV_LEDGER_ARCHIVE_DIR).map_or_else(
            || self.config.data_dir.join(DEFAULT_LEDGER_ARCHIVE_DIR),
            PathBuf::from,
        );
        FsArchive::open(dir)
    }

    /// Shut the node down, answering the store's shutdown result (spec 043
    /// FR-009): `Error::Upstream` with hiqlite's timeout when its wait
    /// elapsed ([`rahi_store::is_timeout`]).
    ///
    /// # Errors
    ///
    /// The store's shutdown error.
    pub async fn shutdown(&self) -> Result<()> {
        self.store.shutdown().await
    }
}

/// Read [`ENV_LISTEN_ADDR`].
///
/// # Errors
///
/// [`Error::Config`] when the value is not a socket address.
pub fn listen_addr(env: &dyn EnvReader) -> Result<SocketAddr> {
    let raw = env
        .get(ENV_LISTEN_ADDR)
        .unwrap_or_else(|| DEFAULT_LISTEN_ADDR.to_owned());
    raw.parse()
        .map_err(|_| Error::Config(format!("{ENV_LISTEN_ADDR} {raw:?} is not host:port")))
}

/// A composed cell: the router `serve` listens with, and the kernel whose
/// denial queue a stop drains before the store goes away (spec 035 B-1).
pub struct Composed {
    /// The cell's router, identity layer included.
    pub router: Router,
    /// The kernel every route of the router adjudicates through.
    pub kernel: Kernel,
    /// The flag the stop sets first, which turns `/readyz` to 503
    /// `stopping` for spec 043 B-9's readiness window.
    pub stopping: rahi_edge::probes::Stopping,
    /// The state every route received, which `serve` hands to the cell's
    /// managed services (spec 047 B-3).
    pub state: AppState,
    /// A remote cell's background identity composition (spec 044 B-5),
    /// aborted when the cell stops before it finished.
    pub identity_task: Option<tokio::task::AbortHandle>,
}

/// Compose the cell's router over a booted cell (B-2, without the listener).
///
/// # Errors
///
/// As [`compose_parts`].
pub async fn compose<C: Cell>(
    booted: &Booted,
    env: &dyn EnvReader,
    streams: &StreamHub,
) -> Result<Router> {
    compose_parts::<C>(booted, env, streams)
        .await
        .map(|composed| composed.router)
}

/// [`compose`], keeping the kernel it booted.
///
/// The kernel names this replica's node in every decision id
/// (spec 035 B-6), read from the store configuration the node was opened
/// with.
///
/// # Errors
///
/// [`Error::Stale`] when the store is behind the cell's migrations;
/// [`Error::Integrity`] when the chain does not verify; [`Error::Config`]
/// when identity cannot be derived or a route is unclassified;
/// [`Error::Upstream`] when rauthy is required and does not answer.
pub async fn compose_parts<C: Cell>(
    booted: &Booted,
    env: &dyn EnvReader,
    streams: &StreamHub,
) -> Result<Composed> {
    rahi_ops::migrate::check_current_sets(&booted.store, C::migrations(), &C::migration_sets())
        .await?;
    // Spec 075 B-2: the same question, asked from here on inside every write
    // the cell can make: through its state, and through a governed lease,
    // which the kernel performs. The chassis's own parts keep the plain
    // handle (B-6).
    let serving = booted
        .store
        .handle()
        .guarded(rahi_ops::migrate::running_guard(
            C::migrations(),
            &C::migration_sets(),
        ));
    let ledger = booted.ledger().await?;
    // Spec 041 B-8: the epoch this process boots under, read once after the
    // chain opened and before anything listens.
    let epoch = rahi_ops::binding::EpochFacts {
        chain: ledger.genesis_record_hash().await?,
        tail: ledger.current_epoch().await?,
    };
    let obs = rahi_edge::ObsOptions::from_env(&booted.config, env)?
        .with_service_name(booted.manifest.app.name.as_str());
    // Spec 040 B-2, B-6: the binding document, once, after the ledger opened
    // and before anything listens. Its absences' detail goes to the boot log
    // and never into the document; its present values go on the resource.
    // Spec 041 B-9 has it assembled before the kernel boots, because every
    // decision names the instance it mints.
    let binding = rahi_ops::binding::assemble(&rahi_ops::binding::Inputs {
        env,
        app_revision: C::app_revision(),
        cell: Some(rahi_ops::binding::CellFacts {
            node: booted.store.config().node_id,
            manifest_hash: booted.hash.to_string(),
            app_name: booted.manifest.app.name.as_str().to_owned(),
            app_org: booted.manifest.app.org.as_str().to_owned(),
            contract_version: booted.manifest.contract.version.clone(),
            store: rahi_ops::binding::store_facts(&booted.store.handle()).await?,
            epoch: Some(epoch.clone()),
        }),
        observation: rahi_ops::binding::Observation {
            export: Some(obs.otlp_endpoint.is_some()),
            ring_capacity: obs.ring_capacity,
            queue_capacity: rahi_kernel::DEFAULT_QUEUE_CAPACITY,
            loss_counters: loss_counters(),
        },
    })?;
    for line in binding.log() {
        eprintln!("{line}");
    }
    let kernel = Kernel::boot_with(
        booted.manifest.clone(),
        serving.clone(),
        ledger.clone(),
        KernelOptions {
            node_id: booted.store.config().node_id,
            binding: binding
                .instance_id()
                .map(|instance| rahi_kernel::DecisionBinding {
                    epoch: epoch.tail.hash.clone(),
                    epoch_number: epoch.tail.number,
                    instance: instance.to_owned(),
                }),
            ..KernelOptions::default()
        },
    )
    .await?;
    let resource = rahi_edge::binding::resource_attributes(binding.document());
    let metrics = rahi_edge::obs::init_with(obs, &resource)?.metrics();
    metrics.set_build_info(binding.rahi_version(), &booted.manifest.contract.version);
    // Spec 041 B-10: the booted epoch's number and the kinds that differ.
    let differs = binding
        .epoch_match()
        .map(rahi_ops::binding::EpochMatch::differs)
        .unwrap_or_default();
    metrics.set_binding(epoch.tail.number, &rahi_ops::binding::MATCH_KINDS, &differs);

    let mut state = AppState::new(
        kernel.clone(),
        serving.clone(),
        ledger,
        booted.config.clone(),
    )
    .with_extension(streams.clone());
    let stopping = rahi_edge::probes::Stopping::new();
    state = state.with_extension(stopping.clone());
    let mode = RauthyMode::from_env(env)?;
    // Spec 044 B-6: whether a remote identity has been composed, which
    // remote readiness waits for beside Rauthy's own answer.
    let composed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    match mode {
        RauthyMode::Required => {
            // Spec 043 B-8: a Rauthy that is up and unready fails readiness,
            // on every call, and never ends the process.
            let api = rahi_ops::rauthy_api::RauthyApi::new(
                rahi_idp::back_channel::base(&booted.config),
                booted.keys.admin_token().unwrap_or_default(),
            )?;
            state = state.with_extension(rahi_edge::probes::ReadinessCheck::new(
                "rauthy",
                move || {
                    let api = api.clone();
                    async move {
                        tokio::time::timeout(RAUTHY_READY_WAIT, api.health())
                            .await
                            .map_err(|_| {
                                Error::Upstream(format!(
                                    "rauthy did not answer its health route within \
                                     {RAUTHY_READY_WAIT:?}"
                                ))
                            })?
                    }
                },
            ));
        }
        RauthyMode::Remote => {
            // Spec 044 B-6: not ready while Rauthy's storage-aware
            // `/auth/v1/health` does not answer a success through the internal
            // Service (spec 053 B-8), or before identity is composed; never a
            // liveness failure (B-4).
            if rahi_idp::back_channel::remote().is_none() {
                return Err(Error::Config(format!(
                    "{ENV_RAUTHY_MODE}=remote needs {} and {} (spec 044 B-1, B-2)",
                    rahi_idp::back_channel::ENV_RAUTHY_URL,
                    rahi_idp::back_channel::ENV_RAUTHY_CA
                )));
            }
            // Rauthy names its issuer with the scheme it listens on, and a
            // remote Rauthy listens on its native TLS, so its issuer is
            // `https`; an `http` public URL could never match it, and the
            // composition would retry forever (spec 044 D-6).
            if !booted.config.public_url.is_https() {
                return Err(Error::Config(format!(
                    "{ENV_RAUTHY_MODE}=remote needs an https public URL: a remote Rauthy \
                     serves its native TLS and issues tokens for https://<public host>/auth/v1/"
                )));
            }
            // The background composition provisions clients and the backup
            // admin with the admin token, so a key set without it could never
            // compose identity; refuse at startup.
            let admin_token = booted.keys.admin_token().map_err(|err| {
                Error::Config(format!(
                    "{ENV_RAUTHY_MODE}=remote composes identity with the admin token, and the \
                     key set has none: {err}"
                ))
            })?;
            let api = rahi_ops::rauthy_api::RauthyApi::new(
                rahi_idp::back_channel::base(&booted.config),
                admin_token,
            )?;
            let composed = composed.clone();
            state = state.with_extension(rahi_edge::probes::ReadinessCheck::new(
                "identity",
                move || {
                    let api = api.clone();
                    let composed = composed.clone();
                    async move {
                        tokio::time::timeout(RAUTHY_READY_WAIT, api.ready())
                            .await
                            .map_err(|_| {
                                Error::Upstream(format!(
                                    "rauthy did not answer its ready route within \
                                     {RAUTHY_READY_WAIT:?}"
                                ))
                            })??;
                        if composed.load(std::sync::atomic::Ordering::SeqCst) {
                            Ok(())
                        } else {
                            Err(Error::Upstream(
                                "rauthy answers and the identity routes are still being \
                                 composed"
                                    .to_owned(),
                            ))
                        }
                    }
                },
            ));
        }
        RauthyMode::None => {}
    }

    // Spec 055 B-5: a cell with an identity provider and the custodied API
    // key reads its passkey credentials in process, through its state. The
    // table is the store's, created at open (FR-002).
    if mode != RauthyMode::None
        && let Ok(api_key) = booted.keys.admin_token()
    {
        state = state.with_extension(rahi_idp::PasskeyCredentials::new(
            booted.store.handle(),
            &rahi_idp::back_channel::base(&booted.config),
            &api_key,
        )?);
    }

    // Spec 078 B-1: the reader is there in every cell, so a cell never has to
    // ask whether it may ask.
    let client_names = match booted.keys.admin_token() {
        Ok(api_key) if mode != RauthyMode::None => {
            rahi_idp::ClientNames::new(&rahi_idp::back_channel::base(&booted.config), &api_key)?
        }
        _ => rahi_idp::ClientNames::absent(),
    };
    state = state.with_extension(client_names);

    // Spec 073 B-1, B-5: the cell's own checks, judged before a request is
    // accepted. A cell that declares none registers nothing (B-8).
    let cell_checks = C::readiness_checks(state.clone());
    if !cell_checks.is_empty() {
        state = state.with_extension(rahi_edge::probes::CellReadinessChecks::new(
            cell_checks,
            metrics.registry(),
        )?);
    }

    // The app's routes are built first because building them is what
    // publishes the scopes its gates require (spec 025 B-2), and spec 038
    // B-2 holds the manifest's native clients to that published set. A
    // client declared a scope no route asks for is a ceiling nobody
    // enforces, and the cell refuses to serve rather than provision it.
    let app_routes = C::routes(state.clone());
    let operator_routes = C::operator_routes(state.clone());
    let declared_bearer = C::bearer_routes();
    declared_bearer.check()?; // spec 077 B-5
    booted
        .manifest
        .validate_native_scopes(&rahi_idp::scope::supported().into_iter().collect())?;

    let assembly = Assembly {
        state: state.clone(),
        binding: binding.bytes().to_vec(),
        app_routes,
        operator_routes,
        exposed: C::exposed(),
        static_dir: static_dir::<C>(env)?,
        scheme: booted.config.cookie_scheme,
    };
    let landing = landing::<C>()?;
    let inputs = || -> Result<IdentityInputs> {
        Ok(IdentityInputs {
            idp: IdpConfig::derive(&booted.config, booted.manifest.app.name.as_str())?,
            config: booted.config.clone(),
            keys: booted.keys.clone(),
            store: booted.store.handle(),
            kernel: kernel.clone(),
            lifetime: Duration::from_secs(booted.manifest.access_token_lifetime_secs()),
            declared_bearer: declared_bearer.clone(),
            registration: rahi_idp::Registration::from_env(env)?,
            custody: (mode == RauthyMode::Remote).then(|| booted.manifest.clone()),
            landing,
        })
    };
    let mut identity_task = None;
    let router = match mode {
        RauthyMode::Required => assembly.build(Some(
            identity(inputs()?, rahi_idp::discovery::BOOT_BUDGET).await?,
        ))?,
        RauthyMode::None => assembly.build(None)?,
        RauthyMode::Remote => {
            // Spec 044 B-5: serve starts and answers its probes without
            // Rauthy. Until identity is composed only the chassis's own
            // routes are mounted (the probes, `/metrics`, `/binding`), and
            // readiness says so; the full router replaces them once the
            // background composition succeeds, with no restart.
            let probes_only = Assembly {
                app_routes: Router::new(),
                operator_routes: Router::new(),
                exposed: Vec::new(),
                static_dir: None,
                ..assembly.clone()
            }
            .build(None)?;
            let slot = std::sync::Arc::new(std::sync::RwLock::new(probes_only));
            let inputs = inputs()?;
            let task = {
                let slot = slot.clone();
                let composed = composed.clone();
                tokio::spawn(async move {
                    let mut pause = REMOTE_RETRY_FIRST;
                    loop {
                        let built = identity(inputs.clone(), REMOTE_DISCOVERY_WAIT)
                            .await
                            .and_then(|parts| assembly.build(Some(parts)));
                        match built {
                            Ok(router) => {
                                *slot
                                    .write()
                                    .unwrap_or_else(std::sync::PoisonError::into_inner) = router;
                                composed.store(true, std::sync::atomic::Ordering::SeqCst);
                                eprintln!("serve: identity composed against the remote rauthy");
                                return;
                            }
                            Err(err) => {
                                eprintln!(
                                    "serve: identity is not composed yet; retrying in {pause:?}: \
                                     {err}"
                                );
                                tokio::time::sleep(pause).await;
                                pause = (pause * 2).min(REMOTE_RETRY_MAX);
                            }
                        }
                    }
                })
            };
            identity_task = Some(task.abort_handle());
            rahi_edge::router::switching(slot)
        }
    };
    Ok(Composed {
        router: rahi_edge::router::refusing_unknown_schema(router, serving, &booted.config),
        kernel,
        stopping,
        state,
        identity_task,
    })
}

/// Aborts a task when dropped.
struct AbortOnDrop(Option<tokio::task::AbortHandle>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}

/// How long one remote discovery attempt waits for Rauthy (spec 044 B-5).
const REMOTE_DISCOVERY_WAIT: Duration = Duration::from_secs(10);
/// The first pause between remote composition attempts.
const REMOTE_RETRY_FIRST: Duration = Duration::from_secs(1);
/// The longest pause between remote composition attempts.
const REMOTE_RETRY_MAX: Duration = Duration::from_secs(15);

/// What the identity composition needs, owned, so a remote cell can retry it
/// in the background (spec 044 B-5).
#[derive(Clone)]
struct IdentityInputs {
    idp: IdpConfig,
    config: Config,
    keys: KeySet,
    store: rahi_store::StoreHandle,
    kernel: Kernel,
    lifetime: Duration,
    declared_bearer: rahi_idp::BearerRoutes,
    /// Whether rauthy's registration endpoint is advertised (spec 025 B-7,
    /// 052 B-1): the same setting the packaging hands rauthy, so the
    /// metadata never names an endpoint rauthy is not serving.
    registration: rahi_idp::Registration,
    /// A remote cell has no supervisor to register its OIDC client and
    /// custody the secret (spec 021 B-5, 038 B-3), so its composition does it
    /// first, idempotently (spec 044 D-5). `None` where `supervise` already
    /// has.
    custody: Option<rahi_kernel::Manifest>,
    /// Where a completed sign-in lands (spec 057 B-1), already judged.
    landing: &'static str,
}

/// The cell's declared landing (spec 057 B-1), judged before anything boots
/// so a misdeclared one stops `serve` whether or not identity is composed
/// (B-2). [`Sessions::with_landing`] applies the same judgement when the
/// value reaches the session routes.
fn landing<C: Cell>() -> Result<&'static str> {
    let landing = C::landing();
    rahi_idp::login::same_origin_path(landing).map_err(|why| {
        Error::Config(format!(
            "the cell's landing {landing:?} is not a same-origin path: {why} (spec 057 B-2)"
        ))
    })?;
    Ok(landing)
}

/// What identity adds to a cell: its routes, the session resolver, the
/// bearer gate, and the operator's revocation surface.
struct IdentityParts {
    identity: Identity,
    sessions: Sessions,
    bearer: rahi_idp::RequireBearer,
    operator_revoke: Router,
}

/// Whether this replica provisions the backup admin in a remote cell (spec
/// 044 D-14). The StatefulSet always recreates ordinal 0, which is node 1,
/// so the account is provisioned once a node 1 composes, and never by two
/// replicas at once.
fn provisions_backup_admin(node_id: u64) -> bool {
    node_id == 1
}

/// Make sure the remote Rauthy holds the backup admin this key set's passkey
/// belongs to (spec 037 B-1, spec 044 D-13), through the back channel.
async fn backup_admin(
    config: &Config,
    keys: &KeySet,
) -> std::result::Result<Option<rahi_ops::rauthy_session::Provisioned>, String> {
    let passkey = match keys.backup_passkey() {
        Ok(Some(passkey)) => passkey,
        Ok(None) => return Ok(None),
        Err(err) => return Err(err.to_string()),
    };
    let token = keys.admin_token().map_err(|err| err.to_string())?;
    rahi_ops::rauthy_session::ensure_backup_admin(
        &rahi_idp::back_channel::base(config),
        &token,
        &passkey,
    )
    .await
    .map(Some)
    .map_err(|err| err.to_string())
}

/// Compose identity against Rauthy: discovery within `budget`, the key set,
/// the session resolver, the resource server and the revocation surface.
async fn identity(inputs: IdentityInputs, budget: Duration) -> Result<IdentityParts> {
    let IdentityInputs {
        idp,
        config,
        keys,
        store,
        kernel,
        lifetime,
        declared_bearer,
        registration,
        custody,
        landing,
    } = inputs;
    let discovery = Discovery::fetch_within(&idp, budget).await?;
    if let Some(manifest) = &custody {
        let custodied = rahi_ops::supervise::custody_client(&config, &keys, manifest).await?;
        eprintln!(
            "serve: the OIDC client is registered and its secret custodied{}",
            match custodied.render() {
                text if text.is_empty() => String::new(),
                text => format!("; {text}"),
            }
        );
        // The other half of what `supervise` does before its client
        // bootstrap is 037 B-1's backup admin, without which `rahi backup`
        // cannot take Rauthy's half. A remote cell provisions it here, and,
        // as under `supervise`, an account that cannot be provisioned is
        // reported rather than fatal (spec 044 D-13). Only node 1 does it:
        // the replicas start in parallel, and two provisioning one account
        // at once can strand it half converted (spec 044 D-14).
        let backup_admin = if provisions_backup_admin(kernel.node_id()) {
            backup_admin(&config, &keys).await
        } else {
            eprintln!(
                "serve: the backup admin is provisioned by node 1; node {} leaves it",
                kernel.node_id()
            );
            Ok(None)
        };
        let provisioned = rahi_ops::supervise::ReadySteps {
            rauthy_snapshot_applied: None,
            backup_admin,
        };
        let said = provisioned.render();
        if !said.is_empty() {
            eprintln!("serve: {said}");
        }
    }
    // rauthy publishes its endpoints on the public origin, which is not
    // reachable from inside the cell; the key set is fetched over the same
    // back channel every other call uses (spec 021 B-1, spec 031 D-3, spec
    // 044 B-1).
    let mut on_back_channel = discovery.clone();
    on_back_channel.jwks_uri = back_channel(&idp, &discovery.jwks_uri);
    let jwks = Jwks::load(&on_back_channel).await?;
    let jwks_cache = jwks.clone();
    let key = SessionKey::load(&keys.path(rahi_ops::SESSION_KEY_FILE))?;
    let secret_path = rahi_ops::supervise::client_secret_path(&config);
    let client_secret = std::fs::read_to_string(&secret_path)
        .map(|text| text.trim().to_owned())
        .map_err(|err| {
            Error::Config(format!(
                "the OIDC client secret at {} is not custodied yet; run the client bootstrap (spec 021 B-5) first: {err}",
                secret_path.display()
            ))
        })?;
    let sessions = Sessions::new(
        &idp,
        &config,
        discovery,
        jwks,
        store.clone(),
        key,
        client_secret,
    )?
    .with_landing(landing)?;
    let resource = Resource::derive(&idp)?.with_registration(registration);
    // Spec 055 B-1, B-3: the proxy records each passkey rauthy accepts, and
    // counts every registration it saw by outcome.
    if let Some(obs) = rahi_edge::obs::current() {
        obs.metrics().init_passkey_capture(
            &rahi_idp::passkey::Outcome::ALL.map(rahi_idp::passkey::Outcome::label),
        );
    }
    let capture = rahi_idp::PasskeyCapture::new(store.clone()).observed(std::sync::Arc::new(
        |event: &rahi_idp::passkey::CaptureEvent| {
            if let Some(obs) = rahi_edge::obs::current() {
                obs.metrics().record_passkey_capture(
                    event.outcome.label(),
                    event.warns(),
                    &event.sub,
                    event.name.as_deref(),
                    &event.why,
                );
            }
        },
    ));

    // Spec 025's resource server, with spec 038's two additions: the
    // deny-list remembers a revocation for as long as a token of the
    // manifest's lifetime can still validate (038 D-7), and the revocation
    // routes are what write it (038 B-5).
    let server =
        rahi_idp::ResourceServer::new(&config, resource.clone(), jwks_cache, store, kernel)
            .with_lifetime(lifetime);
    let mut revoker = rahi_idp::Revoker::new(server.clone());
    if let Ok(admin_token) = keys.admin_token() {
        // Spec 038 D-8: revoking a subject ends the grant at rauthy as well
        // as deny-listing the access tokens. A cell whose key set holds no
        // admin token still revokes the tokens and says in its answer that
        // the grant is untouched.
        revoker = revoker.ending_grants(&idp, &admin_token)?;
    }
    let operator_revoke = rahi_idp::operator_revoke_router(revoker.clone());

    // The route a bearer client revokes its own token on is itself a bearer
    // route: it reads the credential the gate resolved, and nothing a caller
    // writes decides what is revoked (038 B-5).
    let declared = declared_bearer.route(rahi_idp::SESSION_REVOKE_PATH);
    let bearer = rahi_idp::RequireBearer::new(server, declared);

    // The proxy and the resource metadata carry their full paths, so they
    // merge at the root and are named in the exposure table by prefix; the
    // session routes are relative and nest under their prefix.
    Ok(IdentityParts {
        identity: Identity {
            proxy: proxy_router(Proxy::new(&idp)?.with_passkey_capture(capture)),
            sessions: session_router(sessions.clone()),
            resource: resource_router(resource),
            revoke: rahi_idp::revoke_router(revoker),
        },
        sessions,
        bearer,
        operator_revoke,
    })
}

/// Everything the edge is built from, so a remote cell can build it twice:
/// once without identity, once with (spec 044 B-5).
#[derive(Clone)]
struct Assembly {
    state: AppState,
    binding: Vec<u8>,
    app_routes: Router,
    operator_routes: Router,
    exposed: Vec<Route>,
    static_dir: Option<PathBuf>,
    scheme: rahi_types::CookieScheme,
}

impl Assembly {
    /// The cell's router, with identity when `identity` carries it.
    fn build(&self, identity: Option<IdentityParts>) -> Result<Router> {
        let mut operator_routes = self.operator_routes.clone();
        let (identity, resolver, bearer) = match identity {
            Some(parts) => {
                operator_routes = operator_routes.merge(parts.operator_revoke);
                (
                    Some(parts.identity),
                    Some(parts.sessions),
                    Some(parts.bearer),
                )
            }
            None => (None, None, None),
        };
        let mut edge = Edge::builder(self.state.clone())
            .binding(self.binding.clone())
            .stream_identity(stream_identity())
            .mount("/", self.app_routes.clone())
            .mount_operator(OPERATOR_PREFIX, operator_routes);
        for route in &self.exposed {
            edge = edge.expose(route.clone());
        }
        if let Some(dir) = &self.static_dir {
            edge = edge.static_slot(dir.clone());
        }
        if let Some(identity) = identity {
            // Spec 054 B-1: the proxy is mounted as the identity provider's,
            // so rauthy's pages keep the policy that admits their own inline
            // script; nothing else this composer mounts is.
            edge = edge
                .mount_identity_provider(AUTH_PREFIX, identity.proxy)
                .mount_public(SESSION_PREFIX, identity.sessions)
                .mount("/", identity.revoke)
                .mount("/", identity.resource)
                .expose(Route::new(rahi_idp::METADATA_PATH, RouteClass::Public));
        }
        // Spec 051 B-1 (which replaces 038 B-1's clause): the CSRF check
        // does not apply to a request on a declared bearer route that
        // carries no session cookie, with or without a token. The predicate
        // is passed from here because the facts it reads are the composer's:
        // which routes were declared bearer, and what this cell's session
        // cookie is called.
        edge = edge.csrf_exemption(csrf_exemption(self.scheme));

        let router = edge.try_build().map_err(|err| err.0)?;
        Ok(with_identity_layers(router, resolver, bearer))
    }
}

/// The CSRF exemption `serve` passes to the edge (spec 051 B-1, FR-001).
///
/// [`rahi_idp::bearer::csrf_exempt`] over this cell's cookie scheme; public
/// so a test composes the edge exactly as `serve` does.
#[must_use]
pub fn csrf_exemption(scheme: rahi_types::CookieScheme) -> rahi_edge::CsrfExemption {
    std::sync::Arc::new(move |path: &str, headers: &HeaderMap| {
        rahi_idp::bearer::csrf_exempt(path, headers, scheme)
    })
}

/// Wrap the edge's router in the identity layers, in `serve`'s order.
///
/// Public so a test drives the same composition (spec 051 FR-004): the
/// session layer outside the edge, the bearer layer outside both. That
/// order is why the edge's answer is what an anonymous request meets unless
/// the CSRF exemption lets it through to the inner `401` the bearer layer
/// decorates with its challenge (spec 025 B-6).
pub fn with_identity_layers(
    router: Router,
    sessions: Option<rahi_idp::Sessions>,
    bearer: Option<rahi_idp::RequireBearer>,
) -> Router {
    // Spec 022's layer, outermost of the edge: it opens the session cookie,
    // renews the assertion, and leaves the `Principal` in the request
    // extensions that `Authenticated` and the operator gate read. Outside it
    // every authenticated route answers 401 (022 D-3).
    let router = match sessions {
        Some(sessions) => with_sessions(sessions, router),
        None => router,
    };
    // Spec 025 B-11: outside the session layer, where the paths are whole.
    // It resolves a token, refuses a request carrying two credentials, and
    // strips any cookie a bearer-authenticated answer tried to set.
    match bearer {
        Some(gate) => rahi_idp::with_bearer(gate, router),
        None => router,
    }
}

/// The counters that count lost denials, as the binding document names
/// them (spec 040 B-9).
fn loss_counters() -> Vec<String> {
    [
        rahi_edge::obs::metrics::KERNEL_DECISIONS_DROPPED,
        rahi_edge::obs::metrics::KERNEL_DECISIONS_ABANDONED,
        rahi_edge::obs::metrics::KERNEL_LEDGER_FAILURES,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// `rahi version --binding` (spec 040 B-13): the document a binary can
/// state outside a booted cell, with no store, no manifest and no epoch.
///
/// # Errors
///
/// [`Error::Config`] when a declared image is malformed or the entropy
/// source fails.
pub fn version_binding<C: Cell>(env: &dyn EnvReader) -> Result<String> {
    let binding = rahi_ops::binding::assemble(&rahi_ops::binding::Inputs {
        env,
        app_revision: C::app_revision(),
        cell: None,
        observation: rahi_ops::binding::Observation {
            export: None,
            ring_capacity: 0,
            queue_capacity: 0,
            loss_counters: loss_counters(),
        },
    })?;
    for line in binding.log() {
        eprintln!("{line}");
    }
    Ok(String::from_utf8_lossy(binding.bytes()).into_owned())
}

/// How long readiness waits for Rauthy's health route (spec 043 B-8).
const RAUTHY_READY_WAIT: Duration = Duration::from_secs(2);

/// What the identity block built, mounted once the edge builder exists.
struct Identity {
    proxy: Router,
    sessions: Router,
    resource: Router,
    revoke: Router,
}

/// B-7 of spec 035: the line naming the nonce and the node this boot's
/// kernel mints decision ids under, so an auditor can pair any id with the
/// boot that minted it and see two boots of one replica on one nonce.
#[must_use]
pub fn boot_line(kernel: &Kernel) -> String {
    format!(
        "INFO {DECISION_TARGET}: decision ids of this boot are kernel:{nonce}:{node}:<counter> \
         (nonce {nonce}, node {node})",
        nonce = kernel.nonce(),
        node = kernel.node_id(),
    )
}

/// B-1 and B-2 of spec 035: give the denial queue its bound, and say so in
/// one warning line when the bound expired. Each abandoned id has already
/// been counted and written as its own error line by the failure observer.
/// Spec 043 B-10: the phase and any abandoned count go into `observed`.
async fn drain_denials(kernel: &Kernel, bound: Duration, observed: &mut Observed) {
    let started = Instant::now();
    let drained = kernel.drain(bound).await;
    observed.phase("denial_drain", started.elapsed(), bound);
    if !drained.is_complete() {
        eprintln!(
            "WARN {DECISION_TARGET}: the denial drain bound of {bound:?} expired with {} \
             decision(s) abandoned",
            drained.abandoned.len()
        );
        observed.reason(Reason::DenialsAbandoned {
            n: drained.abandoned.len(),
        });
    }
}

/// Spec 043 B-9's H and B-10: shut the store, timing it, and name what went
/// wrong. The store's own wait is the bound; nothing here wraps it in a
/// shorter one.
async fn shut_store(booted: &Booted, observed: &mut Observed) {
    let started = Instant::now();
    let result = booted.shutdown().await;
    observed.phase(
        "store_shutdown",
        started.elapsed(),
        rahi_store::SHUTDOWN_WAIT,
    );
    match result {
        Ok(()) => {}
        Err(err) if rahi_store::is_timeout(&err) => {
            eprintln!("serve: the store's shutdown did not confirm: {err}");
            observed.reason(Reason::StoreTimeout);
        }
        Err(err) => {
            eprintln!("serve: the store's shutdown failed: {err}");
            observed.reason(Reason::StoreError {
                error: err.to_string(),
            });
        }
    }
}

/// How long in-flight connections have to finish once serve is told to
/// stop. Past this the listener is dropped, the connections with it, and
/// the node is shut down regardless: a lock file must never outlive the
/// process (spec 031 D-4).
pub const DRAIN_BUDGET: std::time::Duration = std::time::Duration::from_secs(10);

/// B-2: boot, compose, listen until SIGTERM or Ctrl-C.
///
/// Both signals are armed before anything else runs (spec 048 B-7): one
/// that arrives while the node starts, or while the chain is verified, is
/// held until the listener is up and then stops serve in B-9's order, rather
/// than ending the process with hiqlite's unclean-stop marker on disk.
///
/// # Errors
///
/// As [`Booted::open`] and [`compose`], plus [`Error::Io`] when the address
/// cannot be bound or the signal handlers cannot be installed, and
/// [`Error::Io`] naming every reason when the stop was unconfirmed (spec 043
/// B-10, exit `3`).
pub async fn serve<C: Cell>(env: &dyn EnvReader) -> Result<()> {
    let stopping = rahi_store::stop_on_signal()?;
    serve_until::<C>(env, stopping.requested()).await
}

/// Which gate a `serve` runs under (spec 043 B-4a).
pub enum ServeGate<'a> {
    /// `serve` alone takes its own, and keeps its own stop record.
    Own,
    /// `supervise`'s in-process `serve` uses the supervisor's gate, and the
    /// supervisor keeps the stop record.
    Supervisor(&'a Gate),
}

/// [`serve`] that stops when `stop` resolves, and only then: under the
/// supervisor (spec 031 B-3) `stop` is the supervisor's hand, so that one
/// SIGTERM has one listener and one ordered shutdown. The node is shut
/// down on every exit, within [`DRAIN_BUDGET`] of the stop plus the denial
/// drain's bound: in-flight requests finish first, then the kernel's denial
/// queue drains within [`ENV_DENIAL_DRAIN_TIMEOUT`], then the store is shut
/// (spec 035 B-1).
///
/// # Errors
///
/// As [`serve`].
pub async fn serve_until<C: Cell>(
    env: &dyn EnvReader,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    serve_gated::<C>(env, ServeGate::Own, stop).await
}

/// [`serve_until`] under `gate`.
///
/// # Errors
///
/// As [`serve`].
pub async fn serve_gated<C: Cell>(
    env: &dyn EnvReader,
    gate: ServeGate<'_>,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    match gate {
        ServeGate::Supervisor(gate) => {
            let served = serve_observed::<C>(env, ServeGate::Supervisor(gate), None, stop).await;
            served.into_result()
        }
        ServeGate::Own => {
            // Spec 043 B-4a, then B-10: the gate before anything touches the
            // volume, the stop record before the store opens.
            let config = Config::from_env(env)?;
            let own = rahi_ops::cell_lock::gate(&config, Entry::Serve)?;
            let recorder = std::sync::Arc::new(rahi_ops::stop::Recorder::begin(&config, "serve")?);
            eprintln!("serve: {}", recorder.previous().render());
            remember_previous_stop(recorder.previous());
            let marked = {
                let recorder = recorder.clone();
                async move {
                    stop.await;
                    recorder.received();
                }
            };
            let mut served = serve_observed::<C>(env, ServeGate::Own, Some(own), marked).await;
            served.name_error();
            let code = served.exit_code();
            if let Err(err) = recorder.finish(&served.observed, code) {
                eprintln!("serve: the stop outcome cannot be recorded: {err}");
            }
            if !served.observed.phases.is_empty() {
                eprintln!("serve: stop {}", served.observed.render());
            }
            served.into_result()
        }
    }
}

/// What one run of `serve` ended with: its own result and what its stop
/// observed (spec 043 B-10, FR-009).
#[derive(Debug)]
pub struct Served {
    /// The run's own result: a boot, compose or listener failure.
    pub result: Result<()>,
    /// Every stop phase that ran and every reason it is unconfirmed.
    pub observed: Observed,
}

impl Served {
    /// The exit status: the run's own error's code first, then `3` for an
    /// unconfirmed stop, else `0`.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match &self.result {
            Err(err) => err.exit_code(),
            Ok(()) => self.observed.exit_code(),
        }
    }

    /// Name the run's own error among the stop's reasons, unless it is the
    /// terminal store failure already named.
    pub fn name_error(&mut self) {
        if let Err(err) = &self.result
            && !self
                .observed
                .reasons
                .iter()
                .any(|r| matches!(r, Reason::StorageTerminal))
        {
            self.observed.reason(Reason::ServeError {
                error: err.to_string(),
            });
        }
    }

    /// The run as a `Result`: an unconfirmed stop is an [`Error::Io`] naming
    /// its reasons, the infrastructure code of spec 010.
    ///
    /// # Errors
    ///
    /// The run's own error, or the unconfirmed stop.
    pub fn into_result(self) -> Result<()> {
        self.result?;
        if self.observed.confirmed() {
            Ok(())
        } else {
            Err(Error::Io(format!(
                "the stop was {} (spec 043 B-10)",
                self.observed.render()
            )))
        }
    }
}

fn failed(err: Error) -> Served {
    let mut observed = Observed::default();
    if rahi_store::is_terminal(&err) {
        observed.reason(Reason::StorageTerminal);
    }
    Served {
        result: Err(err),
        observed,
    }
}

/// The body of [`serve_gated`]: boot, compose, listen, and stop in B-9's
/// order, observing every phase. `own` is the gate `serve` alone took.
pub async fn serve_observed<C: Cell>(
    env: &dyn EnvReader,
    gate: ServeGate<'_>,
    own: Option<Gate>,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Served {
    let setup = (|| {
        let addr = listen_addr(env)?;
        let streams = StreamHub::new(stream_options(env)?);
        let denial_bound = denial_drain_timeout(env)?;
        // Spec 039 B-5: a page the cell cannot serve is a boot failure, and it
        // is one before the store is opened. `compose` resolves it again for
        // its own callers; both calls are one `is_dir`.
        static_dir::<C>(env)?;
        Ok::<_, Error>((addr, streams, denial_bound))
    })();
    let (addr, streams, denial_bound) = match setup {
        Ok(setup) => setup,
        Err(err) => return failed(err),
    };
    let opened = match gate {
        ServeGate::Own => Booted::boot_inner::<C>(env, own).await,
        ServeGate::Supervisor(gate) => Booted::open_owned::<C>(env, gate).await,
    };
    let booted = match opened {
        Ok(booted) => booted,
        Err(err) => return failed(err),
    };
    // Spec 043 B-4 T5: at `floored` or `rauthy-done`, the first ready answer
    // completes the transition.
    let transition = match gate {
        ServeGate::Own => booted.gate().and_then(|g| g.record().map(|r| r.phase)),
        ServeGate::Supervisor(gate) => gate.record().map(|r| r.phase),
    };
    let completes = transition.is_some_and(|p| {
        matches!(
            p,
            rahi_ops::upgrade::Phase::Floored | rahi_ops::upgrade::Phase::RauthyDone
        )
    });
    let mut observed = Observed::default();
    let Composed {
        router,
        kernel,
        stopping,
        state,
        identity_task,
    } = match compose_parts::<C>(&booted, env, &streams).await {
        Ok(composed) => composed,
        Err(err) => {
            shut_store(&booted, &mut observed).await;
            let mut served = failed(err);
            served.observed.absorb(observed);
            return served;
        }
    };
    // Spec 044 B-5: a remote composition still retrying ends with the cell,
    // on every exit from here.
    let identity_task = AbortOnDrop(identity_task);
    println!("{}", boot_line(&kernel));
    export_boot_gauges(&booted, gate).await;
    // Spec 047 B-2, B-3: the cell declares its services once, with the
    // state its routes got and the one-way half of the stop broadcast. A
    // declaration that fails, or names a service empty or twice, ends the
    // composition before anything listens.
    let cancel = std::sync::Arc::new(Cancel::new());
    let serving = state.store().clone();
    let declared = C::services(state, cancel.subscribe())
        .and_then(|declared| service::validate(&declared).map(|()| declared));
    let declared = match declared {
        Ok(declared) => declared,
        Err(err) => {
            eprintln!("serve: the cell's managed services cannot be declared: {err}");
            drain_denials(&kernel, denial_bound, &mut observed).await;
            shut_store(&booted, &mut observed).await;
            let mut served = failed(err);
            served.observed.absorb(observed);
            return served;
        }
    };
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            drain_denials(&kernel, denial_bound, &mut observed).await;
            shut_store(&booted, &mut observed).await;
            let mut served = failed(Error::Io(format!("cannot listen on {addr}: {err}")));
            served.observed.absorb(observed);
            return served;
        }
    };
    let bound = match listener.local_addr() {
        Ok(bound) => bound,
        Err(err) => {
            drain_denials(&kernel, denial_bound, &mut observed).await;
            shut_store(&booted, &mut observed).await;
            let mut served = failed(Error::Io(format!("bound address unknown: {err}")));
            served.observed.absorb(observed);
            return served;
        }
    };
    println!(
        "serve: {} listening on {bound}, public origin {}",
        booted.manifest.app.name.as_str(),
        booted.config.public_url.origin()
    );
    // Spec 047 B-3: every service is spawned once, after the listener bound
    // and before the server accepts its first request.
    let mut services = service::Running::start(declared, &cancel);
    let service_stop = std::sync::Arc::new(tokio::sync::Notify::new());
    let completion =
        completes.then(|| tokio::spawn(complete_after_ready(booted.config.clone(), bound)));
    // Spec 043 B-7: the first terminal store failure ends the process through
    // the ordinary stop. `/readyz` already fails on it (020 B-6); this watch
    // is what turns it into a stop.
    let (terminal_tx, terminal_rx) = tokio::sync::oneshot::channel::<Error>();
    let watch = tokio::spawn(watch_terminal(booted.store.handle(), terminal_tx));
    // Spec 075 B-3, B-4: the running schema check, for the process's life.
    let schema_watch = AbortOnDrop(Some(
        tokio::spawn(watch_schema(
            serving.clone(),
            cancel.clone(),
            streams.clone(),
        ))
        .abort_handle(),
    ));
    let leaving = stopping.clone();
    let stream_drain =
        std::sync::Arc::new(std::sync::Mutex::new(None::<(Duration, usize, Duration)>));
    // When the streams' drain ended: where C starts (spec 047 keeps C off the
    // service join, which can outlast the server).
    let streams_drained = std::sync::Arc::new(std::sync::OnceLock::<Instant>::new());
    let stopped = std::sync::Arc::new(tokio::sync::Notify::new());
    let terminal = std::sync::Arc::new(std::sync::Mutex::new(None::<Error>));
    let until = {
        let stopped = stopped.clone();
        let streams = streams.clone();
        let stream_drain = stream_drain.clone();
        let streams_drained = streams_drained.clone();
        let terminal = terminal.clone();
        let cancel = cancel.clone();
        let service_stop = service_stop.clone();
        async move {
            tokio::select! {
                () = stop => {}
                fault = terminal_rx => {
                    if let Ok(err) = fault {
                        eprintln!("serve: the app store failed terminally; stopping: {err}");
                        *terminal.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(err);
                    }
                }
                () = service_stop.notified() => {}
            }
            // Spec 047 B-4, B-5: one broadcast, at the first stop cause, so
            // the services wind down beside the drains below.
            cancel.broadcast();
            // Spec 043 B-9: readiness says the cell is leaving, and the
            // listener keeps accepting for the readiness window, beside the
            // stream drain: the first phase lasts the longer of the two.
            stopping.begin();
            let window = tokio::time::sleep(rahi_ops::stop::READINESS_WINDOW);
            // Spec 026 B-7: every open stream hears the shutdown and has the
            // drain timeout to close before the listener stops.
            let started = Instant::now();
            let drain = async {
                let remaining = streams.drain().await;
                (started.elapsed(), remaining)
            };
            let ((took, remaining), ()) = tokio::join!(drain, window);
            if remaining > 0 {
                eprintln!(
                    "serve: {remaining} stream(s) still open after the drain timeout; closing them"
                );
            }
            *stream_drain
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some((took, remaining, started.elapsed()));
            let _ = streams_drained.set(Instant::now());
            stopped.notify_one();
        }
    };
    let mut server = Some(Box::pin(
        // Spec 061 B-3: serve with connection info so the `/auth/*` proxy
        // can attribute a request to the TCP peer when no trusted proxy is
        // declared, instead of letting rauthy count every client as its own
        // loopback peer.
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(until)
        .into_future(),
    ));
    let budget = async {
        stopped.notified().await;
        tokio::time::sleep(DRAIN_BUDGET).await;
    };
    tokio::pin!(budget);
    let mut connections_from = None;
    let mut served = None;
    let mut connection_took = None;
    let mut service_failed = false;
    let mut services_joined_at = None;
    // Spec 047 B-5, B-6: request handling and the services end
    // independently. The loop ends when both have: the server has returned
    // (or been cut at the drain budget) and every service is joined, the
    // stragglers aborted at the bound measured from the broadcast.
    while served.is_none() || !services.is_empty() {
        let deadline = async {
            cancel.broadcast_done().await;
            match cancel.deadline() {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            result = async {
                match server.as_mut() {
                    Some(server) => server.await,
                    None => std::future::pending().await,
                }
            }, if served.is_none() => {
                let result = result.map_err(|err| Error::Io(format!("the listener failed: {err}")));
                if result.is_err() {
                    cancel.broadcast();
                }
                served = Some(result);
                connection_took = streams_drained.get().map(Instant::elapsed);
                server = None;
            }
            () = &mut budget, if served.is_none() => {
                eprintln!("serve: connections still open after the drain budget; closing them");
                observed.reason(Reason::ConnectionDrainOverrun);
                connections_from = Some(DRAIN_BUDGET);
                served = Some(Ok(()));
                server = None;
            }
            joined = services.join_next(), if !services.is_empty() => {
                if services.is_empty() {
                    services_joined_at = Some(Instant::now());
                }
                if let Some((name, ended)) = joined {
                    match ended {
                        Ended::Completed | Ended::Aborted => {}
                        // Spec 075 B-5: the notice ends the services, not the
                        // process. How one ended because of it is logged and
                        // is no reason of a stop that comes later (D-8).
                        Ended::Failed(reason)
                            if ended_by_notice(&serving, &reason, leaving.is_stopping()) =>
                        {
                            eprintln!(
                                "serve: managed service {name:?} ended after the schema notice: {}",
                                reason.name()
                            );
                        }
                        Ended::Failed(reason) => {
                            eprintln!("serve: managed service {name:?} failed: {}", reason.name());
                            observed.reason(reason);
                            // B-4, B-7: the first failure stops the process;
                            // a service that fails during the stop is named
                            // and changes nothing else.
                            if cancel.broadcast() {
                                service_failed = true;
                                service_stop.notify_one();
                            }
                        }
                    }
                }
            }
            () = deadline, if !services.is_empty() && !services.timed_out() => {
                for name in services.abort_remaining() {
                    eprintln!(
                        "serve: managed service {name:?} still running {:?} after the stop; aborting it",
                        rahi_ops::stop::SERVICE_JOIN
                    );
                    // Spec 075 D-8: before a stop, this is the notice's own
                    // bound, and nothing is left running for the stop.
                    if leaving.is_stopping() || serving.schema_refusal().is_none() {
                        observed.reason(Reason::ServiceJoinTimeout { service: name });
                    }
                }
            }
        }
    }
    let served = served.unwrap_or(Ok(()));
    watch.abort();
    drop(schema_watch);
    // Before the store goes away.
    drop(identity_task);
    if let Some(task) = completion {
        task.abort();
    }
    let stream_phase = *stream_drain
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let stream_bound =
        stream_options(env).map_or(rahi_ops::stop::STREAM_DRAIN, |o| o.drain_timeout);
    if let Some((took, remaining, window)) = stream_phase {
        observed.phase(
            "readiness_window",
            window,
            rahi_ops::stop::first_phase(stream_bound),
        );
        observed.phase("stream_drain", took, stream_bound);
        if remaining > 0 {
            observed.reason(Reason::StreamDrainOverrun { open: remaining });
        }
        // C runs from the streams' drain to the server's exit.
        let connection_took = connections_from
            .or(connection_took)
            .unwrap_or(Duration::ZERO);
        observed.phase("connection_drain", connection_took, DRAIN_BUDGET);
    }
    // Spec 047 B-10: the join, timed from the broadcast, before the denials
    // drain (D-4).
    if services.started() {
        let took = match (cancel.at(), services_joined_at) {
            (Some(at), Some(joined)) => joined.saturating_duration_since(at),
            _ => Duration::ZERO,
        };
        observed.phase("service_join", took, rahi_ops::stop::SERVICE_JOIN);
    }
    // Spec 035 B-1: the requests are done; the records of their denials get
    // their bound before the store they are written through goes away.
    drain_denials(&kernel, denial_bound, &mut observed).await;
    shut_store(&booted, &mut observed).await;
    let fault = terminal
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let result = match (served, fault) {
        // B-4: a service failure was the first cause; a later listener
        // failure is an observation and does not replace it.
        (Err(err), fault) if service_failed => {
            if fault.is_some() {
                observed.reason(Reason::StorageTerminal);
            }
            observed.reason(Reason::ServeError {
                error: err.to_string(),
            });
            Ok(())
        }
        (Err(err), _) => Err(err),
        (Ok(()), Some(err)) => {
            observed.reason(Reason::StorageTerminal);
            Err(err)
        }
        (Ok(()), None) => Ok(()),
    };
    Served { result, observed }
}

/// How often `serve` asks the store whether it failed terminally.
const TERMINAL_POLL: Duration = Duration::from_secs(1);

/// Spec 043 B-7: poll the store's health; the first terminal error is sent
/// and the watch ends. Any other error (a peer away, recovery) is not
/// terminal and does not stop the process.
async fn watch_terminal(store: rahi_store::StoreHandle, tx: tokio::sync::oneshot::Sender<Error>) {
    loop {
        tokio::time::sleep(TERMINAL_POLL).await;
        if let Err(err) = store.health().await
            && rahi_store::is_terminal(&err)
        {
            let _ = tx.send(err);
            return;
        }
    }
}

/// How often `serve` asks its own replica whether it may still serve it
/// (spec 075 B-3).
const SCHEMA_POLL: Duration = Duration::from_secs(1);

/// Spec 075 B-3, B-4: wait for the notice, from a write or from the watch,
/// and then wind the serving down without ending the process. The edge reads
/// the notice itself; what is left is the log, the services and the streams.
async fn watch_schema(
    store: rahi_store::StoreHandle,
    cancel: std::sync::Arc<Cancel>,
    streams: StreamHub,
) {
    let refused = tokio::select! {
        err = store.schema_refused() => err,
        () = async {
            loop {
                tokio::time::sleep(SCHEMA_POLL).await;
                store.watch_schema().await;
            }
        } => return,
    };
    eprintln!("serve: no longer serving, and staying up until stopped or replaced: {refused}");
    cancel.broadcast();
    // A request admitted just before the notice can still open a stream
    // after a drain, so the hub is drained until the process stops.
    loop {
        streams.drain().await;
        tokio::time::sleep(SCHEMA_POLL).await;
    }
}

/// Whether a service's failure follows from the schema notice (spec 075
/// D-8): any that is joined after the notice and before a stop, and, during
/// a stop, one whose error is the refusal itself.
fn ended_by_notice(store: &rahi_store::StoreHandle, reason: &Reason, stopping: bool) -> bool {
    let Some(refusal) = store.schema_refusal() else {
        return false;
    };
    !stopping
        || matches!(reason, Reason::ServiceError { error, .. } if *error == refusal.to_string())
}

/// Spec 043 B-10, B-6 (i) and B-5: the gauges set once per boot.
async fn export_boot_gauges(booted: &Booted, gate: ServeGate<'_>) {
    let Some(obs) = rahi_edge::obs::current() else {
        return;
    };
    let metrics = obs.metrics();
    if let Some(classified) = PREVIOUS_STOP.get() {
        metrics.set_previous_stop(classified.previous.label(), classified.cause.label());
    }
    match booted.store.revocation_rows().await {
        Ok((jti, subject)) => {
            metrics.set_revocation_rows("jti", i64::try_from(jti).unwrap_or(i64::MAX));
            metrics.set_revocation_rows("subject", i64::try_from(subject).unwrap_or(i64::MAX));
        }
        Err(err) => eprintln!("serve: the revocation rows cannot be counted: {err}"),
    }
    let debris = match gate {
        ServeGate::Own => booted.gate().map_or(0, |g| g.debris().len()),
        ServeGate::Supervisor(gate) => gate.debris().len(),
    };
    metrics.set_legacy_path_debris(i64::try_from(debris).unwrap_or(i64::MAX));
}

/// This boot's classification of the previous stop, made before the record
/// was rewritten and kept for the process's life; set once by whichever
/// entry point began the stop record.
static PREVIOUS_STOP: std::sync::OnceLock<rahi_ops::stop::Classified> = std::sync::OnceLock::new();

/// Remember this boot's classification of the previous stop, for the gauge
/// `serve` exports once observability is up.
pub fn remember_previous_stop(classified: &rahi_ops::stop::Classified) {
    let _ = PREVIOUS_STOP.set(classified.clone());
}

/// Spec 043 B-4 T5: ask this process's own `/readyz` until it answers 200,
/// then record `done`. The answer is the real probe's, over the socket.
async fn complete_after_ready(config: Config, bound: SocketAddr) {
    while !tokio::time::timeout(Duration::from_secs(5), ready_once(bound))
        .await
        .unwrap_or(false)
    {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    match rahi_ops::upgrade::complete(
        &config,
        &[
            rahi_ops::upgrade::Phase::Floored,
            rahi_ops::upgrade::Phase::RauthyDone,
        ],
        rahi_ops::upgrade::Phase::Done,
    ) {
        Ok(true) => println!("serve: ready; the cache transition is done"),
        Ok(false) => {}
        Err(err) => eprintln!("serve: the transition's completion cannot be recorded: {err}"),
    }
}

/// One `GET /readyz` on `bound`: whether it answered 200.
async fn ready_once(bound: SocketAddr) -> bool {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let Ok(mut stream) = tokio::net::TcpStream::connect(bound).await else {
        return false;
    };
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {bound}\r\nConnection: close\r\n\r\n",
        rahi_edge::probes::READYZ_PATH
    );
    if stream.write_all(request.as_bytes()).await.is_err() {
        return false;
    }
    let mut head = [0u8; 12];
    stream.read_exact(&mut head).await.is_ok() && head.ends_with(b" 200")
}

/// `endpoint` on the loopback base when it is on the public origin, as
/// `rahi_idp::Sessions::back_channel` rewrites it.
fn back_channel(idp: &IdpConfig, endpoint: &str) -> String {
    let origin = idp
        .issuer
        .strip_suffix(rahi_idp::ISSUER_PATH)
        .unwrap_or(&idp.issuer);
    endpoint.strip_prefix(origin).map_or_else(
        || endpoint.to_owned(),
        |path| format!("{}{path}", idp.loopback_base),
    )
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::OnceLock;

    use axum::Router;
    use rahi_edge::AppState;
    use rahi_store::Migration;

    use super::*;
    use crate::cell::EmptyCell;

    /// Where [`PagedCell`] says its page lives.
    fn cell_page() -> &'static PathBuf {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = std::env::temp_dir().join("rahi-serve-cell-page");
            std::fs::create_dir_all(&dir).expect("a directory for the cell's own page");
            dir
        })
    }

    /// A cell that names a page of its own, the way hello-cell does.
    struct PagedCell;

    impl Cell for PagedCell {
        fn manifest() -> &'static str {
            EmptyCell::MANIFEST
        }

        fn migrations() -> &'static [Migration] {
            &[]
        }

        fn routes(_state: AppState) -> Router {
            Router::new()
        }

        fn static_dir() -> Option<PathBuf> {
            Some(cell_page().clone())
        }
    }

    /// A cell that declares a landing off its own origin (spec 057 B-2).
    struct OffOriginCell;

    impl Cell for OffOriginCell {
        fn manifest() -> &'static str {
            EmptyCell::MANIFEST
        }

        fn migrations() -> &'static [Migration] {
            &[]
        }

        fn routes(_state: AppState) -> Router {
            Router::new()
        }

        fn landing() -> &'static str {
            "//evil.example"
        }
    }

    /// Spec 057 B-1, B-2: the default landing is the root, and a landing off
    /// the origin is a configuration error naming the value.
    #[test]
    fn the_landing_is_judged_before_anything_boots() {
        assert_eq!(landing::<EmptyCell>().expect("the default is a path"), "/");
        match landing::<OffOriginCell>() {
            Err(Error::Config(message)) => assert!(message.contains("//evil.example"), "{message}"),
            other => panic!("an off-origin landing must be refused: {other:?}"),
        }
    }

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn the_environment_names_the_static_directory_over_the_cells_own() {
        let deployed = tempfile::tempdir().expect("a temp dir");
        let chosen = static_dir::<PagedCell>(&env(&[(
            ENV_STATIC_DIR,
            &deployed.path().display().to_string(),
        )]))
        .expect("the directory exists")
        .expect("one is named");
        assert_eq!(chosen, deployed.path(), "spec 039 B-5: the deployment wins");

        let fallback = static_dir::<PagedCell>(&env(&[]))
            .expect("the cell's own directory exists")
            .expect("one is named");
        assert_eq!(&fallback, cell_page(), "with nothing set, the cell's own");

        assert!(
            static_dir::<EmptyCell>(&env(&[]))
                .expect("no error")
                .is_none(),
            "a cell with no page and no environment names no directory"
        );
    }

    #[test]
    fn a_static_directory_that_does_not_exist_is_a_startup_error_naming_it() {
        let missing = std::env::temp_dir().join("rahi-no-such-page-dir");
        let _ = std::fs::remove_dir_all(&missing);
        let err =
            static_dir::<EmptyCell>(&env(&[(ENV_STATIC_DIR, &missing.display().to_string())]))
                .expect_err("a named directory that is absent is refused");
        assert_eq!(err.exit_code(), rahi_types::error::EXIT_INFRA);
        assert!(err.message().contains(ENV_STATIC_DIR), "{err}");
        assert!(
            err.message().contains(&missing.display().to_string()),
            "{err}"
        );
        assert!(
            err.message().contains("404"),
            "it says what the slot would do: {err}"
        );
    }

    #[test]
    fn only_node_one_provisions_the_backup_admin() {
        assert!(provisions_backup_admin(1));
        for node in [2, 3, 4] {
            assert!(!provisions_backup_admin(node), "node {node} leaves it");
        }
    }
}
