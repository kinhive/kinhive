//! Space identity and capability primitives.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Stable 32-byte cryptographic identity of a Space.
///
/// Formats and parses via [`Display`](fmt::Display) / [`FromStr`] as 64
/// hexadecimal ASCII characters (matching `iroh_docs::NamespaceId`), and
/// serializes on binary wire formats as its raw 32-byte array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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
        let mut buf = [0u8; 64];
        hex::encode_to_slice(self.0, &mut buf).expect("32 bytes encode to 64 hex bytes");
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

impl FromStr for SpaceId {
    type Err = SpaceIdParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.len() != 64 {
            return Err(SpaceIdParseError::InvalidLength(s.len()));
        }
        let mut out = [0u8; 32];
        hex::decode_to_slice(s, &mut out).map_err(|err| match err {
            hex::FromHexError::InvalidHexCharacter { index, .. } => {
                SpaceIdParseError::InvalidHexByte { index }
            }
            hex::FromHexError::OddLength | hex::FromHexError::InvalidStringLength => {
                SpaceIdParseError::InvalidLength(s.len())
            }
        })?;
        Ok(Self(out))
    }
}

/// Capability level for a Space (`Read` or `Write`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SpaceCapability {
    Read,
    Write,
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
        assert_eq!(id.as_bytes(), &bytes);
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
    }

    #[test]
    fn space_id_and_capability_postcard_round_trip() {
        let id = SpaceId::from_bytes([0x42; 32]);
        let encoded = postcard::to_stdvec(&(id, SpaceCapability::Write)).expect("encode");
        let decoded: (SpaceId, SpaceCapability) = postcard::from_bytes(&encoded).expect("decode");
        assert_eq!(decoded, (id, SpaceCapability::Write));
        assert_ne!(SpaceCapability::Read, SpaceCapability::Write);
    }
}
