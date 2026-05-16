//! Space: the core domain type for a shared content unit.
//!
//! A Space is a named, mutable, access-controlled content graph consisting of:
//! - **Identity**: Stable cryptographic identifier ([`iroh_docs::NamespaceId`])
//! - **Manifest**: Mutable set of entries in an iroh-docs document
//! - **Content**: BLAKE3 content-addressed blobs referenced by manifest entries
//! - **Entitlements**: Cedar policies governing who can read, write, and re-share
//!
//! Analogous to a "torrent" in BitTorrent, but mutable and permission-gated.
//! The NamespaceId never changes regardless of content mutations — it IS the
//! stable identity.

use std::path::PathBuf;

use iroh_docs::CapabilityKind;

/// A locally-known Space (shared content unit).
///
/// This is the domain-level representation. For the HTTP wire type, see
/// [`crate::api_types::Share`].
#[derive(Debug, Clone)]
pub struct Space {
    /// Stable cryptographic identity (derived from iroh-docs namespace keypair).
    pub id: iroh_docs::NamespaceId,
    /// Human-readable name (stored as `meta:name` in the document).
    pub name: Option<String>,
    /// Creation timestamp (stored as `meta:createdAt` in the document).
    pub created_at: Option<String>,
    /// Local filesystem root path (if materialized). Private to this node —
    /// never written to the iroh document to avoid leaking local paths.
    pub root_path: Option<PathBuf>,
    /// Local capability for this space (Read or Write).
    pub capability: CapabilityKind,
}

impl Space {
    /// Whether this node has write capability for the space.
    pub fn is_writable(&self) -> bool {
        matches!(self.capability, CapabilityKind::Write)
    }

    /// Convert to the HTTP API response type.
    pub fn to_api_share(&self) -> crate::api_types::Share {
        crate::api_types::Share {
            id: self.id.to_string(),
            name: self.name.clone(),
            created_at: self.created_at.clone(),
            root_path: self
                .root_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            capability: match self.capability {
                CapabilityKind::Write => crate::handlers::peer_api::ShareCapability::Write,
                CapabilityKind::Read => crate::handlers::peer_api::ShareCapability::Read,
            },
        }
    }
}
