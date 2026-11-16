//! Reusable Space wire protocol and identity primitives for Kinhive.
//!
//! Licensed under `MIT OR Apache-2.0` (`publish = false` while pre-release).
//! See `packages/protocol/WIRE.md` for the `/kinhive/space/0` framing rules.

#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod bounded;
pub mod capability;
pub mod id;
pub mod space;

pub use bounded::{BoundedBytes, BoundedVec, LengthExceededError};
pub use capability::{
    CAPABILITY_WIRE_V0, Capability, CapabilityError, CapabilityVerifier,
    MAX_CAPABILITY_PROOF_BYTES, Verified,
};
pub use id::{SpaceCapability, SpaceId, SpaceIdParseError};
pub use space::{
    DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_DECODE_FAILURES, DEFAULT_MAX_IN_FLIGHT_FRAMES,
    DEFAULT_MAX_STRIKES, ERR_DECODE_LIMIT, ERR_IDLE_TIMEOUT, ERR_STRIKE_LIMIT, ERR_UNAUTHORIZED,
    SPACE_ALPN, SpaceProtocol, SpaceProtocolConfig, SpaceRequestDispatcher, StrikeBudget,
    StrikeDecision,
};
