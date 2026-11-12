//! Write-forward ALPN protocol.
//!
//! A downstream peer that holds a `Write` re-share edge sends bounded write
//! operations here. Admission is deny-by-default and decided per operation
//! against the current edge state, before anything touches the disk: the
//! sender's identity is the QUIC/TLS peer id, never a field in the payload.
//!
//! Spec: specs/authorization.md § "Transitive Re-Share Write Forward"

use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use iroh::{
    Endpoint, EndpointAddr,
    endpoint::{Connection, VarInt},
    protocol::{AcceptError, ProtocolHandler},
};
use iroh_docs::api::DocsApi;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::blob_auth::BlobShareIndex;
use crate::services::reshare_service::{
    ReshareError, ReshareRuntime, ReshareWriteOp, apply_downstream_write,
};
use crate::store::mirror_state::MirrorStateStore;
use crate::store::ticket_store::SqliteTicketStore;

/// ALPN identifier used for write-forward connections.
pub const RESHARE_WRITE_ALPN: &[u8] = b"/kinhive/reshare-write/1";

/// Maximum request/response payload size (bytes).
const MAX_PAYLOAD_BYTES: usize = 256 * 1024;

/// Upper bound on stream setup, request read and response write per connection.
const STREAM_IO_TIMEOUT: Duration = Duration::from_secs(10);

/// How long the handler keeps the connection open after replying, so the close
/// frame does not race the sender's read.
const CLOSE_GRACE: Duration = Duration::from_secs(2);

// ── Wire Types ───────────────────────────────────────────────────────────────

/// One write-forward request: the op plus the Space it targets.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReshareWriteRequest {
    pub space_id: String,
    pub relative_path: String,
    #[serde(default)]
    pub kind: crate::services::reshare_service::ReshareWriteKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime_ms: Option<u64>,
}

impl ReshareWriteRequest {
    pub fn new(op: &ReshareWriteOp) -> Self {
        Self {
            space_id: op.space_id.clone(),
            relative_path: op.relative_path.clone(),
            kind: op.kind,
            content_hash: op.content_hash.clone(),
            size: op.size,
            mtime_ms: op.mtime_ms,
        }
    }

    fn into_op(self) -> ReshareWriteOp {
        ReshareWriteOp {
            space_id: self.space_id,
            relative_path: self.relative_path,
            kind: self.kind,
            content_hash: self.content_hash,
            size: self.size,
            mtime_ms: self.mtime_ms,
        }
    }
}

/// Reply to a write-forward request.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReshareWriteResponse {
    pub ok: bool,
    /// Stable denial/failure code when `ok` is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Whether the change also entered the shared namespace.
    #[serde(default)]
    pub propagated_upstream: bool,
}

impl ReshareWriteResponse {
    fn applied(propagated_upstream: bool) -> Self {
        Self {
            ok: true,
            code: None,
            error: None,
            propagated_upstream,
        }
    }

    fn deny(error: &ReshareError) -> Self {
        Self {
            ok: false,
            code: Some(error.code().to_string()),
            error: Some(error.to_string()),
            propagated_upstream: false,
        }
    }

    fn rejected(code: &str, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: Some(code.to_string()),
            error: Some(message.into()),
            propagated_upstream: false,
        }
    }
}

// ── Protocol Handler (receiver) ──────────────────────────────────────────────

/// Handles incoming write-forward operations.
#[derive(Clone)]
pub struct ReshareWriteHandler {
    ticket_store: Arc<SqliteTicketStore>,
    mirror_state: Arc<MirrorStateStore>,
    blob_share_index: BlobShareIndex,
    docs: Arc<DocsApi>,
    blobs: iroh_blobs::api::Store,
    endpoint: Endpoint,
}

impl std::fmt::Debug for ReshareWriteHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReshareWriteHandler")
            .finish_non_exhaustive()
    }
}

impl ReshareWriteHandler {
    pub fn new(
        ticket_store: Arc<SqliteTicketStore>,
        mirror_state: Arc<MirrorStateStore>,
        blob_share_index: BlobShareIndex,
        docs: Arc<DocsApi>,
        blobs: iroh_blobs::api::Store,
        endpoint: Endpoint,
    ) -> Self {
        Self {
            ticket_store,
            mirror_state,
            blob_share_index,
            docs,
            blobs,
            endpoint,
        }
    }

