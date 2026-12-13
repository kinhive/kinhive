//! The `/kinhive/space/0` request enum and its response shapes.
//!
//! The variant position is the wire discriminant: FRAME-1 encodes an enum as a
//! positional postcard tag, so position 0 is permanent and a later release
//! appends its requests after it, never renumbering or reusing one. Every
//! request carries its [`Proof`] first.
//!
//! Rung 3b allocates exactly one request: `WindowRenew`. Head subscription,
//! key release, catalog and write submission are deliberately absent — an
//! operation no implemented variant consumes is refused, not reserved.

use serde::{Deserialize, Serialize};

use crate::accept::{CarriesProof, Proof};
use crate::bounded::BoundedVec;
use crate::owned::OwnedWindow;

/// The most windows one renewal response may carry.
pub const MAX_LINE_SET: usize = 64;

/// The grant's line set at one cycle: one window per line.
pub type LineSet = BoundedVec<OwnedWindow, MAX_LINE_SET>;

/// The operation a `/kinhive/space/0` request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceOp {
    /// Renew the presented grant's line set at the next cycle.
    WindowRenew,
}

/// A `/kinhive/space/0` control request.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpaceRequest {
    /// Renews the grant line the presented window belongs to.
    ///
    /// The response is the grant's whole line set at the next cycle, so a
    /// permanent position never has to widen its response type.
    WindowRenew {
        /// The caller's current window, presented as proof.
        proof: Proof,
    },
}

impl irpc::Service for SpaceRequest {
    type Message = ();
}

impl CarriesProof for SpaceRequest {
    type Op = SpaceOp;

    fn proof(&self) -> &Proof {
        match self {
            Self::WindowRenew { proof } => proof,
        }
    }

    fn operation(&self) -> SpaceOp {
        match self {
            Self::WindowRenew { .. } => SpaceOp::WindowRenew,
        }
    }
}

/// Encodes a request as one FRAME-1 frame: a varint body length, then the body.
pub fn encode_request_frame(request: &SpaceRequest) -> Result<Vec<u8>, postcard::Error> {
    let body = postcard::to_stdvec(request)?;
    let mut frame = postcard::to_stdvec(&(body.len() as u64))?;
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// Encodes a line set as one response payload.
pub fn encode_line_set(set: &LineSet) -> Result<Vec<u8>, postcard::Error> {
    postcard::to_stdvec(set)
}

/// Decodes a line set from a response payload.
pub fn decode_line_set(bytes: &[u8]) -> Result<LineSet, postcard::Error> {
    postcard::from_bytes(bytes)
}

/// Encodes a window as postcard bytes in lowercase hex.
pub fn encode_window_hex(window: &OwnedWindow) -> Option<String> {
    let bytes = postcard::to_stdvec(window).ok()?;
    Some(hex::encode(bytes))
}

/// Decodes a window encoded by [`encode_window_hex`].
pub fn decode_window_hex(encoded: &str) -> Option<OwnedWindow> {
    let bytes = hex::decode(encoded).ok()?;
    postcard::from_bytes(&bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::{SpaceOp, SpaceRequest};
    use crate::accept::{CarriesProof, Proof};
    use crate::owned::{DeviceCertificate, OwnedWindowBody, WINDOW_VERSION, sign_window};
    use crate::rights::WindowRights;
    use crate::{SpaceId, WriteScope};
    use iroh::{EndpointId, SecretKey};

    fn proof(holder: EndpointId) -> Proof {
        let anchor = SecretKey::generate();
        let device = SecretKey::generate();
        let certificate =
            DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("certificate");
        let body = OwnedWindowBody {
            version: WINDOW_VERSION,
            anchor: SpaceId::from_bytes(*anchor.public().as_bytes()),
            certificate,
            holder,
            rights: WindowRights::fetch(),
            write_scope: None::<WriteScope>,
            not_before: 1_800_000_000,
            expiry: 1_800_000_600,
            capability_id: [1u8; 16],
            line_id: [2u8; 16],
            grant_id: [3u8; 16],
            cycle: 0,
            epoch: 0,
            predecessor: None,
            extension: None,
        };
        Proof::Owned(sign_window(body, &device).expect("window"))
    }

    #[test]
    fn window_renew_is_position_zero() {
        let holder = SecretKey::generate().public();
        let request = SpaceRequest::WindowRenew {
            proof: proof(holder),
        };
        let frame = postcard::to_stdvec(&request).expect("encode request");
        assert_eq!(
            frame[0], 0,
            "the first allocated request is discriminant zero"
        );
        assert_eq!(request.operation(), SpaceOp::WindowRenew);
        assert!(matches!(request.proof(), Proof::Owned(_)));

        let decoded: SpaceRequest = postcard::from_bytes(&frame).expect("decode request");
        assert_eq!(decoded, request);
    }
}
