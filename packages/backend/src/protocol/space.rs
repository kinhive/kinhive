//! The production `/kinhive/space/0` dispatcher and its holder-side client.
//!
//! The dispatcher is the application side of the accept loop: it maps each
//! operation to the right it requires, hands the loop this node's deny inputs
//! and clock, and runs an admitted request after the frame permit is released.
//!
//! Only a node holding a Space's signing material serves `WindowRenew`; every
//! other node maps the operation to no right and the funnel refuses it as
//! unimplemented, so an unsupported operation and an unknown Space stay
//! indistinguishable.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};
use iroh::endpoint::{RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId, SecretKey};
use iroh_docs::api::DocsApi;
use kinhive_protocol::{
    Admitted, DenyView, Dispatch, LineSet, MAX_FRAME_SIZE, OwnedWindow, Proof, Right, SPACE_ALPN,
    SpaceErrorCode, SpaceOp, SpaceRequest, encode_line_set, encode_request_frame,
};

use crate::services::window_service::{self, GrantLocks, IssuerContext};
use crate::store::deny_snapshot::DenySnapshot;
use crate::store::ticket_store::SqliteTicketStore;

/// The application side of one `/kinhive/space/0` connection.
#[derive(Clone)]
pub struct SpaceDispatch {
    inner: Arc<SpaceDispatchInner>,
}

struct SpaceDispatchInner {
    store: Arc<SqliteTicketStore>,
    docs: Arc<DocsApi>,
    deny: Arc<DenySnapshot>,
    device: SecretKey,
    locks: GrantLocks,
    issuing: Arc<AtomicBool>,
}

impl SpaceDispatch {
    /// Builds the dispatcher the router mounts.
    pub fn new(
        store: Arc<SqliteTicketStore>,
        docs: Arc<DocsApi>,
        deny: Arc<DenySnapshot>,
        device: SecretKey,
        locks: GrantLocks,
        issuing: Arc<AtomicBool>,
    ) -> Self {
        Self {
            inner: Arc::new(SpaceDispatchInner {
                store,
                docs,
                deny,
                device,
                locks,
                issuing,
            }),
        }
    }

    fn context(&self) -> IssuerContext<'_> {
        IssuerContext {
            store: &self.inner.store,
            docs: &self.inner.docs,
            device: &self.inner.device,
        }
    }

    /// Answers one admitted renewal with the grant's line set at the next
    /// cycle, or resets the stream with no payload.
    async fn answer_renew(&self, admitted: Admitted<SpaceRequest>, mut tx: SendStream) {
        let SpaceRequest::WindowRenew { proof } = admitted.into_request();
        let Proof::Owned(window) = proof else {
            // The funnel admits only an owned window; a frozen receipt is
            // refused there. Keep the branch fail-closed regardless.
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let now = window_service::now_secs();
        let context = self.context();
        match window_service::renew(&context, &self.inner.locks, &window, now).await {
            Ok(Some(set)) => {
                let Ok(set) = LineSet::new(set) else {
                    tracing::error!("renewal produced more windows than a line set holds");
                    reset(&mut tx, SpaceErrorCode::ProofRefused);
                    return;
                };
                match encode_line_set(&set) {
                    Ok(bytes) => {
                        if tx.write_all(&bytes).await.is_ok() {
                            tx.finish().ok();
                        }
                    }
                    Err(error) => {
                        tracing::error!(%error, "failed to encode a line set");
                        reset(&mut tx, SpaceErrorCode::ProofRefused);
                    }
                }
            }
            Ok(None) => reset(&mut tx, SpaceErrorCode::ProofRefused),
            Err(error) => {
                tracing::error!(%error, "window renewal failed");
                reset(&mut tx, SpaceErrorCode::ProofRefused);
            }
        }
    }
}

fn reset(tx: &mut SendStream, code: SpaceErrorCode) {
    tx.reset(code.varint()).ok();
}

impl Dispatch<SpaceRequest> for SpaceDispatch {
    fn required_right(&self, operation: SpaceOp) -> Option<Right> {
        match operation {
            // An operation this node cannot serve has no right that admits it,
            // so the funnel refuses it before the proof is verified.
            SpaceOp::WindowRenew => self
                .inner
                .issuing
                .load(Ordering::SeqCst)
                .then_some(Right::Fetch),
        }
    }

