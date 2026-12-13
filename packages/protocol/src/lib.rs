//! Reusable Space wire protocol and identity primitives for Kinhive.
//!
//! Licensed under `MIT OR Apache-2.0` (`publish = false` while pre-release).
//! See `packages/protocol/WIRE.md` for the `/kinhive/space/0` contract: the two
//! planes, the framing rules, the two control-plane artefacts and their
//! verifiers.

#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod accept;
pub mod bounded;
pub mod frozen;
pub mod id;
pub mod owned;
pub mod request;
pub mod rights;
pub mod wire;

pub use accept::{AcceptConfig, Admitted, CarriesProof, Dispatch, Proof, SpaceAcceptLoop};
pub use bounded::{BoundError, BoundedBytes, BoundedVec};
pub use frozen::{
    FrozenReceipt, FrozenReceiptBody, ReceiptError, VerifiedReceipt, admit_coverage, sign_receipt,
    verify_receipt,
};
pub use id::{SpaceCapability, SpaceId, SpaceIdParseError};
pub use owned::{
    AllowAll, DenyKey, DenyView, DeviceCertificate, OwnedWindow, OwnedWindowBody, ScopeEntry,
    ScopeError, VerifiedWindow, WINDOW_VERSION, WindowError, WindowExtension, WriteScope,
    sign_window, verify_window,
};
pub use request::{
    LineSet, MAX_LINE_SET, SpaceOp, SpaceRequest, decode_line_set, decode_window_hex,
    encode_line_set, encode_request_frame, encode_window_hex,
};
pub use rights::{ReceiptRights, Right, RightsError, WindowRights};
pub use wire::{MAX_FRAME_SIZE, Outcome, SPACE_ALPN, SpaceErrorCode, StrikeBudget, Verdict};
