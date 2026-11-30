//! A single-voter hiqlite 0.17.0 node shaped like rahi's (`rahi_store::Store::open`),
//! with a small snapshot interval so a short run snapshots and purges its log
//! many times.

use std::borrow::Cow;

use hiqlite::{Node, NodeConfig};

/// Snapshot every this many log entries. rahi runs hiqlite's default,
/// 10 000; the probe uses a small value so every mechanism the default would
/// reach after hours runs in seconds.
pub const LOGS_UNTIL_SNAPSHOT: u64 = 50;

#[derive(Clone, Copy, Debug, hiqlite::macros::CacheVariants)]
pub enum Cache {
    Kv,
}

#[must_use]
pub fn node_config(dir: &str, raft_port: u16, api_port: u16) -> NodeConfig {
    // rahi's single-voter setting (rahi-store `wal_sync`, spec 044 D-11).
    node_config_with_sync(dir, raft_port, api_port, hiqlite::LogSync::ImmediateAsync)
}

/// [`node_config`] with the log's sync mode chosen by the caller.
#[must_use]
pub fn node_config_with_sync(
    dir: &str,
    raft_port: u16,
    api_port: u16,
    wal_sync: hiqlite::LogSync,
) -> NodeConfig {
    let mut c = NodeConfig {
        node_id: 1,
        nodes: vec![Node {
            id: 1,
            addr_raft: format!("127.0.0.1:{raft_port}"),
            addr_api: format!("127.0.0.1:{api_port}"),
        }],
        listen_addr_api: Cow::Borrowed("127.0.0.1"),
        listen_addr_raft: Cow::Borrowed("127.0.0.1"),
        data_dir: Cow::Owned(dir.to_owned()),
        secret_raft: "0123456789abcdef0123".into(),
        secret_api: "0123456789abcdef0123".into(),
        raft_config: NodeConfig::default_raft_config(LOGS_UNTIL_SNAPSHOT),
        wal_sync,
        ..NodeConfig::default()
    };
    c.enc_keys.enc_key_active = "k1".into();
    c.enc_keys.enc_keys = vec![("k1".into(), vec![7u8; 32])];
    c
}
