//! The `/kinhive/space/0` request enum and its response shapes.
//!
//! The variant position is the wire discriminant: FRAME-1 encodes an enum as a
//! positional postcard tag, so position 0 is permanent and a later release
//! appends its requests after it, never renumbering or reusing one. Every
//! request carries its [`Proof`] first.
//!
//! The allocated requests are `WindowRenew` (0), `Head` (1) and `KeyRelease`
//! (2). An operation no implemented variant consumes is refused with
//! `OperationNotImplemented`, not reserved.

use serde::{Deserialize, Serialize};

use crate::accept::{CarriesProof, Proof};
use crate::bounded::BoundedVec;
use crate::head::{HeadError, MAX_HEAD_BYTES, SignedHead};
use crate::owned::OwnedWindow;

/// The most windows one renewal response may carry.
pub const MAX_LINE_SET: usize = 64;

/// The largest encoding of a `Head` response.
pub const MAX_HEAD_RESPONSE_BYTES: usize = MAX_HEAD_BYTES + 1;

/// The grant's line set at one cycle: one window per line.
pub type LineSet = BoundedVec<OwnedWindow, MAX_LINE_SET>;

/// The operation a `/kinhive/space/0` request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpaceOp {
    /// Renew the presented grant's line set at the next cycle.
    WindowRenew,
    /// Ask for the newest signed manifest head this node holds for the Space.
    Head,
    /// Ask for the current key epoch of the Space.
    KeyRelease,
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
    /// Asks for the newest signed manifest head this node holds for the
    /// window's Space, with its certificate chain.
    Head {
        /// The caller's current window, presented as proof.
        proof: Proof,
    },
    /// Asks for the current key epoch's number and key.
    KeyRelease {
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
            Self::WindowRenew { proof } | Self::Head { proof } | Self::KeyRelease { proof } => {
                proof
            }
        }
    }

    fn operation(&self) -> SpaceOp {
        match self {
            Self::WindowRenew { .. } => SpaceOp::WindowRenew,
            Self::Head { .. } => SpaceOp::Head,
            Self::KeyRelease { .. } => SpaceOp::KeyRelease,
        }
    }
}

/// A `KeyRelease` response: the current key epoch's number and key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyReleaseResponse {
    /// The current key epoch number.
    pub epoch: u64,
    /// The current epoch key.
    pub key: [u8; 32],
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

/// Encodes a `Head` response: the newest head this node holds, or `None`.
pub fn encode_head_response(head: Option<&SignedHead>) -> Result<Vec<u8>, HeadError> {
    let bytes = postcard::to_stdvec(&head).map_err(|_| HeadError::TooLarge { bytes: 0 })?;
    if bytes.len() > MAX_HEAD_RESPONSE_BYTES {
        return Err(HeadError::TooLarge { bytes: bytes.len() });
    }
    Ok(bytes)
}

/// Decodes a `Head` response, refusing an over-long frame before decoding it.
pub fn decode_head_response(bytes: &[u8]) -> Result<Option<SignedHead>, HeadError> {
    if bytes.len() > MAX_HEAD_RESPONSE_BYTES {
        return Err(HeadError::TooLarge { bytes: bytes.len() });
    }
    postcard::from_bytes(bytes).map_err(|_| HeadError::TooLarge { bytes: bytes.len() })
}

/// Encodes a `KeyRelease` response as one payload.
pub fn encode_key_release_response(
    response: &KeyReleaseResponse,
) -> Result<Vec<u8>, postcard::Error> {
    postcard::to_stdvec(response)
}

/// Decodes a `KeyRelease` response.
pub fn decode_key_release_response(bytes: &[u8]) -> Result<KeyReleaseResponse, postcard::Error> {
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
    use super::{
        KeyReleaseResponse, SpaceOp, SpaceRequest, decode_head_response,
        decode_key_release_response, encode_head_response, encode_key_release_response,
    };
    use crate::WriteScope;
    use crate::accept::{CarriesProof, Proof};
    use crate::bounded::BoundedVec;
    use crate::head::{HEAD_VERSION, HeadBody, SignedHead, TermCertificate, sign_head};
    use crate::id::SpaceId;
    use crate::owned::{DeviceCertificate, OwnedWindowBody, WINDOW_VERSION, sign_window};
    use crate::rights::WindowRights;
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

    fn signed_head() -> SignedHead {
        let anchor = SecretKey::generate();
        let device = SecretKey::generate();
        let body = HeadBody {
            version: HEAD_VERSION,
            space: SpaceId::from_bytes(*anchor.public().as_bytes()),
            term: 1,
            key_epoch: 0,
            seq: 0,
            root: [5u8; 32],
            prev: None,
            timestamp: 1_800_000_000,
            envelopes: None,
            denied_grants: BoundedVec::default(),
            denied_nodes: BoundedVec::default(),
        };
        sign_head(
            body,
            TermCertificate::issue(&anchor, device.public(), 1).expect("term"),
            DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("cert"),
            &device,
        )
        .expect("head")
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

    #[test]
    fn head_and_key_release_follow_window_renew() {
        let holder = SecretKey::generate().public();
        let head_request = SpaceRequest::Head {
            proof: proof(holder),
        };
        let release_request = SpaceRequest::KeyRelease {
            proof: proof(holder),
        };

        let head_frame = postcard::to_stdvec(&head_request).expect("encode head");
        let release_frame = postcard::to_stdvec(&release_request).expect("encode release");
        assert_eq!(head_frame[0], 1, "Head takes position 1");
        assert_eq!(release_frame[0], 2, "KeyRelease takes position 2");
        assert_eq!(head_request.operation(), SpaceOp::Head);
        assert_eq!(release_request.operation(), SpaceOp::KeyRelease);

        assert_eq!(
            postcard::from_bytes::<SpaceRequest>(&head_frame).expect("decode head"),
            head_request
        );
        assert_eq!(
            postcard::from_bytes::<SpaceRequest>(&release_frame).expect("decode release"),
            release_request
        );

        // An unallocated discriminant is a decode failure, not a request.
        let mut unknown = release_frame;
        unknown[0] = 3;
        assert!(postcard::from_bytes::<SpaceRequest>(&unknown).is_err());

        // The response shapes round-trip too.
        let signed = signed_head();
        let encoded = encode_head_response(Some(&signed)).expect("encode head response");
        assert_eq!(
            decode_head_response(&encoded).expect("decode head response"),
            Some(signed)
        );
        let none = encode_head_response(None).expect("encode empty");
        assert_eq!(decode_head_response(&none).expect("decode empty"), None);

        let response = KeyReleaseResponse {
            epoch: 4,
            key: [9u8; 32],
        };
        let encoded = encode_key_release_response(&response).expect("encode release response");
        assert_eq!(
            decode_key_release_response(&encoded).expect("decode release response"),
            response
        );
    }
}
