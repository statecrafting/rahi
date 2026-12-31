//! What a node says while it waits for its cluster (spec 076).
//!
//! `Store::open` waits in three places: inside hiqlite's own start, where a
//! node replays its log, joins the others and waits for each Raft group's
//! leader, and then once for each group's health. None has a limit. hiqlite
//! reports them through `tracing`, whose subscriber a cell installs only
//! after the store is open, so this module says it on standard error instead.
//! It watches the waits and changes none of them.

use std::fmt::Display;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use tokio::time::{Instant, sleep_until};

use crate::config::StoreConfig;

/// How long an open stays silent (B-1).
const FIRST: Duration = Duration::from_secs(10);
/// How far apart the lines after the first are (B-1).
const EVERY: Duration = Duration::from_secs(30);

/// One open's clock and its lines. The pace runs over the whole open, not
/// over each wait, so three waits in a row still say one line per step.
pub(crate) struct PeerWait<S> {
    node_id: u64,
    others: String,
    began: Instant,
    next: Instant,
    spoke: bool,
    say: S,
}

impl<S: FnMut(String)> PeerWait<S> {
    /// Start the clock of one open. `say` takes each line.
    pub(crate) fn new(cfg: &StoreConfig, say: S) -> Self {
        let began = Instant::now();
        Self {
            node_id: cfg.node_id,
            others: others(cfg),
            began,
            next: began + FIRST,
            spoke: false,
            say,
        }
    }

    /// Await hiqlite's start. It gives no reason while it runs, so the line
    /// names both things it can be doing (B-3).
    pub(crate) async fn start<T>(&mut self, start: impl Future<Output = T>) -> T {
        let mut start = std::pin::pin!(start);
        loop {
            if let Some(started) = self.until_due(start.as_mut()).await {
                return started;
            }
            self.speak("is still starting: it replays its own log or waits for the other nodes");
        }
    }

    /// Await one Raft group's health. `why` asks hiqlite for its reason, and
    /// is asked only when a line is due.
    pub(crate) async fn group<F, E>(
        &mut self,
        name: &str,
        healthy: impl Future<Output = ()>,
        why: impl Fn() -> F,
    ) where
        F: Future<Output = Result<(), E>>,
        E: Display,
    {
        let mut healthy = std::pin::pin!(healthy);
        while self.until_due(healthy.as_mut()).await.is_none() {
            // Healthy by now: the wait sees it at its next look, and a line
            // that it still waits would be wrong.
            if let Err(err) = why().await {
                self.speak(&format!(
                    "waits for its {name} group: {}",
                    one_line(&err.to_string())
                ));
            } else {
                self.next += EVERY;
            }
        }
    }

    /// Say that the waiting is over, if anything was said about it (B-2).
    pub(crate) fn done(mut self) {
        if self.spoke {
            let line = format!(
                "rahi-store: node {} waits no longer: both its groups are healthy after {} s",
                self.node_id,
                self.began.elapsed().as_secs()
            );
            (self.say)(line);
        }
    }

    /// The wait's result, or `None` when a line is due first.
    async fn until_due<F: Future>(&self, wait: Pin<&mut F>) -> Option<F::Output> {
        tokio::select! {
            biased;
            out = wait => Some(out),
            () = sleep_until(self.next) => None,
        }
    }

    fn speak(&mut self, what: &str) {
        let line = format!(
            "rahi-store: after {} s node {} {what}. {}",
            self.began.elapsed().as_secs(),
            self.node_id,
            self.others
        );
        (self.say)(line);
        self.spoke = true;
        self.next += EVERY;
    }
}

/// The other nodes as configured, with both addresses: joining dials the API
/// one, an election the Raft one.
fn others(cfg: &StoreConfig) -> String {
    let list: Vec<String> = cfg
        .nodes
        .iter()
        .filter(|p| p.id != cfg.node_id)
        .map(|p| format!("node {} (raft {}, api {})", p.id, p.raft_addr, p.api_addr))
        .collect();
    if list.is_empty() {
        "It is a single voter: no other node is configured".to_owned()
    } else {
        format!("The other nodes configured: {}", list.join(", "))
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod tests {
    use std::cell::RefCell;

    use tokio::time::sleep;

    use super::*;
    use crate::config::{EncKeys, Peer, StoreSecrets};

    fn cfg(nodes: u64) -> StoreConfig {
        let peer = |id| Peer {
            id,
            raft_addr: format!("cell-{id}:8300"),
            api_addr: format!("cell-{id}:8400"),
        };
        StoreConfig {
            node_id: 1,
            nodes: (1..=nodes).map(peer).collect(),
            data_dir: "/data/hiqlite".into(),
            raft_addr: "127.0.0.1:8300".parse().unwrap(),
            api_addr: "127.0.0.1:8400".parse().unwrap(),
            secrets: StoreSecrets {
                secret_raft: "the-raft-secret".to_owned(),
                secret_api: "the-api-secret".to_owned(),
                enc_keys: EncKeys {
                    active: "k".to_owned(),
                    keys: Vec::new(),
                },
            },
            backup_keep_days: 1,
            s3: None,
        }
    }

    /// An open whose three waits take this many seconds each.
    async fn lines(cfg: &StoreConfig, start: u64, db: u64, cache: u64) -> Vec<String> {
        let said = RefCell::new(Vec::new());
        let secs = |s| sleep(Duration::from_secs(s));
        let mut wait = PeerWait::new(cfg, |line| said.borrow_mut().push(line));
        wait.start(secs(start)).await;
        let why = async || Err::<(), _>("no\n  leader");
        wait.group("database", secs(db), why).await;
        wait.group("cache", secs(cache), why).await;
        wait.done();
        said.into_inner()
    }

    #[tokio::test(start_paused = true)]
    async fn an_open_of_nine_seconds_says_nothing() {
        assert!(lines(&cfg(3), 3, 3, 3).await.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn the_pace_runs_over_the_whole_open() {
        let said = lines(&cfg(3), 11, 30, 31).await;
        assert_eq!(said.len(), 4, "{said:#?}");
        let others = "The other nodes configured: node 2 (raft cell-2:8300, api cell-2:8400), \
                      node 3 (raft cell-3:8300, api cell-3:8400)";
        assert_eq!(
            said[0],
            format!(
                "rahi-store: after 10 s node 1 is still starting: it replays its own log or \
                 waits for the other nodes. {others}"
            )
        );
        assert_eq!(
            said[1],
            format!(
                "rahi-store: after 40 s node 1 waits for its database group: no leader. {others}"
            )
        );
        assert!(said[2].starts_with("rahi-store: after 70 s node 1 waits for its cache group"));
        assert_eq!(
            said[3],
            "rahi-store: node 1 waits no longer: both its groups are healthy after 72 s"
        );
        assert!(said.iter().all(|l| !l.contains("secret")), "{said:#?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_single_voter_names_no_peer() {
        for alone in [cfg(0), cfg(1)] {
            let said = lines(&alone, 12, 0, 0).await;
            assert_eq!(said.len(), 2, "{said:#?}");
            assert!(said[0].ends_with("It is a single voter: no other node is configured"));
        }
    }
}