    /// Resolve the edge, then apply. Public so tests can drive the decision
    /// without a socket.
    pub async fn process(
        &self,
        remote_node_id: String,
        request: ReshareWriteRequest,
    ) -> ReshareWriteResponse {
        let edge = match self
            .ticket_store
            .write_edge_toward(&request.space_id, &remote_node_id)
            .await
        {
            Ok(Some(edge)) => edge,
            Ok(None) => {
                debug!(
                    peer = %remote_node_id,
                    space = %request.space_id,
                    "write-forward denied: no active write edge"
                );
                return ReshareWriteResponse::deny(&ReshareError::NoActiveWriteEdge);
            }
            Err(err) => {
                // Fail closed: an unreadable edge projection never admits a write.
                warn!(error = %err, "write-forward denied: edge lookup failed");
                return ReshareWriteResponse::deny(&ReshareError::Store(err.to_string()));
            }
        };

        let runtime = ReshareRuntime {
            ticket_store: &self.ticket_store,
            mirror_state: &self.mirror_state,
            blob_share_index: &self.blob_share_index,
            docs: &self.docs,
            blobs: &self.blobs,
            endpoint: &self.endpoint,
        };

        match apply_downstream_write(runtime, &edge, &request.into_op()).await {
            Ok(applied) => ReshareWriteResponse::applied(applied.propagated_upstream),
            Err(err) => ReshareWriteResponse::deny(&err),
        }
    }
}

impl ProtocolHandler for ReshareWriteHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote_id = conn.remote_id().to_string();

        let (mut send, mut recv) = match tokio::time::timeout(STREAM_IO_TIMEOUT, conn.accept_bi())
            .await
        {
            Ok(Ok(streams)) => streams,
            Ok(Err(e)) => return Err(io::Error::other(format!("accept_bi failed: {e}")).into()),
            Err(_) => {
                conn.close(VarInt::from_u32(408), b"request timeout");
                return Err(io::Error::new(io::ErrorKind::TimedOut, "accept_bi timed out").into());
            }
        };

        let payload = match tokio::time::timeout(
            STREAM_IO_TIMEOUT,
            recv.read_to_end(MAX_PAYLOAD_BYTES),
        )
        .await
        {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(e)) => return Err(io::Error::other(format!("read failed: {e}")).into()),
            Err(_) => {
                conn.close(VarInt::from_u32(408), b"request timeout");
                return Err(io::Error::new(io::ErrorKind::TimedOut, "read timed out").into());
            }
        };

        let response = match serde_json::from_slice::<ReshareWriteRequest>(&payload) {
            Ok(request) => self.process(remote_id, request).await,
            Err(err) => ReshareWriteResponse::rejected(
                "malformedRequest",
                format!("malformed request: {err}"),
            ),
        };

        let bytes = serde_json::to_vec(&response)
            .map_err(|e| io::Error::other(format!("serialize response failed: {e}")))?;
        match tokio::time::timeout(STREAM_IO_TIMEOUT, send.write_all(&bytes)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(io::Error::other(format!("write failed: {e}")).into()),
            Err(_) => {
                conn.close(VarInt::from_u32(408), b"request timeout");
                return Err(io::Error::new(io::ErrorKind::TimedOut, "write timed out").into());
            }
        }
        send.finish()
            .map_err(|e| io::Error::other(format!("finish failed: {e}")))?;

        if tokio::time::timeout(CLOSE_GRACE, conn.closed())
            .await
            .is_err()
        {
            conn.close(VarInt::from_u32(0), b"done");
        }
        Ok(())
    }
}

// ── Sender (outbound) ────────────────────────────────────────────────────────

/// Send one write-forward op to the re-sharer and wait for its verdict.
pub async fn send_write_op(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    op: &ReshareWriteOp,
) -> Result<ReshareWriteResponse> {
    let conn = endpoint
        .connect(peer, RESHARE_WRITE_ALPN)
        .await
        .context("connect reshare-write")?;

    let (mut send, mut recv) = conn.open_bi().await.context("open_bi")?;

    let request = ReshareWriteRequest::new(op);
    let bytes = serde_json::to_vec(&request).context("serialize write op")?;
    send.write_all(&bytes).await.context("write op")?;
    send.finish().context("finish send")?;

    let reply = recv
        .read_to_end(MAX_PAYLOAD_BYTES)
        .await
        .context("read write-op response")?;
    let response: ReshareWriteResponse =
        serde_json::from_slice(&reply).context("deserialize write-op response")?;

    Ok(response)
}
