//! The cache group, which is derived state (spec 012 B-6, constitution IX).
//!
//! Rate limits, session lookups, and memoised reads belong here; nothing
//! whose loss changes a decision does. Every value in this module lives in
//! hiqlite's cache Raft group, whose state machine is memory-resident and
//! whose entries expire on their own TTL, vanish when the cache is cleared,
//! and are not restored by a restore. hiqlite 0.14 does replay the cache log
//! at startup, so a value can outlive the process (spec 012 D-6), but that is
//! an implementation detail of the dependency and never a guarantee to build
//! on: the application rebuilds what it needs on demand. Lock state lives in
//! the same group, which is why a fencing token is minted from the SQL group
//! instead (see [`crate::lock`]).
//!
//! The KV codec is this module's own, self-describing form rather than
//! hiqlite's positional one (spec 012 D-11). hiqlite's typed `put`/`get`
//! serialise a value positionally, which cannot survive a field that a serde
//! attribute omits: a `skip_serializing_if` field that is absent shifts every
//! byte after it, so the next read mis-decodes and, on a length prefix,
//! panics with a capacity overflow. A `rahi_types::Principal` with no `email`
//! claim did exactly that (spec 051 D-8). This module instead serialises each
//! value to self-describing bytes and stores them through `put_bytes`, and on
//! read pulls the raw bytes through `get_bytes` and decodes them here, so an
//! optional field that is absent round-trips and a value that does not decode
//! reads as absent rather than faulting the request.

use std::time::Duration;

use rahi_types::Error;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::within;
use crate::store::{CACHE_WRITE_LIMIT, Cache, StoreHandle};

impl StoreHandle {
    /// Put a value in the KV cache, optionally expiring in `ttl_secs`.
    ///
    /// Not durable: the value is gone after a restart and may be gone before
    /// it, because the group is memory-resident.
    ///
    /// The value is stored in this module's self-describing form, not
    /// hiqlite's positional one, so an optional field a serde attribute omits
    /// survives the round-trip (spec 012 D-11). It is stored under a reserved
    /// key prefix, so a build with this form and one before it never read each
    /// other's bytes for the same key (spec 012 D-12).
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group refuses the write, or does
    /// not answer within 30 seconds;
    /// [`Error::Integrity`] when the value cannot be serialised or `key`
    /// begins with the reserved prefix.
    pub async fn kv_put<V>(&self, key: &str, value: &V, ttl_secs: Option<u32>) -> Result<(), Error>
    where
        V: Serialize,
    {
        let stored = stored_key(key)?;
        let bytes = serde_json::to_vec(value)
            .map_err(|err| Error::Integrity(format!("cache value does not serialise: {err}")))?;
        let write = self
            .client()
            .put_bytes(Cache::Kv, stored, bytes, ttl_secs.map(i64::from));
        within(self.cache_write_limit(), "a cache write", write).await
    }

    /// Read a value from the KV cache. `None` means absent or expired, which
    /// a caller treats as "rebuild it", never as "it does not exist".
    ///
    /// The value is read from the reserved key `kv_put` wrote, so this build
    /// reads only values stored in its own form (spec 012 D-12); a build
    /// before this form stored under the bare key and the two never meet. A
    /// stored value that still does not decode into `V` reads as `None`, never
    /// an error (spec 012 D-11): the cache is derived state, so a partial or
    /// unexpected value is rebuilt rather than failing the request. The raw
    /// bytes are pulled through `get_bytes` so hiqlite does not decode them on
    /// the way out.
    ///
    /// This read is fail-open on an undecodable value: `None` must be the
    /// cautious answer for the caller. A value that caches a restricting fact
    /// (a denial, a lockout, a consumed nonce or replay marker) must not read
    /// absence as permission; such a caller needs a strict read that returns
    /// the error, which this helper is not. No caller caches such a fact
    /// today (spec 012 D-11).
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group cannot be reached, or, through
    /// an attached handle, when no node answers within 120 seconds;
    /// [`Error::Integrity`] when `key` begins with the reserved prefix.
    pub async fn kv_get<V>(&self, key: &str) -> Result<Option<V>, Error>
    where
        V: DeserializeOwned,
    {
        let read = self.client().get_bytes(Cache::Kv, stored_key(key)?);
        let raw = self.cache_read("a cache read", read).await?;
        Ok(raw.as_deref().and_then(decode_cached::<V>))
    }

