//! A node that waits for its cluster says so (spec 076 AC-2, AC-3). Every
//! node is a process of its own, so its standard error can be read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rahi_store::{Peer, Store, StoreConfig};

const CONFIG: &str = "RAHI_TEST_PEER_WAIT_CONFIG";
const OPENED: &str = "the store is open";

/// The body of every child: open, say so, wait for its standard input to
/// close, shut down. Without the variable it is an empty test.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn node() {
    let Ok(cfg) = std::env::var(CONFIG) else {
        return;
    };
    let cfg: StoreConfig = serde_json::from_str(&cfg).unwrap();
    let store = Store::open(&cfg).await.expect("the node opens");
    writeln!(std::io::stderr(), "{OPENED}").unwrap();
    tokio::task::spawn_blocking(|| std::io::stdin().read_to_end(&mut Vec::new()))
        .await
        .unwrap()
        .unwrap();
    store.shutdown().await.expect("the node stops");
}

struct NodeProcess {
    child: Child,
    lines: Receiver<String>,
    seen: Vec<String>,
}

impl NodeProcess {
    fn spawn(cfg: &StoreConfig) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "node", "--nocapture"])
            .env(CONFIG, serde_json::to_string(cfg).unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = BufReader::new(child.stderr.take().unwrap());
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in stderr.lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    /// The next line holding `what`; every line before it is kept.
    fn until(&mut self, what: &str, within: Duration) -> String {
        let end = Instant::now() + within;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(line) = self.lines.recv_timeout(left) else {
                panic!("no {what:?} within {within:?}; it said {:#?}", self.seen);
            };
            self.seen.push(line.clone());
            if line.contains(what) {
                return line;
            }
        }
    }

    fn close_input(&mut self) {
        drop(self.child.stdin.take());
    }

    fn stopped(mut self) {
        self.close_input();
        assert!(self.child.wait().unwrap().success(), "{:#?}", self.seen);
    }
}

impl Drop for NodeProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn cluster(dir: &Path) -> Vec<StoreConfig> {
    let mut cfgs: Vec<StoreConfig> = (1..=3)
        .map(|id| StoreConfig {
            node_id: id,
            ..common::config(&dir.join(format!("node-{id}")))
        })
        .collect();
    let nodes: Vec<Peer> = cfgs
        .iter()
        .map(|c| Peer {
            id: c.node_id,
            raft_addr: c.raft_addr.to_string(),
            api_addr: c.api_addr.to_string(),
        })
        .collect();
    for cfg in &mut cfgs {
        cfg.nodes.clone_from(&nodes);
    }
    cfgs
}

const LINE_WITHIN: Duration = Duration::from_secs(60);
const CLUSTER_WITHIN: Duration = Duration::from_secs(120);

#[test]
fn a_node_alone_says_that_it_waits_and_when_the_wait_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let cfgs = cluster(dir.path());
    let [one, two, three] = cfgs.as_slice() else {
        unreachable!()
    };

    // A node that has never joined waits inside hiqlite's start.
    let mut second = NodeProcess::spawn(two);
    let line = second.until("rahi-store:", LINE_WITHIN);
    assert!(line.contains(" s node 2 is still starting"), "{line}");
    let seconds: u64 = line
        .strip_prefix("rahi-store: after ")
        .and_then(|rest| rest.split(' ').next())
        .and_then(|n| n.parse().ok())
        .expect("the line gives the time so far");
    assert!(seconds >= 10, "{line}");
    for peer in [one, three] {
        assert!(line.contains(&peer.raft_addr.to_string()), "{line}");
        assert!(line.contains(&peer.api_addr.to_string()), "{line}");
    }
    assert!(!line.contains(&two.raft_addr.to_string()), "{line}");
    assert!(!line.contains(&two.secrets.secret_api), "{line}");
    let mut first = NodeProcess::spawn(one);
    let mut third = NodeProcess::spawn(three);
    second.until("node 2 waits no longer", CLUSTER_WITHIN);
    for node in [&mut second, &mut first, &mut third] {
        node.until(OPENED, CLUSTER_WITHIN);
    }
    for node in [&mut first, &mut second, &mut third] {
        node.close_input();
    }
    for node in [first, second, third] {
        node.stopped();
    }

    // A member that comes back alone waits for a leader, in the same place.
    let mut second = NodeProcess::spawn(two);
    second.until("node 2 is still starting", LINE_WITHIN);
    assert!(
        second.child.try_wait().unwrap().is_none(),
        "it still waits: nothing exits because of the line"
    );
    let mut third = NodeProcess::spawn(three);
    second.until("node 2 waits no longer", CLUSTER_WITHIN);
    second.until(OPENED, CLUSTER_WITHIN);
    third.until(OPENED, CLUSTER_WITHIN);
    second.close_input();
    third.close_input();
    second.stopped();
    third.stopped();
}

#[test]
fn a_single_voter_that_opens_at_once_says_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let began = Instant::now();
    let mut node = NodeProcess::spawn(&common::config(&dir.path().join("hiqlite")));
    node.until(OPENED, Duration::from_secs(60));
    // Measured from before the process began, so never less than the open took.
    // A busy machine may need ten seconds, and the line is then right (B-1).
    if began.elapsed() < Duration::from_secs(10) {
        let early: Vec<_> = node
            .seen
            .iter()
            .filter(|l| l.contains("rahi-store:"))
            .collect();
        assert!(early.is_empty(), "{early:#?}");
    }
    node.stopped();
}
