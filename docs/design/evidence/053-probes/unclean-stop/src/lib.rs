//! A single-voter hiqlite 0.17.0 node shaped like rahi's (`rahi_store::Store::open`),
//! with a small snapshot interval so a short run snapshots and purges its log
//! many times.

use std::borrow::Cow;
use std::io::Read as _;
use std::path::Path;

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
    let secrets = Secrets::for_dir(Path::new(dir));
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
        secret_raft: secrets.raft,
        secret_api: secrets.api,
        raft_config: NodeConfig::default_raft_config(LOGS_UNTIL_SNAPSHOT),
        wal_sync,
        ..NodeConfig::default()
    };
    c.enc_keys.enc_key_active = "k1".into();
    c.enc_keys.enc_keys = vec![("k1".into(), secrets.enc_key)];
    c
}

/// A run's node secrets, generated from the operating system's random
/// source at run time; none is written in this source. They live beside the
/// data directory, inside the run's temporary directory, so every process of
/// one run (the writer, the killed child, the readers after it) opens the
/// node with the same values, and they go when the run's directory does.
struct Secrets {
    raft: String,
    api: String,
    enc_key: Vec<u8>,
}

impl Secrets {
    fn for_dir(data_dir: &Path) -> Self {
        let parent = data_dir
            .parent()
            .expect("the data directory sits inside the run's temporary directory");
        let path = parent.join("probe-secrets");
        if !path.exists() {
            // Write aside, then link into place: link refuses an existing
            // target, so a second process of the run keeps the first's.
            let aside = parent.join(format!("probe-secrets.{}", std::process::id()));
            let mut bytes = [0u8; 64];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut f| f.read_exact(&mut bytes))
                .expect("read the operating system's random source");
            std::fs::write(&aside, hex(&bytes)).expect("write the run's secrets");
            let _ = std::fs::hard_link(&aside, &path);
            let _ = std::fs::remove_file(&aside);
        }
        let text = std::fs::read_to_string(&path).expect("read the run's secrets");
        let raw: Vec<u8> = (0..text.len() / 2)
            .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).expect("hex"))
            .collect();
        assert_eq!(raw.len(), 64, "the run's secrets file is 64 bytes of hex");
        Self {
            raft: hex(&raw[..16]),
            api: hex(&raw[16..32]),
            enc_key: raw[32..].to_vec(),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
