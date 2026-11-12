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

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

/// Stable 32-byte cryptographic identity of a Space.
///
/// Serializes on HTTP and event boundaries as 64 lowercase hexadecimal ASCII
/// characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpaceId([u8; 32]);

impl SpaceId {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn to_bytes(&self) -> [u8; 32] {
        self.0
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for SpaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut buf = [0u8; 64];
        for (i, &byte) in self.0.iter().enumerate() {
            buf[i * 2] = HEX[(byte >> 4) as usize];
            buf[i * 2 + 1] = HEX[(byte & 0x0f) as usize];
        }
        f.write_str(std::str::from_utf8(&buf).expect("ascii hex"))
    }
}

/// Error returned when parsing a [`SpaceId`] from a hex string fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpaceIdParseError {
    InvalidLength(usize),
    InvalidHexByte { index: usize },
}

impl fmt::Display for SpaceIdParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength(len) => {
                write!(f, "invalid SpaceId length {len}: expected 64 hex chars")
            }
            Self::InvalidHexByte { index } => {
                write!(f, "invalid hex character in SpaceId at byte {index}")
            }
        }
    }
}

impl std::error::Error for SpaceIdParseError {}

fn decode_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

impl FromStr for SpaceId {
    type Err = SpaceIdParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let raw = s.as_bytes();
        if raw.len() != 64 {
            return Err(SpaceIdParseError::InvalidLength(raw.len()));
        }
        let mut out = [0u8; 32];
        for (i, slot) in out.iter_mut().enumerate() {
            let hi = decode_nibble(raw[i * 2])
                .ok_or(SpaceIdParseError::InvalidHexByte { index: i * 2 })?;
            let lo = decode_nibble(raw[i * 2 + 1])
                .ok_or(SpaceIdParseError::InvalidHexByte { index: i * 2 + 1 })?;
            *slot = (hi << 4) | lo;
        }
        Ok(Self(out))
    }
}

/// Local capability held for a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpaceCapability {
    Read,
    Write,
}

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

#[cfg(test)]
mod tests {
    use super::{SpaceCapability, SpaceId, SpaceIdParseError};
    use std::str::FromStr;

    #[test]
    fn space_id_hex_round_trips_and_accepts_uppercase() {
        let mut bytes = [0u8; 32];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(17).wrapping_add(0x0a);
        }
        let id = SpaceId::from_bytes(bytes);
        let lower = id.to_string();
        assert_eq!(lower.len(), 64);
        assert_eq!(SpaceId::from_str(&lower), Ok(id));
        assert_eq!(SpaceId::from_str(&lower.to_ascii_uppercase()), Ok(id));
        assert_eq!(id.to_bytes(), bytes);
    }

    #[test]
    fn space_id_rejects_wrong_length_and_non_hex() {
        assert_eq!(
            SpaceId::from_str("abcd"),
            Err(SpaceIdParseError::InvalidLength(4))
        );
        let bad = format!("{}zz", "00".repeat(31));
        assert_eq!(
            SpaceId::from_str(&bad),
            Err(SpaceIdParseError::InvalidHexByte { index: 62 })
        );
        assert_ne!(SpaceCapability::Read, SpaceCapability::Write);
    }
}
