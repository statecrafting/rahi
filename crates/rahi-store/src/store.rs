//! Opening the node and the handle every other crate holds (spec 011 B-1,
//! B-2, B-3).
//!
//! Spec 016 adds two properties to the same node: the connection is never
//! handed a SQLite extension, which [`Store::open`] proves against its own
//! engine at boot, and a write refuses a parameter above the handle's
//! [`crate::MAX_VALUE_BYTES`] ceiling before the statement is submitted.

use std::borrow::Cow;
use std::time::Duration;

use hiqlite::{Client, Node, NodeConfig};
use rahi_types::Error;
use serde::de::DeserializeOwned;

use crate::blob;
use crate::config::StoreConfig;
use crate::error::{map, map_one_statement, within};
use crate::peer_wait::PeerWait;
use crate::query::{Value, owned_row_to, params};
use crate::txn::{ExecuteResult, Statement};

/// The cache group's indices. Nothing durable lives here (constitution IX):
/// every cache is rebuilt on demand after a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, hiqlite::macros::CacheVariants)]
pub enum Cache {
    /// The general key-value cache.
    Kv,
}

/// SQL for the durable JTI revocation table (spec 043 B-6).
pub const REVOCATION_JTI_TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS rahi_revocation_jti (\
    jti TEXT PRIMARY KEY,\
    revoked_at INTEGER NOT NULL\
)";

/// SQL for the durable subject revocation table (spec 043 B-6).
pub const REVOCATION_SUB_TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS rahi_revocation_sub (\
    sub TEXT PRIMARY KEY,\
    revoked_at INTEGER NOT NULL\
)";

/// SQL for the durable token floor table (spec 043 B-6b).
pub const REVOCATION_FLOOR_TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS rahi_revocation_floor (\
    id TEXT PRIMARY KEY,\
    before INTEGER NOT NULL\
)";

/// SQL for the cache upgrade transition table (spec 043 B-4).
pub const UPGRADE_TRANSITION_TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS rahi_upgrade_transition (\
    id TEXT PRIMARY KEY,\
    instant INTEGER NOT NULL,\
    state TEXT NOT NULL\
)";

/// SQL for the passkey credentials the identity proxy captures (spec 055
/// FR-002): one row per `(sub, name)`, the credential id and the COSE_Key
/// bytes as the authenticator sent them.
pub const PASSKEY_CREDENTIALS_TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS rahi_passkey_credentials (\
    sub TEXT NOT NULL,\
    name TEXT NOT NULL,\
    credential_id BLOB NOT NULL,\
    cose_key BLOB NOT NULL,\
    alg INTEGER NOT NULL,\
    captured_at INTEGER NOT NULL,\
    PRIMARY KEY (sub, name)\
)";

/// One stored passkey credential (spec 055 B-2), as
/// [`StoreHandle::passkey_credential_rows`] reads it.
#[derive(Clone, PartialEq, Eq, serde::Deserialize)]
pub struct PasskeyCredentialRow {
    /// The passkey's name in rauthy.
    pub name: String,
    /// The raw credential id.
    pub credential_id: Vec<u8>,
    /// The COSE_Key bytes.
    pub cose_key: Vec<u8>,
    /// The COSE algorithm.
    pub alg: i64,
    /// When the proxy recorded it, unix seconds.
    pub captured_at: i64,
}

impl std::fmt::Debug for PasskeyCredentialRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasskeyCredentialRow")
            .field("name", &self.name)
            .field("alg", &self.alg)
            .field("captured_at", &self.captured_at)
            .finish_non_exhaustive()
    }
}

/// Ensure that the chassis-managed tables for spec 043 exist, and spec
/// 055's passkey credentials and spec 075's check table beside them.
///
/// # Errors
///
/// The mapped store error if creating any table fails.
pub async fn ensure_chassis_tables(handle: &StoreHandle) -> Result<(), Error> {
    for sql in [
        REVOCATION_JTI_TABLE_SQL,
        REVOCATION_SUB_TABLE_SQL,
        REVOCATION_FLOOR_TABLE_SQL,
        UPGRADE_TRANSITION_TABLE_SQL,
        PASSKEY_CREDENTIALS_TABLE_SQL,
        crate::schema_guard::GUARD_TABLE_SQL,
    ] {
        handle.execute(sql, vec![]).await?;
    }
    Ok(())
}

#[derive(serde::Deserialize)]
struct RevokedAt {
    revoked_at: i64,
}

impl RevokedAt {
    fn seconds(&self) -> u64 {
        u64::try_from(self.revoked_at).unwrap_or(0)
    }
}