    /// Delete a value from the KV cache. Deleting an absent key is not an
    /// error.
    ///
    /// For a key the guard admits, both the reserved key this build writes and
    /// the bare key a build before the self-describing form used are deleted,
    /// so a value deleted now cannot reappear under the other name after a
    /// version change (spec 012 D-12). The reserved key goes first, both
    /// deletes are then attempted, and the first error, if any, is returned,
    /// so a failure on one of the two keys never leaves the other unattempted.
    /// A key that begins with the reserved prefix is refused before either
    /// delete; no value can have been stored under such a key, since `kv_put`
    /// refuses it too.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group refuses a delete, or does not
    /// answer one within 30 seconds;
    /// [`Error::Integrity`] when `key` begins with the reserved prefix.
    pub async fn kv_del(&self, key: &str) -> Result<(), Error> {
        let limit = self.cache_write_limit();
        let reserved = self.client().delete(Cache::Kv, stored_key(key)?);
        let reserved = within(limit, "a cache delete", reserved).await;
        let bare = self.client().delete(Cache::Kv, key.to_owned());
        let bare = within(limit, "a cache delete", bare).await;
        reserved.and(bare)
    }

    /// Add to a counter and return its new value. Atomic in the cache group,
    /// which is what makes it usable for a rate limit.
    ///
    /// Not durable: a restart resets the counter to absent, so a window in
    /// progress restarts with it.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group refuses the write, or does
    /// not answer within 30 seconds. The write may still be counted then.
    pub async fn counter_add(&self, key: &str, by: i64) -> Result<i64, Error> {
        let write = self.client().counter_add(Cache::Kv, key.to_owned(), by);
        within(self.cache_write_limit(), "a counter write", write).await
    }

    fn cache_write_limit(&self) -> Duration {
        CACHE_WRITE_LIMIT.min(self.wait_limit)
    }

    /// Read a counter. `None` means it has never been added to since the last
    /// restart.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group cannot be reached, or, through
    /// an attached handle, when no node answers within 120 seconds.
    pub async fn counter_get(&self, key: &str) -> Result<Option<i64>, Error> {
        let read = self.client().counter_get(Cache::Kv, key.to_owned());
        self.cache_read("a counter read", read).await
    }
}

/// The prefix the self-describing form reserves on a cache key (spec 012
/// D-12). A build before this form cannot read these values safely, so they
/// are stored under a name no such build ever wrote: the caller's key behind
/// this prefix. A build before this form reads and writes the bare key, so the
/// two never collide, and a value of one is never handed to the other.
const RESERVED_PREFIX: &str = "kv.json1:";

/// The key a self-describing value is stored and read under: the caller's key
/// behind [`RESERVED_PREFIX`].
///
/// # Errors
///
/// [`Error::Integrity`] when the caller's own key already begins with the
/// reserved prefix. No in-tree caller does: the only KV keys are the session
/// cache's `session:<id>` (spec 022), and this crate owns them. The guard
/// keeps an out-of-tree caller from constructing a key that could share a name
/// with a bare key a build before this form wrote.
fn stored_key(key: &str) -> Result<String, Error> {
    if key.starts_with(RESERVED_PREFIX) {
        return Err(Error::Integrity(format!(
            "cache key may not begin with the reserved prefix {RESERVED_PREFIX:?}"
        )));
    }
    Ok(format!("{RESERVED_PREFIX}{key}"))
}

