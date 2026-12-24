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

use rahi_types::Error;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::map;
use crate::store::{Cache, StoreHandle};

impl StoreHandle {
    /// Put a value in the KV cache, optionally expiring in `ttl_secs`.
    ///
    /// Not durable: the value is gone after a restart and may be gone before
    /// it, because the group is memory-resident.
    ///
    /// The value is stored in this module's self-describing form, not
    /// hiqlite's positional one, so an optional field a serde attribute omits
    /// survives the round-trip (spec 012 D-11).
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group refuses the write;
    /// [`Error::Integrity`] when the value cannot be serialised.
    pub async fn kv_put<V>(&self, key: &str, value: &V, ttl_secs: Option<u32>) -> Result<(), Error>
    where
        V: Serialize,
    {
        let bytes = serde_json::to_vec(value)
            .map_err(|err| Error::Integrity(format!("cache value does not serialise: {err}")))?;
        self.client()
            .put_bytes(Cache::Kv, key.to_owned(), bytes, ttl_secs.map(i64::from))
            .await
            .map_err(map)
    }

    /// Read a value from the KV cache. `None` means absent or expired, which
    /// a caller treats as "rebuild it", never as "it does not exist".
    ///
    /// A stored value that does not decode into `V` also reads as `None`,
    /// never an error and never a panic (spec 012 D-11): the cache is derived
    /// state, so a value an older build wrote in a different form, or one
    /// written only in part, is rebuilt rather than faulting the request. The
    /// raw bytes are pulled through `get_bytes` so hiqlite never decodes them
    /// positionally on the way out.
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
    /// [`Error::Upstream`] when the cache group cannot be reached.
    pub async fn kv_get<V>(&self, key: &str) -> Result<Option<V>, Error>
    where
        V: DeserializeOwned,
    {
        let raw = self
            .client()
            .get_bytes(Cache::Kv, key.to_owned())
            .await
            .map_err(map)?;
        Ok(raw.as_deref().and_then(decode_cached::<V>))
    }

    /// Delete a value from the KV cache. Deleting an absent key is not an
    /// error.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group refuses the write.
    pub async fn kv_del(&self, key: &str) -> Result<(), Error> {
        self.client()
            .delete(Cache::Kv, key.to_owned())
            .await
            .map_err(map)
    }

    /// Add to a counter and return its new value. Atomic in the cache group,
    /// which is what makes it usable for a rate limit.
    ///
    /// Not durable: a restart resets the counter to absent, so a window in
    /// progress restarts with it.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group refuses the write.
    pub async fn counter_add(&self, key: &str, by: i64) -> Result<i64, Error> {
        self.client()
            .counter_add(Cache::Kv, key.to_owned(), by)
            .await
            .map_err(map)
    }

    /// Read a counter. `None` means it has never been added to since the last
    /// restart.
    ///
    /// # Errors
    ///
    /// [`Error::Upstream`] when the cache group cannot be reached.
    pub async fn counter_get(&self, key: &str) -> Result<Option<i64>, Error> {
        self.client()
            .counter_get(Cache::Kv, key.to_owned())
            .await
            .map_err(map)
    }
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
#[allow(clippy::unwrap_used)]
mod tests {
    use super::decode_cached;
    use serde::{Deserialize, Serialize};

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
}