/// Seconds as SQLite's signed integer; a value beyond it is refused rather
/// than wrapped.
fn sql_seconds(seconds: u64) -> Result<i64, Error> {
    i64::try_from(seconds).map_err(|_| {
        Error::Validation(format!("{seconds} seconds does not fit a revocation table"))
    })
}

/// The running hiqlite node. Owns the lifecycle; hands out [`StoreHandle`]s.
///
/// Every way out of a program that opened the node must pass through
/// [`Store::shutdown`], or hiqlite's unclean-stop marker stays on disk and
/// the next open refuses (spec 048 B-1). [`Store::run`] is the scope that
/// guarantees it; dropping a node-owning `Store` that was never shut down
/// says so on stderr, and that is all a synchronous `Drop` can do.
pub struct Store {
    handle: StoreHandle,
    cfg: StoreConfig,
    /// Set by the first [`Store::shutdown`], whatever it answered: from
    /// then on hiqlite's own task finishes the sequence (spec 043 B-9).
    shut: std::sync::atomic::AtomicBool,
}

/// A cheap clone of the store's client, held by every other crate.
#[derive(Clone)]
pub struct StoreHandle {
    client: Client,
    has_s3: bool,
    /// Set when this handle is a client attached to a node another process
    /// runs (spec 032 B-5): the node's id, for the leader question.
    attached: Option<Attached>,
    /// The local node's backup directory, which the local listing reads
    /// (spec 011 D-15); `None` for a pure client, which has none.
    backup_dir: Option<std::path::PathBuf>,
    /// The size a single parameter is refused above (spec 016 B-2). Set from
    /// [`crate::MAX_VALUE_BYTES`] at open and lowered, never raised, by
    /// [`StoreHandle::with_max_value_bytes`].
    pub(crate) max_value_bytes: usize,
    /// This process's notify channel (spec 012 B-3, spec 053 B-7): every
    /// clone of the handle shares it, and nothing it carries leaves the
    /// process.
    pub(crate) notify: crate::notify::Channel,
    /// The schema check every write of this handle carries (spec 075 B-2);
    /// `None` for the chassis's own handles.
    pub(crate) guard: Option<crate::schema_guard::SchemaGuard>,
    /// A ceiling on the limits below for this handle; see
    /// [`StoreHandle::with_wait_limit`].
    pub(crate) wait_limit: Duration,
}

/// How long a write to the cache group may take, whole (spec 012 D-14,
/// D-15): what hiqlite allows one on the node that leads. On a node that does
/// not lead, hiqlite hands the write to a task that may not be reading, and
/// sets no limit on that step.
pub(crate) const CACHE_WRITE_LIMIT: Duration = Duration::from_secs(30);

/// How long a consistent read may take, whole (spec 011 D-17): what hiqlite
/// allows its answer. Every node, the leading one too, hands the read over
/// first, and hiqlite sets no limit on that step.
pub(crate) const CONSISTENT_READ_LIMIT: Duration = Duration::from_secs(120);

/// How long a cache read may take through an attached handle, whole (spec 012
/// D-16). Such a handle has no replica of its own and hands the read over like
/// a consistent one. A node's own read has no limit.
const ATTACHED_READ_LIMIT: Duration = Duration::from_secs(120);

/// What an attached handle knows about the node it reaches: the node's
/// identity when it is this replica's own node, and nothing when the handle
/// is a pure client of the cluster.
#[derive(Clone, Debug)]
struct Attached {
    local: Option<LocalNode>,
}

#[derive(Clone, Debug)]
struct LocalNode {
    node_id: u64,
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for StoreHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoreHandle")
    }
}

