//! Key-only local notify (spec 012 B-3).
//!
//! Delivery is in-process (spec 053 B-7): upstream hiqlite's `listen_notify`
//! delivers through the cache group and opens a `/listen` route on the API
//! port, which 011 B-6 forbids, so hiqlite is built without it and the store
//! handle owns a broadcast channel instead. Every listener sees every
//! envelope published in this process after it subscribed; nothing is
//! replayed after a restart and nothing reaches another replica.
//!
//! The envelope is shaped for a lossy hint: it carries a routing key and a
//! revision and nothing else, a consumer re-reads the store when it sees one,
//! and a consumer that misses one (a slow listener the channel overtook, or
//! a change another replica made) finds the same change through
//! [`crate::Watermark::since`]. Notify is a latency hint; the revision column
//! is truth.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use rahi_types::{Error, Revision};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;

use crate::store::StoreHandle;

/// How many envelopes a listener may fall behind before it skips ahead. A
/// skipped envelope is a missed hint, which the watermark poll covers.
const CAPACITY: usize = 1024;

/// What changed, as a routing key.
///
/// Key-only by construction: there is no payload field and no way to add one
/// without changing this type. A consumer that needs the resource reads it
/// back at or above `revision`; a payload on a lossy hint stream would be a
/// second source of truth.
///
/// The four fields are the whole envelope (spec 012 FR-005):
///
/// ```
/// # use rahi_store::Envelope;
/// # use rahi_types::Revision;
/// let env = Envelope::new("note", None, "n-1", Revision::new(7));
/// assert_eq!((env.kind.as_str(), env.name.as_str()), ("note", "n-1"));
/// assert_eq!((env.tenant, env.revision), (None, Revision::new(7)));
/// ```
///
/// and a payload is not one of them, which the compiler enforces:
///
/// ```compile_fail
/// # use rahi_store::Envelope;
/// # fn payload_of(env: Envelope) {
/// let _ = env.payload;
/// # }
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    /// The resource class, for example `note`. Consumers filter on it.
    pub kind: String,
    /// The tenant the resource belongs to, when the app is multi-tenant.
    pub tenant: Option<String>,
    /// The resource's name or id within its kind.
    pub name: String,
    /// The revision the change was stamped with.
    pub revision: Revision,
}

impl Envelope {
    /// Build an envelope.
    #[must_use]
    pub fn new(
        kind: impl Into<String>,
        tenant: Option<String>,
        name: impl Into<String>,
        revision: Revision,
    ) -> Self {
        Self {
            kind: kind.into(),
            tenant,
            name: name.into(),
            revision,
        }
    }
}

/// The in-process channel a [`StoreHandle`] and all its clones share.
#[derive(Clone, Debug)]
pub(crate) struct Channel(broadcast::Sender<Envelope>);

impl Channel {
    pub(crate) fn new() -> Self {
        Self(broadcast::channel(CAPACITY).0)
    }
}

/// The publish and subscribe half of the coordination plane.
///
/// Cheap to clone: it holds a [`StoreHandle`].
#[derive(Clone, Debug)]
pub struct Notify {
    store: StoreHandle,
}

impl Notify {
    /// Wrap a store handle.
    #[must_use]
    pub fn new(store: StoreHandle) -> Self {
        Self { store }
    }

    /// Publish an envelope to this process's listeners.
    ///
    /// Outside any transaction by construction: the publish is not durable,
    /// so a durable write publishes through [`crate::Outbox`] instead of
    /// calling this directly. Publishing with no listener is not an error.
    ///
    /// # Errors
    ///
    /// None today; the `Result` keeps the contract 012 B-3 states, and a
    /// failed publish would not be a failed change: the revision is already
    /// durable.
    #[allow(clippy::unused_async)]
    pub async fn notify(&self, env: Envelope) -> Result<(), Error> {
        // `send` fails only when no receiver exists, which is not a failure
        // of a hint nobody is waiting for.
        let _ = self.store.notify.0.send(env);
        Ok(())
    }

    /// Subscribe to this process's envelopes.
    ///
    /// The returned [`Listen`] implements [`Stream<Item = Envelope>`](Stream)
    /// and yields every envelope published after it was created. It is a
    /// hint stream: a consumer polls [`crate::Watermark::since`] on every
    /// tick whether or not an envelope arrived.
    #[must_use]
    pub fn listen(&self) -> Listen {
        Listen {
            receiver: Some(self.store.notify.0.subscribe()),
            pending: None,
        }
    }
}

type Pending =
    Pin<Box<dyn Future<Output = (Option<Envelope>, broadcast::Receiver<Envelope>)> + Send>>;

/// A subscription to this process's envelopes, from [`Notify::listen`].
///
/// A listener that falls more than the channel's capacity behind skips to
/// the oldest envelope still held; the watermark poll covers what it missed.
/// The stream ends only when every handle of the store is gone.
pub struct Listen {
    receiver: Option<broadcast::Receiver<Envelope>>,
    pending: Option<Pending>,
}

impl std::fmt::Debug for Listen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Listen")
    }
}

async fn next(
    mut receiver: broadcast::Receiver<Envelope>,
) -> (Option<Envelope>, broadcast::Receiver<Envelope>) {
    loop {
        match receiver.recv().await {
            Ok(env) => return (Some(env), receiver),
            Err(broadcast::error::RecvError::Lagged(_)) => {}
            Err(broadcast::error::RecvError::Closed) => return (None, receiver),
        }
    }
}

impl Listen {
    /// The next envelope, or `None` when the stream has ended.
    ///
    /// The same event as the [`Stream`] impl yields, for consumers that do
    /// not want a stream combinator.
    pub async fn recv(&mut self) -> Option<Envelope> {
        std::future::poll_fn(|cx| Pin::new(&mut *self).poll_next(cx)).await
    }
}

impl Stream for Listen {
    type Item = Envelope;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Envelope>> {
        let this = self.get_mut();
        if this.pending.is_none() {
            let Some(receiver) = this.receiver.take() else {
                return Poll::Ready(None);
            };
            this.pending = Some(Box::pin(next(receiver)));
        }
        let Some(pending) = this.pending.as_mut() else {
            return Poll::Ready(None);
        };
        match pending.as_mut().poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready((env, receiver)) => {
                this.pending = None;
                if env.is_some() {
                    this.receiver = Some(receiver);
                }
                Poll::Ready(env)
            }
        }
    }
}
