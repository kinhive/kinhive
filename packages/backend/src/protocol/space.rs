//! The production `/kinhive/space/0` dispatcher and its holder-side client.
//!
//! The dispatcher is the application side of the accept loop: it maps each
//! operation to the right it requires, hands the loop this node's deny inputs
//! and clock, and runs an admitted request after the frame permit is released.
//!
//! Only a node holding a Space's signing material serves `WindowRenew`; every
//! other node maps the operation to no right and the funnel refuses it as
//! unimplemented, so an unsupported operation and an unknown Space stay
//! indistinguishable. `Head` is served by the owner's node and any node with
//! serving activated that holds a verified head; `KeyRelease` is served only
//! by the owner's node.
//!
//! Spec: specs/authorization.md § "Space Control Plane"
//! Spec: specs/authorization.md § "Key Service"

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};
use iroh::endpoint::{RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId, SecretKey};
use iroh_docs::api::DocsApi;
use kinhive_protocol::{
    Admitted, DenyKey, DenyView, Dispatch, KeyReleaseResponse, LineSet, MAX_FRAME_SIZE,
    OwnedWindow, Proof, Right, SPACE_ALPN, SignedHead, SpaceErrorCode, SpaceOp, SpaceRequest,
    decode_head_response, decode_key_release_response, encode_head_response,
    encode_key_release_response, encode_line_set, encode_request_frame,
};

use crate::services::space_v2::SpaceV2Service;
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
    v2: Option<Arc<SpaceV2Service>>,
    deny_view: DispatchDeny,
}

/// The deny view the accept loop verifies windows against.
///
/// It composes the issuing node's deny snapshot with the revoked grant set of
/// every head this node holds: a non-owner node serving `Head` verifies a
/// window against the revoked grant ids of its newest held head, and the
/// grant-epoch check stays the issuing node's alone.
struct DispatchDeny {
    snapshot: Arc<DenySnapshot>,
    v2: Option<Arc<SpaceV2Service>>,
}

impl DenyView for DispatchDeny {
    fn is_denied(&self, entry: DenyKey) -> bool {
        if self.snapshot.is_denied(entry) {
            return true;
        }
        self.v2.as_ref().is_some_and(|v2| v2.any_head_denies(entry))
    }

    fn current_epoch(&self, grant_id: [u8; 16]) -> Option<u64> {
        self.snapshot.current_epoch(grant_id)
    }

