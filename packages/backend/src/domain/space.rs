//! Space: the core domain type for a shared content unit.
//!
//! A Space is a named, mutable, access-controlled content graph consisting of:
//! - **Identity**: Stable 32-byte cryptographic identifier ([`SpaceId`])
//! - **Manifest**: Mutable set of entries in the Space's document
//! - **Content**: BLAKE3 content-addressed blobs referenced by manifest entries
//! - **Entitlements**: Cedar policies governing who can read, write, and re-share
//!
//! Analogous to a "torrent" in BitTorrent, but mutable and permission-gated.
//! The [`SpaceId`] never changes regardless of content mutations — it IS the
//! stable identity.

use std::path::PathBuf;

pub use kinhive_protocol::id::{SpaceCapability, SpaceId, SpaceIdParseError};

/// A locally-known Space (shared content unit).
///
/// This is the domain-level representation. For the HTTP wire type, see
/// [`crate::api_types::Share`].
#[derive(Debug, Clone)]
pub struct Space {
    /// Stable cryptographic identity.
    pub id: SpaceId,
    /// Human-readable name (stored as `meta:name` in the document).
    pub name: Option<String>,
    /// Creation timestamp (stored as `meta:createdAt` in the document).
    pub created_at: Option<String>,
    /// Local filesystem root path (if materialized). Private to this node —
    /// never written to the document to avoid leaking local paths.
    pub root_path: Option<PathBuf>,
    /// Local capability for this space (Read or Write).
    pub capability: SpaceCapability,
}

impl Space {
    /// Whether this node has write capability for the space.
    pub fn is_writable(&self) -> bool {
        matches!(self.capability, SpaceCapability::Write)
    }
}