/// Decode a cached value from its self-describing bytes, or `None`.
///
/// A value that does not decode is treated as absent, never an error and
/// never a panic: the cache is derived state and the caller rebuilds on a
/// miss. This is what keeps an upgrade safe (spec 012 D-11). hiqlite replays
/// the cache log at startup (spec 012 D-6), so a value an older build wrote in
/// its positional form can still be present; read as self-describing bytes it
/// does not parse and reads as absent, so the node re-mints rather than
/// faulting on a mis-aligned length prefix (the capacity-overflow panic of
/// spec 051 D-8).
fn decode_cached<V>(bytes: &[u8]) -> Option<V>
where
    V: DeserializeOwned,
{
    serde_json::from_slice(bytes).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use super::decode_cached;
    use crate::store::Cache;
    use rahi_types::Error;
    use serde::{Deserialize, Serialize};
    use std::time::Duration;

    /// A value whose optional field is omitted on the wire when absent: the
    /// shape of the spec 051 D-8 defect (`rahi_types::Principal.email`).
    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct Skipper {
        always: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maybe: Option<String>,
    }

    #[test]
    fn a_skipping_optional_round_trips_when_absent() {
        let present = Skipper {
            always: 7,
            maybe: Some("here".to_owned()),
        };
        let absent = Skipper {
            always: 7,
            maybe: None,
        };
        for value in [present, absent] {
            let bytes = serde_json::to_vec(&value).unwrap();
            assert_eq!(decode_cached::<Skipper>(&bytes), Some(value));
        }
    }

    #[test]
    fn an_undecodable_value_reads_as_absent_and_never_panics() {
        // A positional value from an older build, outright garbage, and an
        // empty value all read as absent. The all-ones slice is the shape of
        // a bincode length prefix that used to drive a capacity-overflow
        // panic when decoded positionally (spec 051 D-8).
        assert_eq!(decode_cached::<Skipper>(&[0xff; 16]), None);
        assert_eq!(decode_cached::<Skipper>(&[]), None);
        assert_eq!(decode_cached::<Skipper>(b"\x07\x00\x00\x00not-json"), None);
    }

    #[test]
    fn a_value_of_the_wrong_shape_reads_as_absent() {
        let bytes = serde_json::to_vec("a bare string").unwrap();
        assert_eq!(decode_cached::<Skipper>(&bytes), None);
    }

    #[test]
    fn the_stored_key_prefixes_an_ordinary_key_and_refuses_the_reserved_one() {
        use super::{RESERVED_PREFIX, stored_key};
        assert_eq!(
            stored_key("session:abc").unwrap(),
            format!("{RESERVED_PREFIX}session:abc")
        );
        // A bare key a build before this form wrote (`session:abc`) is never
        // the key this form reads (`kv.json1:session:abc`), so the two forms
        // cannot hand each other a value for the same caller key.
        assert_ne!(stored_key("session:abc").unwrap(), "session:abc");
        assert!(stored_key(&format!("{RESERVED_PREFIX}x")).is_err());
    }

    /// spec 012 D-12, proven where the cache client is reachable: bytes a build
    /// before the self-describing form wrote under the bare key are never what
    /// `kv_get` returns for that caller key, and `kv_del` removes the bare key
    /// as well. A unit test rather than an integration test so the bare key is
    /// written through the crate-internal client, with no public test-only
    /// surface shipped in the library.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_bare_key_value_is_never_returned_and_del_removes_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let store = crate::Store::open(&test_config(&dir.path().join("hiqlite")))
            .await
            .expect("single-voter node opens");
        let handle = store.handle();
        let client = handle.client();

        // A build before this form stored under the bare key. The bytes are
        // arbitrary and would not decode as the value below.
        client
            .put_bytes(Cache::Kv, "session:z".to_owned(), vec![0xff; 16], None)
            .await
            .expect("the bare write");
        assert!(
            client
                .get_bytes(Cache::Kv, "session:z".to_owned())
                .await
                .expect("the bare read")
                .is_some(),
            "the bare value is present to begin with"
        );

        // This build reads the reserved key, so it never returns the bare value.
        assert_eq!(
            handle
                .kv_get::<serde_json::Value>("session:z")
                .await
                .expect("a read"),
            None,
            "a value under the bare key is not returned for the caller key"
        );

        // This build's own value coexists under the reserved key.
        let value = serde_json::json!({ "sid": "z" });
        handle
            .kv_put("session:z", &value, None)
            .await
            .expect("a write");
        assert_eq!(
            handle
                .kv_get::<serde_json::Value>("session:z")
                .await
                .expect("a read"),
            Some(value)
        );

        // Deleting removes both names: the reserved value and the bare value.
        handle.kv_del("session:z").await.expect("a delete");
        assert_eq!(
            handle
                .kv_get::<serde_json::Value>("session:z")
                .await
                .expect("a read"),
            None
        );
        assert_eq!(
            client
                .get_bytes(Cache::Kv, "session:z".to_owned())
                .await
                .expect("the bare read"),
            None,
            "kv_del removed the bare key as well"
        );
    }

    /// A single-voter node in a temp directory on free ports, the shape
    /// `tests/common` uses, kept here so this unit test can reach the
    /// crate-internal cache client. The port allocator matches the workspace
    /// fixture (spec 011 D-13): a port from 20000..32000, process-id offset,
    /// claimed by an exclusive lock held until the process exits.
    fn test_config(data_dir: &std::path::Path) -> crate::StoreConfig {
        crate::StoreConfig {
            node_id: 1,
            nodes: Vec::new(),
            data_dir: data_dir.to_path_buf(),
            raft_addr: free_addr(),
            api_addr: free_addr(),
            secrets: crate::StoreSecrets {
                secret_raft: "raft-secret-for-tests-0000".to_owned(),
                secret_api: "api-secret-for-tests-00000".to_owned(),
                enc_keys: crate::EncKeys {
                    active: "test".to_owned(),
                    keys: vec![crate::EncKey {
                        id: "test".to_owned(),
                        key: vec![7u8; 32],
                    }],
                },
            },
            backup_keep_days: 1,
            s3: None,
        }
    }

    /// A client whose node has gone stops reading its requests. The first
    /// one takes the one place in hiqlite's channel, and every later one
    /// waits to hand its own over, which hiqlite does not limit.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn calls_nobody_reads_end_with_a_timeout() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let cfg = test_config(&dir.path().join("hiqlite"));
        // The node gets a runtime of its own, so that its sockets close with
        // it, as they do when a process ends.
        let (up_tx, up_rx) = tokio::sync::oneshot::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let node = std::thread::spawn({
            let cfg = cfg.clone();
            move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("a runtime");
                runtime.block_on(async {
                    let store = crate::Store::open(&cfg).await.expect("the node opens");
                    up_tx.send(()).expect("the test waits");
                    let _ = stop_rx.await;
                    store.shutdown().await.expect("the node stops");
                });
            }
        });
        up_rx.await.expect("the node is up");
        let client = crate::Store::attach(&cfg).await.expect("a client attaches");
        assert_eq!(client.counter_add("c", 1).await.expect("it counts"), 1);
        stop_tx.send(()).expect("the node waits");
        tokio::task::spawn_blocking(move || node.join())
            .await
            .expect("joined")
            .expect("the node ended");
        // Until the client has noticed, a write fails by itself.
        tokio::time::sleep(Duration::from_secs(3)).await;

        let short = client.with_wait_limit(Duration::from_secs(1));
        for round in 0..2 {
            let ended: Vec<(&str, Result<(), Error>)> =
                tokio::time::timeout(Duration::from_secs(60), async {
                    vec![
                        ("counter_add", short.counter_add("c", 1).await.map(drop)),
                        ("kv_put", short.kv_put("k", &1, None).await),
                        ("kv_del", short.kv_del("k").await),
                        ("lease", short.lease("l").await.map(drop)),
                        ("kv_get", short.kv_get::<i64>("k").await.map(drop)),
                        ("counter_get", short.counter_get("c").await.map(drop)),
                        (
                            "query_consistent",
                            short
                                .query_consistent::<serde_json::Value>("SELECT 1 AS n", vec![])
                                .await
                                .map(drop),
                        ),
                    ]
                })
                .await
                .unwrap_or_else(|_| panic!("round {round}: a call waits without a limit"));
            for (call, answer) in ended {
                let err = answer.expect_err("no node is left");
                assert!(crate::is_timeout(&err), "round {round}, {call}: {err}");
            }
        }
    }

    fn free_addr() -> std::net::SocketAddr {
        use std::fs::OpenOptions;
        use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::{Mutex, PoisonError};

        const FLOOR: u32 = 20_000;
        const SPAN: u32 = 12_000;
        static NEXT: AtomicU32 = AtomicU32::new(0);
        static HELD: Mutex<Vec<std::fs::File>> = Mutex::new(Vec::new());

        let dir = std::env::temp_dir().join("rahi-test-ports");
        std::fs::create_dir_all(&dir).expect("the port lock directory");
        let offset = std::process::id().wrapping_mul(7919) % SPAN;
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            assert!(
                n < SPAN,
                "every test port in {FLOOR}..{} is taken",
                FLOOR + SPAN
            );
            let port = u16::try_from(FLOOR + (offset + n) % SPAN).expect("a u16 port");
            let lock = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join(format!("{port}.lock")))
                .expect("a port lock file");
            // A child spawned while the probe was open can hold a copy of its
            // socket; such a port still answers after the probe is dropped.
            if lock.try_lock().is_ok()
                && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
                && TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err()
            {
                HELD.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(lock);
                return SocketAddr::from(([127, 0, 0, 1], port));
            }
        }
    }
}