    fn deny_view(&self) -> &dyn DenyView {
        &*self.inner.deny
    }

    fn now(&self) -> u64 {
        window_service::now_secs()
    }

    fn spawn(&self, admitted: Admitted<SpaceRequest>, _rx: RecvStream, tx: SendStream) {
        let dispatch = self.clone();
        tokio::spawn(async move {
            dispatch.answer_renew(admitted, tx).await;
        });
    }
}

impl std::fmt::Debug for SpaceDispatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceDispatch")
            .field("issuing", &self.inner.issuing.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

/// Opens one demand-scoped connection to `owner` and renews `window` over it.
///
/// The caller closes the connection with the exchange; no keepalive request
/// exists. A refusal arrives as a reset stream and is reported as an error.
pub async fn renew_window_remote(
    endpoint: &Endpoint,
    owner: EndpointId,
    window: &OwnedWindow,
) -> Result<Vec<OwnedWindow>> {
    let connection = endpoint
        .connect(owner, SPACE_ALPN)
        .await
        .context("connect the Space control plane")?;
    let result = renew_on(&connection, window).await;
    connection.close(VarInt::from_u32(0), b"done");
    result
}

async fn renew_on(
    connection: &iroh::endpoint::Connection,
    window: &OwnedWindow,
) -> Result<Vec<OwnedWindow>> {
    let (mut send, mut recv) = connection
        .open_bi()
        .await
        .context("open a control stream")?;
    let request = SpaceRequest::WindowRenew {
        proof: Proof::Owned(window.clone()),
    };
    let frame = encode_request_frame(&request).context("encode the renewal request")?;
    send.write_all(&frame)
        .await
        .context("write the renewal request")?;
    send.finish().context("finish the request stream")?;

    let response = recv
        .read_to_end(MAX_FRAME_SIZE as usize)
        .await
        .map_err(|error| anyhow!("renewal refused: {error}"))?;
    let set: LineSet =
        kinhive_protocol::decode_line_set(&response).context("decode the line set")?;
    Ok(set.as_slice().to_vec())
}

/// The holder's renewal driver.
///
/// Each tick looks at the windows this node holds, renews the ones whose
/// two-thirds point has passed over a demand-scoped connection, and stores the
/// new set. A failed attempt retries on the existing jittered re-dial ladder.
pub fn start_window_renewal_loop(state: Arc<crate::AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut jitter = window_service::renewal_jitter(&state.our_node_id);
        let mut attempts: std::collections::BTreeMap<[u8; 16], (u32, u64)> =
            std::collections::BTreeMap::new();
        let tick = state.config.sync_loop_interval;
        loop {
            tokio::time::sleep(tick).await;
            let Ok(windows) = state.ticket_store.newest_held_windows().await else {
                continue;
            };
            let now = window_service::now_secs();
            let our_id = state.endpoint.id();
            for window in windows {
                let body = window.body();
                if body.holder != our_id || !window_service::renewal_is_due(&window, now) {
                    continue;
                }
                let key = body.capability_id;
                let due_at = attempts.get(&key).map(|(_, at)| *at).unwrap_or(now);
                if now < due_at {
                    continue;
                }
                let owner = body.certificate.device;
                match renew_window_remote(&state.endpoint, owner, &window).await {
                    Ok(set) => {
                        attempts.remove(&key);
                        for renewed in set {
                            if let Err(error) =
                                window_service::store_holder_window(&state.ticket_store, &renewed)
                                    .await
                            {
                                tracing::warn!(%error, "failed to store a renewed window");
                            }
                        }
                    }
                    Err(error) => {
                        let attempt = attempts.entry(key).or_insert((0, 0));
                        attempt.0 = attempt.0.saturating_add(1);
                        attempt.1 = now
                            + window_service::renewal_retry_wait(attempt.0 - 1, &mut jitter)
                                .as_secs();
                        tracing::debug!(%error, attempt = attempt.0, "window renewal failed");
                    }
                }
            }
        }
    })
}
