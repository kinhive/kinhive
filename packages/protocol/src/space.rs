//! Model-independent `/kinhive/space/0` session framing over `irpc 1.x`.
//!
//! `irpc::rpc::Handler::skip_bad_requests(true)` keeps a QUIC connection open
//! across undecodable frames (`FRAME-1`), which is required so a newer peer
//! sending an appended request discriminant does not disconnect an older peer.
//! However, `Handler` exposes neither a per-connection strike counter nor a
//! message-size setter below `irpc::rpc::MAX_MESSAGE_SIZE` (`16 MiB`), and
//! `Handler::handle_connection` awaits each handler sequentially before reading
//! the next request.
//!
//! [`SpaceProtocol`] therefore implements [`iroh::protocol::ProtocolHandler`]
//! directly over [`irpc::rpc::read_request_raw`]:
//!
//! 1. **Concurrency-bounded frame reads (`permits × 16 MiB`):** a permit from a
//!    semaphore shared across all connections is acquired *before* each
//!    `read_request_raw` call (where `vec![0; size]` is allocated) and dropped
//!    before spawning long-lived `server_streaming` handlers.
//! 2. **Split [`StrikeBudget`] preserving `skip_bad_requests(true)` semantics:**
//!    `MaxSizeExceeded`, `Malformed`, and rejected capabilities increment a
//!    strict strike counter (`DEFAULT_MAX_STRIKES`), while `DecodeFailed`
//!    (which covers unknown `postcard` enum discriminants under `FRAME-1`)
//!    increments a separate, larger decode-failure budget
//!    (`DEFAULT_MAX_DECODE_FAILURES`).
//! 3. **Single first-message capability gate ([`SpaceRequestDispatcher`]):**
//!    every decoded request is authorized against the TLS-authenticated peer
//!    before `RemoteService::with_remote_channels` or any handler body runs. On
//!    rejection, the stream is reset with [`ERR_UNAUTHORIZED`] (`16`) before a
//!    single payload byte leaves.
//!
//! Note: `irpc::rpc::read_request_raw` drops client span propagation and creates
//! no per-request span compared to `irpc::rpc::Handler`. Concrete `SpaceRequest`
//! variants remain deferred until Story #374 Open Question 1 settles the
//! delegation fork, keeping positional discriminant `0` on `/kinhive/space/0`
//! unused.

use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use iroh::endpoint::{Connection, VarInt};
use iroh::protocol::{AcceptError, ProtocolHandler};
use irpc::rpc::{ReadRequestError, RemoteService, read_request_raw};
use tokio::sync::Semaphore;
use tracing::{debug, warn};

use crate::capability::CapabilityError;

/// Pre-freeze ALPN identifier for the Space protocol (`FRAME-1` active from birth).
pub const SPACE_ALPN: &[u8] = b"/kinhive/space/0";

/// Application error code (`>= 16`, outside `irpc`'s reserved `0..=15` range)
/// sent on stream reset when capability verification rejects a request.
pub const ERR_UNAUTHORIZED: u32 = 16;

/// Application connection-close code when a peer exhausts [`StrikeBudget::max_strikes`].
pub const ERR_STRIKE_LIMIT: u32 = 17;

/// Application connection-close code when a peer exhausts [`StrikeBudget::max_decode_failures`].
pub const ERR_DECODE_LIMIT: u32 = 18;

/// Application connection-close code when an idle connection with no active
/// handlers opens no stream within [`SpaceProtocolConfig::idle_timeout`].
pub const ERR_IDLE_TIMEOUT: u32 = 19;

/// Default shared semaphore size bounding concurrent `read_request_raw` calls
/// across all `/kinhive/space/0` connections (`8 × 16 MiB = 128 MiB` theoretical
/// simultaneous max-frame ceiling; lower via [`SpaceProtocolConfig::with_max_in_flight_frames`]
/// on constrained memory profiles such as `2` permits = `32 MiB`).
pub const DEFAULT_MAX_IN_FLIGHT_FRAMES: usize = 8;

/// Default per-connection strike limit for malformed/oversize frames and
/// rejected capabilities.
pub const DEFAULT_MAX_STRIKES: u32 = 5;

/// Default per-connection decode-failure limit preserving `FRAME-1` /
/// `skip_bad_requests` tolerance for unknown future enum discriminants while
/// bounding sustained garbage traffic.
pub const DEFAULT_MAX_DECODE_FAILURES: u32 = 64;