impl Store {
    /// Start the app's hiqlite node and await the Raft election.
    ///
    /// Starts the `Sqlite` and `Cache` groups under `cfg.data_dir`, bound
    /// to `cfg.raft_addr` and `cfg.api_addr`, as a single voter unless
    /// `cfg.nodes` lists peers, with the keys from `cfg.secrets`.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when `data_dir` is, or lies inside, rauthy's
    /// directory, when the secrets are malformed, or when the engine does not
    /// refuse to load an extension (spec 016 B-4); [`Error::Io`] or
    /// [`Error::Upstream`] when the node fails to start.
    pub async fn open(cfg: &StoreConfig) -> Result<Self, Error> {
        cfg.check_data_dir()?;
        refuse_unclean_marker(&cfg.data_dir)?;
        let node_config = node_config(cfg).await?;
        // Spec 076: none of the three waits has a limit, so an open that
        // takes long says on standard error what it waits for.
        let mut waiting = PeerWait::new(cfg, |line| eprintln!("{line}"));
        let client = waiting
            .start(hiqlite::start_node_with_cache::<Cache>(node_config))
            .await
            .map_err(map)?;
        waiting
            .group("database", client.wait_until_healthy_db(), || {
                client.is_healthy_db()
            })
            .await;
        waiting
            .group("cache", client.wait_until_healthy_cache(), || {
                client.is_healthy_cache()
            })
            .await;
        waiting.done();
        let handle = StoreHandle {
            client,
            has_s3: cfg.s3.is_some(),
            attached: None,
            backup_dir: Some(cfg.backup_dir()),
            max_value_bytes: blob::MAX_VALUE_BYTES,
            notify: crate::notify::Channel::new(),
            guard: None,
            wait_limit: Duration::MAX,
        };
        if let Err(refused) = blob::assert_extensions_refused(&handle).await {
            // The node is already up and this process must not run: stop the
            // Raft it just started rather than leaving it serving.
            let _ = handle.client.shutdown().await;
            return Err(refused);
        }
        // Spec 048 B-5: every failure after the node started stops it first.
        if let Err(failed) = ensure_chassis_tables(&handle).await {
            let _ = handle.client.shutdown().await;
            return Err(failed);
        }
        Ok(Self {
            handle,
            cfg: cfg.clone(),
            shut: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Attach to the node another process of this deployment already runs
    /// at `cfg.api_addr`, as a client (spec 032 B-5).
    ///
    /// Nothing is started and no data directory is opened: `rahi backup`
    /// inside a replica whose `serve` holds the node reaches it this way.
    /// The handle answers [`StoreHandle::is_leader`] from the cluster's
    /// Raft metrics and [`StoreHandle::backup_list_local`] from
    /// `cfg.backup_dir()` on this replica's own volume.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the node does not answer.
    pub async fn attach(cfg: &StoreConfig) -> Result<Self, Error> {
        cfg.check_data_dir()?;
        let dial = if cfg.api_addr.ip().is_unspecified() {
            std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, cfg.api_addr.port()))
        } else {
            cfg.api_addr
        };
        let local = LocalNode {
            node_id: cfg.node_id,
        };
        Self::client(cfg, vec![dial.to_string()], Some(local)).await
    }

    /// Reach the cluster as a pure client through the API addresses of
    /// `cfg.nodes` (spec 032 B-6): a process with no volume and no node of
    /// its own, such as the migration Job that runs the new image before a
    /// rollout. hiqlite routes every write to the leader, so the handle
    /// answers [`StoreHandle::is_leader`] with `true`; it has no local
    /// backup directory, so [`StoreHandle::backup_list_local`] is
    /// [`Error::Config`].
    ///
    /// # Errors
    ///
    /// [`Error::Config`] when `cfg.nodes` is empty; [`Error::Upstream`]
    /// when no node answers.
    pub async fn connect(cfg: &StoreConfig) -> Result<Self, Error> {
        if cfg.nodes.is_empty() {
            return Err(Error::Config(
                "connecting as a client needs the peer list; none is configured".to_owned(),
            ));
        }
        let addrs = cfg.nodes.iter().map(|p| p.api_addr.clone()).collect();
        Self::client(cfg, addrs, None).await
    }

    async fn client(
        cfg: &StoreConfig,
        addrs: Vec<String>,
        local: Option<LocalNode>,
    ) -> Result<Self, Error> {
        // hiqlite 0.17.0 installs rustls's process-wide crypto provider only
        // when it starts a node; a process that is only a client (an
        // attached verb, the migration Job) would panic on its first
        // request without one. A provider already installed is kept.
        let _ = hiqlite::tls::default_crypto_provider().install_default();
        let client = Client::remote(
            addrs,
            false,
            false,
            cfg.secrets.secret_api.clone(),
            false,
            None,
            None,
        )
        .await
        .map_err(map)?;
        let handle = StoreHandle {
            client,
            has_s3: cfg.s3.is_some(),
            backup_dir: local.as_ref().map(|_| cfg.backup_dir()),
            attached: Some(Attached { local }),
            max_value_bytes: blob::MAX_VALUE_BYTES,
            notify: crate::notify::Channel::new(),
            guard: None,
            wait_limit: Duration::MAX,
        };
        handle.health().await?;
        Ok(Self {
            handle,
            cfg: cfg.clone(),
            shut: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// Whether this store is a client attached to a node another process
    /// runs, rather than the node itself.
    #[must_use]
    pub fn is_attached(&self) -> bool {
        self.handle.attached.is_some()
    }

    /// A clone of the client for another crate.
    #[must_use]
    pub fn handle(&self) -> StoreHandle {
        self.handle.clone()
    }

    /// The configuration this store was opened with.
    #[must_use]
    pub fn config(&self) -> &StoreConfig {
        &self.cfg
    }

    /// Stop the node. Idempotent from hiqlite's side. An attached client
    /// has no node to stop and drops its connections instead.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when hiqlite reports a shutdown failure.
    pub async fn shutdown(&self) -> Result<(), Error> {
        if self.is_attached() {
            return Ok(());
        }
        self.shut.store(true, std::sync::atomic::Ordering::Relaxed);
        self.handle.client.shutdown().await.map_err(map)
    }
}

impl Drop for Store {
    /// The safety net of spec 048 B-6, and only that: shutting the node down
    /// is async and a `Drop` is not, so a node-owning store dropped without
    /// [`Store::shutdown`] is named on stderr and nothing else happens.
    fn drop(&mut self) {
        if !self.is_attached() && !self.shut.load(std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "rahi-store: the store at {} was dropped without Store::shutdown; its node runs \
                 until the process ends and then leaves hiqlite's unclean-stop marker, which \
                 makes the next open refuse. Use Store::run, or shut the store down on every \
                 path (spec 048)",
                self.cfg.data_dir.display()
            );
        }
    }
}

impl std::ops::Deref for Store {
    type Target = StoreHandle;

    fn deref(&self) -> &Self::Target {
        &self.handle
    }
}

impl StoreHandle {
    /// This handle, with no store call of it that has a limit allowed more
    /// than `limit`. It only lowers: a longer `limit` changes nothing.
    ///
    /// It covers [`Self::query_consistent`], [`Self::counter_add`],
    /// [`Self::kv_put`], [`Self::kv_del`] and [`Self::lease`], and on an
    /// attached handle also [`Self::kv_get`] and [`Self::counter_get`]. A call
    /// ended by it is an error [`crate::is_timeout`] recognises.
    #[must_use]
    pub fn with_wait_limit(&self, limit: Duration) -> Self {
        let mut lowered = self.clone();
        lowered.wait_limit = lowered.wait_limit.min(limit);
        lowered
    }

    /// A cache read: hiqlite answers it from this node's own replica, or
    /// through the node an attached handle reaches; only the second has a
    /// limit.
    pub(crate) async fn cache_read<T>(
        &self,
        what: &str,
        read: impl Future<Output = Result<T, hiqlite::Error>>,
    ) -> Result<T, Error> {
        if self.attached.is_none() {
            return read.await.map_err(map);
        }
        within(ATTACHED_READ_LIMIT.min(self.wait_limit), what, read).await
    }

    pub(crate) fn client(&self) -> &Client {
        &self.client
    }

    pub(crate) fn has_s3(&self) -> bool {
        self.has_s3
    }

    /// Both Raft groups report healthy.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Upstream`] reporting "recovering" while hiqlite is in
    /// startup recovery (spec 043 D-15), or the mapped error of whichever
    /// group is unhealthy.
    pub async fn health(&self) -> Result<(), Error> {
        // A replaying node can already know its leader, so `is_healthy_*`
        // may answer Ok mid-replay: the replay latch is read first (spec 043
        // D-15). A remote client has no local replay to report and answers
        // Err, which leaves the decision to the health checks below.
        for replay_done in [
            self.client.is_startup_replay_done_db(),
            self.client.is_startup_replay_done_cache(),
        ] {
            if matches!(replay_done, Ok(false)) {
                return Err(map(hiqlite::Error::Unavailable(
                    "applying startup log".into(),
                )));
            }
        }
        self.client.is_healthy_db().await.map_err(map)?;
        self.client.is_healthy_cache().await.map_err(map)
    }

    /// Whether this node is healthy and ready to accept work.
    ///
    /// Reports "recovering" rather than "down" while startup recovery is in
    /// progress (spec 043 D-15), and accepts no work before recovery completes.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] reporting "recovering: ..." if still applying logs,
    /// or the underlying error if a Raft group is down.
    pub async fn is_healthy(&self) -> Result<(), Error> {
        self.health().await
    }

    /// Read the durable revocation floor in whole seconds, if any has been set (spec 043 B-6b).
    ///
    /// # Errors
    ///
    /// The mapped store error on query failure.
    pub async fn revocation_floor(&self) -> Result<Option<u64>, Error> {
        #[derive(serde::Deserialize)]
        struct FloorRow {
            before: i64,
        }
        // Through the leader: a read that fails is an error, never an
        // empty answer that would admit.
        let rows: Vec<FloorRow> = self
            .query_consistent(
                "SELECT before FROM rahi_revocation_floor WHERE id = 'default'",
                vec![],
            )
            .await?;
        Ok(rows.first().and_then(|r| {
            if r.before >= 0 {
                Some(r.before as u64)
            } else {
                None
            }
        }))
    }

    /// Raise the durable revocation floor to `before` seconds, only if `before`
    /// is higher than the current floor (spec 043 B-6b).
    ///
    /// # Errors
    ///
    /// The mapped store error on execute failure.
    pub async fn raise_revocation_floor(&self, before: u64) -> Result<(), Error> {
        self.execute(
            "INSERT INTO rahi_revocation_floor (id, before) VALUES ('default', ?1) \
             ON CONFLICT(id) DO UPDATE SET before = MAX(before, excluded.before)",
            vec![Value::from(sql_seconds(before)?)],
        )
        .await?;
        Ok(())
    }

    /// Record a `jti` revocation at `revoked_at` (spec 043 B-6). A second
    /// revocation of the same `jti` keeps the first row; no row is ever
    /// deleted (043 D-10).
    ///
    /// # Errors
    ///
    /// The mapped store error when the write is refused.
    pub async fn record_jti_revocation(&self, jti: &str, revoked_at: u64) -> Result<(), Error> {
        self.execute(
            "INSERT INTO rahi_revocation_jti (jti, revoked_at) VALUES (?1, ?2) \
             ON CONFLICT(jti) DO NOTHING",
            vec![
                Value::from(jti.to_owned()),
                Value::from(sql_seconds(revoked_at)?),
            ],
        )
        .await
        .map(|_| ())
    }

    /// Record a subject revocation at `revoked_at` (spec 043 B-6): its
    /// `revoked_at` only rises, so a later revocation covers every token an
    /// earlier one did.
    ///
    /// # Errors
    ///
    /// The mapped store error when the write is refused.
    pub async fn record_subject_revocation(&self, sub: &str, revoked_at: u64) -> Result<(), Error> {
        self.execute(
            "INSERT INTO rahi_revocation_sub (sub, revoked_at) VALUES (?1, ?2) \
             ON CONFLICT(sub) DO UPDATE SET revoked_at = MAX(revoked_at, excluded.revoked_at)",
            vec![
                Value::from(sub.to_owned()),
                Value::from(sql_seconds(revoked_at)?),
            ],
        )
        .await
        .map(|_| ())
    }

    /// Record the passkey credential rauthy accepted for `sub` under `name`
    /// (spec 055 B-2). A later one under the same name replaces it, as
    /// rauthy does.
    ///
    /// # Errors
    ///
    /// The mapped store error when the write is refused.
    pub async fn record_passkey_credential(
        &self,
        sub: &str,
        name: &str,
        credential_id: &[u8],
        cose_key: &[u8],
        alg: i64,
        captured_at: i64,
    ) -> Result<(), Error> {
        self.execute(
            "INSERT INTO rahi_passkey_credentials \
             (sub, name, credential_id, cose_key, alg, captured_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(sub, name) DO UPDATE SET \
             credential_id = excluded.credential_id, cose_key = excluded.cose_key, \
             alg = excluded.alg, captured_at = excluded.captured_at",
            vec![
                Value::from(sub.to_owned()),
                Value::from(name.to_owned()),
                Value::Blob(credential_id.to_vec()),
                Value::Blob(cose_key.to_vec()),
                Value::from(alg),
                Value::from(captured_at),
            ],
        )
        .await
        .map(|_| ())
    }

    /// Every passkey credential recorded for `sub`, by name (spec 055 B-4).
    /// Read through the leader, so a failing read is an error and never an
    /// empty answer, and a just-recorded credential is never hidden.
    ///
    /// # Errors
    ///
    /// The mapped store error when the table cannot be read.
    pub async fn passkey_credential_rows(
        &self,
        sub: &str,
    ) -> Result<Vec<PasskeyCredentialRow>, Error> {
        self.query_consistent(
            "SELECT name, credential_id, cose_key, alg, captured_at \
             FROM rahi_passkey_credentials WHERE sub = ?1 ORDER BY name",
            vec![Value::from(sub.to_owned())],
        )
        .await
    }

    /// When `jti` was revoked, if it was (spec 043 B-6). Read through the
    /// leader, so a read that fails is an error and never an empty answer.
    ///
    /// # Errors
    ///
    /// The mapped store error when the table cannot be read.
    pub async fn jti_revoked_at(&self, jti: &str) -> Result<Option<u64>, Error> {
        let rows: Vec<RevokedAt> = self
            .query_consistent(
                "SELECT revoked_at FROM rahi_revocation_jti WHERE jti = ?1",
                vec![Value::from(jti.to_owned())],
            )
            .await?;
        Ok(rows.first().map(RevokedAt::seconds))
    }

    /// When `sub` was last revoked, if it was (spec 043 B-6).
    ///
    /// # Errors
    ///
    /// The mapped store error when the table cannot be read.
    pub async fn subject_revoked_at(&self, sub: &str) -> Result<Option<u64>, Error> {
        let rows: Vec<RevokedAt> = self
            .query_consistent(
                "SELECT revoked_at FROM rahi_revocation_sub WHERE sub = ?1",
                vec![Value::from(sub.to_owned())],
            )
            .await?;
        Ok(rows.first().map(RevokedAt::seconds))
    }

    /// How many revocation rows each table holds, `(jti, sub)`: what
    /// `rahi_revocation_rows{kind}` reports (spec 043 B-6 (i)).
    ///
    /// # Errors
    ///
    /// The mapped store error when a table cannot be read.
    pub async fn revocation_rows(&self) -> Result<(u64, u64), Error> {
        #[derive(serde::Deserialize)]
        struct Count {
            n: i64,
        }
        let count = |rows: Vec<Count>| rows.first().map_or(0, |c| u64::try_from(c.n).unwrap_or(0));
        let jti: Vec<Count> = self
            .query_consistent("SELECT COUNT(*) AS n FROM rahi_revocation_jti", vec![])
            .await?;
        let sub: Vec<Count> = self
            .query_consistent("SELECT COUNT(*) AS n FROM rahi_revocation_sub", vec![])
            .await?;
        Ok((count(jti), count(sub)))
    }

    /// T3 of spec 043 B-4, in one `txn`: upsert the transition row at
    /// `floored` and raise the floor to `instant`, which only rises.
    ///
    /// # Errors
    ///
    /// The mapped store error when the transaction fails.
    pub async fn record_transition_floor(&self, id: &str, instant: u64) -> Result<(), Error> {
        let at = sql_seconds(instant)?;
        self.txn(vec![
            Statement {
                sql: "INSERT INTO rahi_upgrade_transition (id, instant, state) \
                      VALUES (?1, ?2, 'floored') \
                      ON CONFLICT(id) DO UPDATE SET state = 'floored'"
                    .to_owned(),
                params: vec![Value::from(id.to_owned()), Value::from(at)],
            },
            Statement {
                sql: "INSERT INTO rahi_revocation_floor (id, before) VALUES ('default', ?1) \
                      ON CONFLICT(id) DO UPDATE SET before = MAX(before, excluded.before)"
                    .to_owned(),
                params: vec![Value::from(at)],
            },
        ])
        .await
        .map(|_| ())
    }

    /// Whether this node currently leads the SQL group. An attached handle
    /// asks the cluster's metrics, because a remote client leads nothing.
    pub async fn is_leader(&self) -> bool {
        match &self.attached {
            None => self.client.is_leader_db(),
            Some(Attached { local: None }) => true,
            Some(Attached { local: Some(node) }) => match self.client.metrics_db().await {
                Ok(metrics) => metrics.current_leader == Some(node.node_id),
                Err(_) => false,
            },
        }
    }

    /// The local node's backup directory, or `None` for a pure client.
    pub(crate) fn backup_dir(&self) -> Option<&std::path::Path> {
        self.backup_dir.as_deref()
    }

    /// One statement, one write.
    ///
    /// # Errors
    ///
    /// [`Error::Validation`] for a bad statement or a parameter above
    /// [`Self::max_value_bytes`], [`Error::Conflict`] for a constraint
    /// violation, [`Error::Upstream`] for a Raft failure.
    pub async fn execute(
        &self,
        sql: impl Into<Cow<'static, str>>,
        values: Vec<Value>,
    ) -> Result<ExecuteResult, Error> {
        let sql = sql.into();
        blob::check_values(&values, self.max_value_bytes)?;
        crate::txn_size::check_statement(&sql, &values)?;
        if let Some(guard) = &self.guard {
            let statement = Statement::with_params(sql, values);
            let results = guard
                .submit(self, vec![statement], map_one_statement)
                .await?;
            return results
                .first()
                .copied()
                .map(ExecuteResult::from_rows)
                .ok_or_else(|| Error::Integrity("a guarded write got no result".to_owned()));
        }
        self.client
            .execute(sql, params(values))
            .await
            .map(ExecuteResult::from_rows)
            .map_err(map)
    }

    /// A batch as one Raft operation inside one SQLite transaction.
    ///
    /// Either every statement lands or none does: a failing statement rolls
    /// the batch back and surfaces as the error. This is the write path for
    /// anything with an invariant.
    ///
    /// # Errors
    ///
    /// The first failing statement's error, mapped; the batch is rolled
    /// back. An empty batch, or a parameter above [`Self::max_value_bytes`]
    /// in any statement, is [`Error::Validation`] and submits nothing.
    pub async fn txn(&self, statements: Vec<Statement>) -> Result<Vec<ExecuteResult>, Error> {
        if statements.is_empty() {
            return Err(Error::Validation(
                "txn needs at least one statement".to_owned(),
            ));
        }
        blob::check_statements(&statements, self.max_value_bytes)?;
        crate::txn_size::check_transaction(&statements)?;
        let results = match &self.guard {
            Some(guard) => guard.submit(self, statements, map).await?,
            None => self.submit(statements, map).await?,
        };
        Ok(results.into_iter().map(ExecuteResult::from_rows).collect())
    }

    /// One transaction, as given: no bound is checked and no guard is asked.
    pub(crate) async fn submit(
        &self,
        statements: Vec<Statement>,
        map: fn(hiqlite::Error) -> Error,
    ) -> Result<Vec<usize>, Error> {
        let queries: Vec<(String, hiqlite::Params)> = statements
            .into_iter()
            .map(Statement::into_hiqlite)
            .collect();
        let results = self.client.txn(queries).await.map_err(map)?;
        results.into_iter().map(|r| r.map_err(map)).collect()
    }

    /// Read the local replica.
    ///
    /// Right for lists, details, and controller scans. Not for admission or
    /// the chain head: those state their need with [`Self::query_consistent`].
    ///
    /// # Errors
    ///
    /// [`Error::Validation`] for a bad statement or a row that does not fit
    /// `T`.
    pub async fn query<T>(
        &self,
        sql: impl Into<Cow<'static, str>>,
        values: Vec<Value>,
    ) -> Result<Vec<T>, Error>
    where
        T: DeserializeOwned + Send + 'static,
    {
        self.client.query_as(sql, params(values)).await.map_err(map)
    }

    /// Read through the leader, after a quorum has applied every current log.
    ///
    /// Expensive: a network round-trip and a Raft pause. Right for admission
    /// and the chain head, where a stale read would be a wrong decision.
    ///
    /// # Errors
    ///
    /// [`Error::Validation`] for a bad statement or a row that does not fit
    /// `T`; [`Error::Upstream`] when the leader cannot be reached, or does not
    /// answer within 120 seconds. An error is never an empty result: a caller
    /// that asks whether something was revoked must refuse on it.
    pub async fn query_consistent<T>(
        &self,
        sql: impl Into<Cow<'static, str>>,
        values: Vec<Value>,
    ) -> Result<Vec<T>, Error>
    where
        T: DeserializeOwned,
    {
        let read =
            self.client
                .query_consistent(sql, params(values), hiqlite::ReadPolicy::ReadIndex);
        let limit = CONSISTENT_READ_LIMIT.min(self.wait_limit);
        let rows = within(limit, "a consistent read", read).await?;
        rows.into_iter().map(owned_row_to).collect()
    }
}

/// Spec 053 B-14: hiqlite 0.17.0 without `auto-heal` (048 D-3) panics
/// inside `start_node*` when its unclean-stop marker is present. Refuse
/// before starting the node instead, leaving the marker in place, and name
/// 048 B-8's operator procedure.
fn refuse_unclean_marker(data_dir: &std::path::Path) -> Result<(), Error> {
    let marker = data_dir.join("state_machine").join("lock");
    if marker.exists() {
        return Err(Error::Io(format!(
            "the app store at {} did not stop cleanly (hiqlite's unclean-stop marker {} is \
             present; spec 053 B-14); with no process on the volume, move state_machine/db and \
             state_machine/lock aside and start again (spec 048 B-8), or restore a backup",
            data_dir.display(),
            marker.display()
        )));
    }
    Ok(())
}

/// How the raft log reaches the disk (spec 053 B-16, amending 044 D-11).
///
/// Every topology syncs each append before it is acknowledged
/// (`Immediate`): only that mode flushes before openraft's callback, so an
/// acknowledged write's log entry is on disk before the answer. A single
/// voter no longer keeps `ImmediateAsync`; a power loss under it could lose
/// a write the caller was told is recorded.
const fn wal_sync(_cfg: &StoreConfig) -> hiqlite::LogSync {
    hiqlite::LogSync::Immediate
}

async fn node_config(cfg: &StoreConfig) -> Result<NodeConfig, Error> {
    let nodes = cfg
        .effective_nodes()
        .into_iter()
        .map(|p| Node {
            id: p.id,
            addr_raft: p.raft_addr,
            addr_api: p.api_addr,
        })
        .collect();
    let data_dir = cfg
        .data_dir
        .to_str()
        .ok_or_else(|| Error::Config("store data_dir is not valid UTF-8".to_owned()))?
        .to_owned();
    let secrets = &cfg.secrets;
    if secrets.enc_keys.keys.is_empty() {
        return Err(Error::Config(
            "store enc_keys must hold at least one key".to_owned(),
        ));
    }
    if !secrets
        .enc_keys
        .keys
        .iter()
        .any(|k| k.id == secrets.enc_keys.active)
    {
        return Err(Error::Config(format!(
            "store enc_keys.active {:?} names no key in the set",
            secrets.enc_keys.active
        )));
    }
    if let Some(bad) = secrets.enc_keys.keys.iter().find(|k| k.key.len() != 32) {
        return Err(Error::Config(format!(
            "store enc key {:?} is not 32 bytes",
            bad.id
        )));
    }

    let mut node_config = NodeConfig {
        node_id: cfg.node_id,
        nodes,
        listen_addr_api: Cow::Owned(cfg.api_addr.ip().to_string()),
        listen_addr_raft: Cow::Owned(cfg.raft_addr.ip().to_string()),
        data_dir: Cow::Owned(data_dir),
        secret_raft: secrets.secret_raft.clone(),
        secret_api: secrets.secret_api.clone(),
        backup_keep_for_local: std::time::Duration::from_secs(
            u64::from(cfg.backup_keep_days) * 86_400,
        ),
        wal_sync: wal_sync(cfg),
        wal_size: crate::txn_size::WAL_SIZE,
        ..NodeConfig::default()
    };
    node_config.enc_keys.enc_key_active = secrets.enc_keys.active.clone();
    node_config.enc_keys.enc_keys = secrets
        .enc_keys
        .keys
        .iter()
        .map(|k| (k.id.clone(), k.key.clone()))
        .collect();
    if let Some(s3) = &cfg.s3 {
        node_config.s3_config = Some(
            hiqlite::s3::S3Config::new(
                &s3.endpoint,
                s3.bucket.clone(),
                s3.region.clone(),
                s3.access_key.clone(),
                s3.secret_key.clone(),
                s3.path_style,
            )
            .await
            .map_err(map)?,
        );
    }
    node_config.is_valid().map_err(map)?;
    Ok(node_config)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::config::{EncKey, EncKeys, Peer, StoreSecrets};

    fn cfg(nodes: Vec<Peer>) -> StoreConfig {
        StoreConfig {
            node_id: 1,
            nodes,
            data_dir: std::path::PathBuf::from("/tmp/rahi-wal-sync"),
            raft_addr: "127.0.0.1:8400".parse().unwrap(),
            api_addr: "127.0.0.1:8300".parse().unwrap(),
            secrets: StoreSecrets {
                secret_raft: "raft-secret-0123456789".to_owned(),
                secret_api: "api-secret-0123456789".to_owned(),
                enc_keys: EncKeys {
                    active: "test".to_owned(),
                    keys: vec![EncKey {
                        id: "test".to_owned(),
                        key: vec![7u8; 32],
                    }],
                },
            },
            backup_keep_days: 1,
            s3: None,
        }
    }

    fn peer(id: u64) -> Peer {
        Peer {
            id,
            raft_addr: format!("rahi-{}.rahi:8400", id - 1),
            api_addr: format!("rahi-{}.rahi:8300", id - 1),
        }
    }

    /// Spec 053 FR-012: every topology syncs each append before it is
    /// acknowledged (B-16).
    #[tokio::test]
    async fn wal_sync_is_immediate_for_one_two_and_three_peers() {
        for peers in [
            vec![peer(1)],
            vec![peer(1), peer(2)],
            vec![peer(1), peer(2), peer(3)],
        ] {
            let config = node_config(&cfg(peers)).await.unwrap();
            assert!(matches!(config.wal_sync, hiqlite::LogSync::Immediate));
        }
        let single = node_config(&cfg(Vec::new())).await.unwrap();
        assert!(matches!(single.wal_sync, hiqlite::LogSync::Immediate));
    }
}
