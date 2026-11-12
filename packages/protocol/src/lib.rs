//! Reusable Space wire protocol and identity primitives for Kinhive.
//!
//! Licensed under `MIT OR Apache-2.0` (`publish = false` while pre-release).
//! See `packages/protocol/WIRE.md` for the `/kinhive/space/0` framing rules.

#![warn(clippy::print_stdout, clippy::print_stderr)]

pub mod id;

pub use id::{SpaceCapability, SpaceId, SpaceIdParseError};