/// Default timeout for idle connections with zero active request handlers
/// holding a `read_request_raw` permit without opening a stream.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Outcome of recording a strike or decode failure on [`StrikeBudget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrikeDecision {
    KeepOpen,
    CloseConnection {
        error_code: u32,
        reason: &'static str,
    },
}

/// Per-connection misbehaviour counter pairing `skip_bad_requests` decode
/// tolerance (`FRAME-1`) with hard eviction on abusive peers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrikeBudget {
    strikes: u32,
    max_strikes: u32,
    decode_failures: u32,
    max_decode_failures: u32,
}

impl Default for StrikeBudget {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_STRIKES, DEFAULT_MAX_DECODE_FAILURES)
    }
}

impl StrikeBudget {
    pub const fn new(max_strikes: u32, max_decode_failures: u32) -> Self {
        let max_strikes = if max_strikes == 0 { 1 } else { max_strikes };
        let max_decode_failures = if max_decode_failures == 0 {
            1
        } else {
            max_decode_failures
        };
        Self {
            strikes: 0,
            max_strikes,
            decode_failures: 0,
            max_decode_failures,
        }
    }

    pub const fn strikes(&self) -> u32 {
        self.strikes
    }

    pub const fn decode_failures(&self) -> u32 {
        self.decode_failures
    }

    pub const fn max_strikes(&self) -> u32 {
        self.max_strikes
    }

    pub const fn max_decode_failures(&self) -> u32 {
        self.max_decode_failures
    }

    /// Records a hard strike (`MaxSizeExceeded`, `Malformed`, or rejected capability).
    pub fn record_strike(&mut self) -> StrikeDecision {
        self.strikes = self.strikes.saturating_add(1);
        if self.strikes >= self.max_strikes {
            StrikeDecision::CloseConnection {
                error_code: ERR_STRIKE_LIMIT,
                reason: "space strike budget exceeded",
            }
        } else {
            StrikeDecision::KeepOpen
        }
    }

    /// Records a `DecodeFailed` event (unknown `FRAME-1` enum discriminant or
    /// invalid `postcard` payload, including [`BoundedBytes`](crate::BoundedBytes)
    /// length rejection).
    pub fn record_decode_failure(&mut self) -> StrikeDecision {
        self.decode_failures = self.decode_failures.saturating_add(1);
        if self.decode_failures >= self.max_decode_failures {
            StrikeDecision::CloseConnection {
                error_code: ERR_DECODE_LIMIT,
                reason: "space decode failure budget exceeded",
            }
        } else {
            StrikeDecision::KeepOpen
        }
    }

    pub const fn should_close(&self) -> bool {
        self.strikes >= self.max_strikes || self.decode_failures >= self.max_decode_failures
    }
}

/// Configuration for [`SpaceProtocol`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpaceProtocolConfig {
    pub max_in_flight_frames: usize,
    pub strike_budget: StrikeBudget,
    pub idle_timeout: Duration,
}

impl Default for SpaceProtocolConfig {
    fn default() -> Self {
        Self {
            max_in_flight_frames: DEFAULT_MAX_IN_FLIGHT_FRAMES,
            strike_budget: StrikeBudget::default(),
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
        }
    }
}

impl SpaceProtocolConfig {
    pub const fn with_max_in_flight_frames(mut self, permits: usize) -> Self {
        self.max_in_flight_frames = if permits == 0 { 1 } else { permits };
        self
    }

    pub const fn with_strike_budget(mut self, budget: StrikeBudget) -> Self {
        self.strike_budget = budget;
        self
    }

    pub const fn with_idle_timeout(mut self, timeout: Duration) -> Self {
        self.idle_timeout = timeout;
        self
    }
}