    fn epoch_ok(&self, grant_id: [u8; 16], window_epoch: u64) -> bool {
        if let Some(current) = self.snapshot.current_epoch(grant_id) {
            return current == window_epoch;
        }
        let Some(v2) = self.v2.as_ref() else {
            return false;
        };
        if v2.owns_any_space() {
            return false;
        }
        // A node holding a verified head verifies the revoked grant set
        // instead of the grant's epoch.
        v2.holds_any_head()
    }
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
                deny: deny.clone(),
                device,
                locks,
                issuing,
                v2: None,
                deny_view: DispatchDeny {
                    snapshot: deny,
                    v2: None,
                },
            }),
        }
    }

    /// Attaches the owned v2 Space service.
    pub fn with_space_v2(self, v2: Arc<SpaceV2Service>) -> Self {
        Self {
            inner: Arc::new(SpaceDispatchInner {
                store: self.inner.store.clone(),
                docs: self.inner.docs.clone(),
                deny: self.inner.deny.clone(),
                device: self.inner.device.clone(),
                locks: self.inner.locks.clone(),
                issuing: self.inner.issuing.clone(),
                deny_view: DispatchDeny {
                    snapshot: self.inner.deny.clone(),
                    v2: Some(v2.clone()),
                },
                v2: Some(v2),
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
        let SpaceRequest::WindowRenew { proof } = admitted.into_request() else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let Proof::Owned(window) = proof else {
            // The funnel admits only an owned window; a frozen receipt is
            // refused there. Keep the branch fail-closed regardless.
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let now = window_service::now_secs();
        let space_id = window.body().anchor.to_string();
        let context = self.context();
        let renewed = if let Some(v2) = self.inner.v2.as_ref()
            && v2.is_v2(&space_id).await
        {
            match v2.k_secret(&space_id) {
                Ok(Some(key)) => {
                    window_service::renew_with_key(&context, &self.inner.locks, &window, key, now)
                        .await
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            }
        } else {
            window_service::renew(&context, &self.inner.locks, &window, now).await
        };
        match renewed {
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

    /// Answers one admitted `Head`: the newest head this node holds for the
    /// window's Space, with its certificate chain, or none.
    async fn answer_head(&self, admitted: Admitted<SpaceRequest>, mut tx: SendStream) {
        let SpaceRequest::Head { proof } = admitted.into_request() else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let Proof::Owned(window) = proof else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let space_id = window.body().anchor.to_string();
        let Some(v2) = self.inner.v2.as_ref() else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        if !v2.serves_head_for(&space_id) {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        }
        let head = v2.newest_head(&space_id);
        match encode_head_response(head.as_ref()) {
            Ok(bytes) => {
                if tx.write_all(&bytes).await.is_ok() {
                    tx.finish().ok();
                }
            }
            Err(error) => {
                tracing::error!(%error, "failed to encode a head response");
                reset(&mut tx, SpaceErrorCode::ProofRefused);
            }
        }
    }

    /// Answers one admitted `KeyRelease`: the current epoch's number and key,
    /// or a refusal with no payload.
    async fn answer_key_release(&self, admitted: Admitted<SpaceRequest>, mut tx: SendStream) {
        let SpaceRequest::KeyRelease { proof } = admitted.into_request() else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let Proof::Owned(window) = proof else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let Some(v2) = self.inner.v2.as_ref() else {
            reset(&mut tx, SpaceErrorCode::ProofRefused);
            return;
        };
        let space_id = window.body().anchor.to_string();
        let now = window_service::now_secs();
        match v2.release_current_epoch(&space_id, &window, now).await {
            Ok(Some(response)) => match encode_key_release_response(&response) {
                Ok(bytes) => {
                    if tx.write_all(&bytes).await.is_ok() {
                        tx.finish().ok();
                    }
                }
                Err(error) => {
                    tracing::error!(%error, "failed to encode a key release response");
                    reset(&mut tx, SpaceErrorCode::ProofRefused);
                }
            },
            Ok(None) => reset(&mut tx, SpaceErrorCode::ProofRefused),
            Err(error) => {
                tracing::error!(%error, "key release failed");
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
            SpaceOp::Head => self
                .inner
                .v2
                .as_ref()
                .filter(|v2| v2.serves_head())
                .map(|_| Right::Fetch),
            SpaceOp::KeyRelease => self
                .inner
                .v2
                .as_ref()
                .filter(|v2| v2.owns_any_space())
                .map(|_| Right::Read),
        }
    }

    fn deny_view(&self) -> &dyn DenyView {
        // The composed view lives in the dispatcher for its whole lifetime so
        // the funnel can borrow it.
        &self.inner.deny_view
    }

    fn now(&self) -> u64 {
        window_service::now_secs()
    }

    fn spawn(&self, admitted: Admitted<SpaceRequest>, _rx: RecvStream, tx: SendStream) {
        let dispatch = self.clone();
        let operation = admitted.operation();
        tokio::spawn(async move {
            match operation {
                SpaceOp::WindowRenew => dispatch.answer_renew(admitted, tx).await,
                SpaceOp::Head => dispatch.answer_head(admitted, tx).await,
                SpaceOp::KeyRelease => dispatch.answer_key_release(admitted, tx).await,
            }
        });
    }
}

impl std::fmt::Debug for SpaceDispatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpaceDispatch")
            .field("issuing", &self.inner.issuing.load(Ordering::SeqCst))
            .field("v2", &self.inner.v2.is_some())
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
    let response = control_exchange(
        connection,
        SpaceRequest::WindowRenew {
            proof: Proof::Owned(window.clone()),
        },
    )
    .await
    .map_err(|error| anyhow!("renewal refused: {error}"))?;
    let set: LineSet =
        kinhive_protocol::decode_line_set(&response).context("decode the line set")?;
    Ok(set.as_slice().to_vec())
}

/// Sends one control request over a fresh demand-scoped connection and returns
/// the raw response payload.
async fn control_exchange(
    connection: &iroh::endpoint::Connection,
    request: SpaceRequest,
) -> Result<Vec<u8>> {
    let (mut send, mut recv) = connection
        .open_bi()
        .await
        .context("open a control stream")?;
    let frame = encode_request_frame(&request).context("encode the control request")?;
    send.write_all(&frame)
        .await
        .context("write the control request")?;
    send.finish().context("finish the request stream")?;
    recv.read_to_end(MAX_FRAME_SIZE as usize)
        .await
        .map_err(|error| anyhow!("request refused: {error}"))
}

/// Asks `owner` for its newest head for the window's Space.
pub async fn request_head_remote(
    endpoint: &Endpoint,
    owner: iroh::EndpointAddr,
    window: &OwnedWindow,
) -> Result<Option<SignedHead>> {
    let connection = endpoint
        .connect(owner, SPACE_ALPN)
        .await
        .context("connect the Space control plane")?;
    let exchanged = control_exchange(
        &connection,
        SpaceRequest::Head {
            proof: Proof::Owned(window.clone()),
        },
    )
    .await;
    connection.close(VarInt::from_u32(0), b"done");
    let response = exchanged?;
    decode_head_response(&response).map_err(|error| anyhow!("decode the head response: {error}"))
}

/// Asks `owner` for the current key epoch of the window's Space.
pub async fn request_key_release_remote(
    endpoint: &Endpoint,
    owner: iroh::EndpointAddr,
    window: &OwnedWindow,
) -> Result<KeyReleaseResponse> {
    let connection = endpoint
        .connect(owner, SPACE_ALPN)
        .await
        .context("connect the Space control plane")?;
    let exchanged = control_exchange(
        &connection,
        SpaceRequest::KeyRelease {
            proof: Proof::Owned(window.clone()),
        },
    )
    .await;
    connection.close(VarInt::from_u32(0), b"done");
    let response = exchanged?;
    decode_key_release_response(&response).context("decode the key release response")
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