/// Single capability-envelope dispatcher executed by [`SpaceProtocol`] before
/// any request channel is constructed or any payload byte is sent.
pub trait SpaceRequestDispatcher<R: RemoteService>: Send + Sync + 'static {
    /// Proof witness produced by [`Self::authorize`] and handed to [`Self::dispatch`].
    type Auth: Send + 'static;

    /// Extracts and verifies the first-message authorization proof for `request`
    /// against the TLS-authenticated `peer`.
    ///
    /// Returning `Err` resets the request's send stream with [`ERR_UNAUTHORIZED`]
    /// (`16`), records a strike on [`StrikeBudget`], and never calls [`Self::dispatch`].
    fn authorize(
        &self,
        request: &R,
        peer: &iroh::PublicKey,
    ) -> impl Future<Output = Result<Self::Auth, CapabilityError>> + Send;

    /// Executes an already-authorized request (spawned onto the runtime after
    /// the frame-read semaphore permit is released so long-lived
    /// `server_streaming` subscriptions never hold frame-allocation permits).
    fn dispatch(
        &self,
        auth: Self::Auth,
        peer: iroh::PublicKey,
        message: R::Message,
    ) -> impl Future<Output = ()> + Send;
}

struct ActiveHandlerGuard(Arc<AtomicUsize>);

impl Drop for ActiveHandlerGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// `iroh::protocol::ProtocolHandler` serving `/kinhive/space/0` over
/// [`irpc::rpc::read_request_raw`] with shared concurrency capping,
/// `FRAME-1` decode tolerance, and mandatory pre-payload authorization.
pub struct SpaceProtocol<R, D> {
    dispatcher: Arc<D>,
    frame_semaphore: Arc<Semaphore>,
    config: SpaceProtocolConfig,
    _request: PhantomData<fn() -> R>,
}

impl<R, D> Clone for SpaceProtocol<R, D> {
    fn clone(&self) -> Self {
        Self {
            dispatcher: Arc::clone(&self.dispatcher),
            frame_semaphore: Arc::clone(&self.frame_semaphore),
            config: self.config,
            _request: PhantomData,
        }
    }
}

impl<R, D> fmt::Debug for SpaceProtocol<R, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpaceProtocol")
            .field("config", &self.config)
            .field(
                "available_permits",
                &self.frame_semaphore.available_permits(),
            )
            .finish()
    }
}

impl<R, D> SpaceProtocol<R, D> {
    pub fn new(dispatcher: D) -> Self {
        Self::with_config(dispatcher, SpaceProtocolConfig::default())
    }

    pub fn with_config(dispatcher: D, config: SpaceProtocolConfig) -> Self {
        let permits = config.max_in_flight_frames.max(1);
        Self {
            dispatcher: Arc::new(dispatcher),
            frame_semaphore: Arc::new(Semaphore::new(permits)),
            config,
            _request: PhantomData,
        }
    }

    pub fn available_frame_permits(&self) -> usize {
        self.frame_semaphore.available_permits()
    }

    pub fn frame_semaphore(&self) -> &Arc<Semaphore> {
        &self.frame_semaphore
    }
}

impl<R, D> ProtocolHandler for SpaceProtocol<R, D>
where
    R: RemoteService + Send + Sync + 'static,
    R::Message: Send + 'static,
    D: SpaceRequestDispatcher<R>,
{
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let peer = connection.remote_id();
        let mut budget = self.config.strike_budget;
        let active_handlers = Arc::new(AtomicUsize::new(0));

        loop {
            let Ok(permit) = Arc::clone(&self.frame_semaphore).acquire_owned().await else {
                break;
            };

            let read_result = if active_handlers.load(Ordering::Acquire) == 0 {
                match tokio::time::timeout(
                    self.config.idle_timeout,
                    read_request_raw::<R>(&connection),
                )
                .await
                {
                    Ok(res) => res,
                    Err(_) => {
                        drop(permit);
                        if active_handlers.load(Ordering::Acquire) == 0 {
                            debug!(%peer, "closing idle /kinhive/space/0 connection with no active streams");
                            connection.close(
                                VarInt::from_u32(ERR_IDLE_TIMEOUT),
                                b"space connection idle timeout",
                            );
                            break;
                        }
                        continue;
                    }
                }
            } else {
                read_request_raw::<R>(&connection).await
            };

            match read_result {
                Ok(None) => {
                    drop(permit);
                    break;
                }
                Ok(Some((request, mut rx, mut tx))) => {
                    match self.dispatcher.authorize(&request, &peer).await {
                        Ok(auth) => {
                            // Release the frame-allocation permit before spawning
                            // potentially long-lived `server_streaming` handlers.
                            drop(permit);
                            let message = R::with_remote_channels(request, rx, tx);
                            let dispatcher = Arc::clone(&self.dispatcher);
                            active_handlers.fetch_add(1, Ordering::AcqRel);
                            let guard = ActiveHandlerGuard(Arc::clone(&active_handlers));
                            tokio::spawn(async move {
                                let _guard = guard;
                                dispatcher.dispatch(auth, peer, message).await;
                            });
                        }
                        Err(err) => {
                            drop(permit);
                            let _ = rx.stop(VarInt::from_u32(ERR_UNAUTHORIZED));
                            let _ = tx.reset(VarInt::from_u32(ERR_UNAUTHORIZED));
                            let decision = budget.record_strike();
                            warn!(
                                %peer,
                                error = %err,
                                strikes = budget.strikes(),
                                "rejected unauthorized request on /kinhive/space/0"
                            );
                            if let StrikeDecision::CloseConnection { error_code, reason } = decision
                            {
                                connection.close(VarInt::from_u32(error_code), reason.as_bytes());
                                break;
                            }
                        }
                    }
                }
                Err(ReadRequestError::MaxSizeExceeded { .. }) => {
                    drop(permit);
                    let decision = budget.record_strike();
                    warn!(
                        %peer,
                        strikes = budget.strikes(),
                        "oversize request frame on /kinhive/space/0"
                    );
                    if let StrikeDecision::CloseConnection { error_code, reason } = decision {
                        connection.close(VarInt::from_u32(error_code), reason.as_bytes());
                        break;
                    }
                }
                Err(ReadRequestError::Malformed { .. }) => {
                    drop(permit);
                    let decision = budget.record_strike();
                    warn!(
                        %peer,
                        strikes = budget.strikes(),
                        "malformed request frame on /kinhive/space/0"
                    );
                    if let StrikeDecision::CloseConnection { error_code, reason } = decision {
                        connection.close(VarInt::from_u32(error_code), reason.as_bytes());
                        break;
                    }
                }
                Err(ReadRequestError::DecodeFailed { .. }) => {
                    drop(permit);
                    let decision = budget.record_decode_failure();
                    debug!(
                        %peer,
                        decode_failures = budget.decode_failures(),
                        "undecodable request frame on /kinhive/space/0 (FRAME-1 skip_bad_requests tolerance)"
                    );
                    if let StrikeDecision::CloseConnection { error_code, reason } = decision {
                        connection.close(VarInt::from_u32(error_code), reason.as_bytes());
                        break;
                    }
                }
                Err(
                    ReadRequestError::ConnectionClosed { .. }
                    | ReadRequestError::ConnectionFailed { .. },
                ) => {
                    drop(permit);
                    break;
                }
                Err(_) => {
                    drop(permit);
                    break;
                }
            }
        }

        connection.closed().await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{ERR_DECODE_LIMIT, ERR_STRIKE_LIMIT, StrikeBudget, StrikeDecision};

    #[test]
    fn strike_budget_separates_hard_strikes_from_decode_failures() {
        let mut budget = StrikeBudget::new(3, 5);

        // Four decode failures exceed max_strikes=3 without closing the connection.
        for _ in 0..4 {
            assert_eq!(budget.record_decode_failure(), StrikeDecision::KeepOpen);
            assert!(!budget.should_close());
        }
        assert_eq!(budget.decode_failures(), 4);
        assert_eq!(budget.strikes(), 0);

        // Two hard strikes keep the connection open; the third closes with ERR_STRIKE_LIMIT.
        assert_eq!(budget.record_strike(), StrikeDecision::KeepOpen);
        assert_eq!(budget.record_strike(), StrikeDecision::KeepOpen);
        assert_eq!(
            budget.record_strike(),
            StrikeDecision::CloseConnection {
                error_code: ERR_STRIKE_LIMIT,
                reason: "space strike budget exceeded",
            }
        );
        assert!(budget.should_close());

        // Independent check: fifth decode failure closes with ERR_DECODE_LIMIT.
        let mut decode_budget = StrikeBudget::new(3, 5);
        for _ in 0..4 {
            assert_eq!(
                decode_budget.record_decode_failure(),
                StrikeDecision::KeepOpen
            );
        }
        assert_eq!(
            decode_budget.record_decode_failure(),
            StrikeDecision::CloseConnection {
                error_code: ERR_DECODE_LIMIT,
                reason: "space decode failure budget exceeded",
            }
        );
        assert!(decode_budget.should_close());
    }
}
