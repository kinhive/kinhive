//! Rights vocabulary for the two control-plane artefacts.
//!
//! An owned capability window and a frozen receipt carry different sets. Both
//! are encoded as one bitfield byte and reject any pattern outside their set at
//! decode time, so a verifier never has to guess what a combination means.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// One owner-minted right over a Space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Right {
    /// Pull ciphertext blobs and encrypted pages, and learn the heads,
    /// catalog entries and content hashes they are addressed by.
    Fetch,
    /// Receive key material, which implies [`Right::Fetch`].
    Read,
    /// Submit changes, which is minted only together with [`Right::Read`].
    Write,
}

impl Right {
    /// The bit this right occupies in a rights field.
    pub const fn bit(self) -> u8 {
        match self {
            Self::Fetch => 0b001,
            Self::Read => 0b010,
            Self::Write => 0b100,
        }
    }
}

impl fmt::Display for Right {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch => f.write_str("fetch"),
            Self::Read => f.write_str("read"),
            Self::Write => f.write_str("write"),
        }
    }
}

/// Failure to build or decode a rights field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RightsError {
    /// No right was set.
    Empty,
    /// Read was set without Fetch.
    ReadWithoutFetch,
    /// Write was set without Read.
    WriteWithoutRead,
    /// A bit outside the vocabulary was set.
    UnknownBit,
    /// The pattern is not permitted for this artefact.
    NotPermitted,
}

impl fmt::Display for RightsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("no right is set"),
            Self::ReadWithoutFetch => f.write_str("read is set without fetch"),
            Self::WriteWithoutRead => f.write_str("write is set without read"),
            Self::UnknownBit => f.write_str("rights carry a bit outside the vocabulary"),
            Self::NotPermitted => f.write_str("the right set is not permitted for this artefact"),
        }
    }
}

impl std::error::Error for RightsError {}

const FETCH: u8 = Right::Fetch.bit();
const READ: u8 = Right::Read.bit();
const WRITE: u8 = Right::Write.bit();
const VOCABULARY: u8 = FETCH | READ | WRITE;

fn fold(rights: &[Right]) -> u8 {
    rights.iter().fold(0u8, |bits, right| bits | right.bit())
}

fn check_owned_implications(bits: u8) -> Result<u8, RightsError> {
    if bits & !VOCABULARY != 0 {
        return Err(RightsError::UnknownBit);
    }
    if bits == 0 {
        return Err(RightsError::Empty);
    }
    if bits & READ != 0 && bits & FETCH == 0 {
        return Err(RightsError::ReadWithoutFetch);
    }
    if bits & WRITE != 0 && bits & READ == 0 {
        return Err(RightsError::WriteWithoutRead);
    }
    Ok(bits)
}

/// The rights an owned capability window may carry.
///
/// Valid sets are `{Fetch}`, `{Fetch, Read}` and `{Fetch, Read, Write}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowRights(u8);

impl WindowRights {
    /// Builds a window rights set, refusing any combination outside the three
    /// valid ones.
    pub fn new(rights: &[Right]) -> Result<Self, RightsError> {
        check_owned_implications(fold(rights)).map(Self)
    }

    /// Fetch only.
    pub const fn fetch() -> Self {
        Self(FETCH)
    }

    /// Fetch and Read.
    pub const fn fetch_read() -> Self {
        Self(FETCH | READ)
    }

    /// Fetch, Read and Write.
    pub const fn fetch_read_write() -> Self {
        Self(FETCH | READ | WRITE)
    }

    /// Whether this set contains `right`.
    pub const fn contains(self, right: Right) -> bool {
        self.0 & right.bit() != 0
    }

    /// The wire bitfield.
    pub const fn bits(self) -> u8 {
        self.0
    }
}

impl Serialize for WindowRights {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for WindowRights {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bits = u8::deserialize(deserializer)?;
        check_owned_implications(bits)
            .map(Self)
            .map_err(de::Error::custom)
    }
}

/// The rights a frozen receipt may carry.
///
/// Valid sets are `{Fetch}` and `{Fetch, Read}`; the receipt never carries
/// Write, because a frozen Space never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReceiptRights(u8);

impl ReceiptRights {
    /// Builds a receipt rights set, refusing anything but Fetch or Fetch and
    /// Read.
    pub fn new(rights: &[Right]) -> Result<Self, RightsError> {
        if rights.contains(&Right::Write) {
            return Err(RightsError::NotPermitted);
        }
        let bits = check_owned_implications(fold(rights))?;
        Ok(Self(bits))
    }

    /// Fetch only.
    pub const fn fetch() -> Self {
        Self(FETCH)
    }

    /// Fetch and Read.
    pub const fn fetch_read() -> Self {
        Self(FETCH | READ)
    }

    /// Whether this set contains `right`.
    pub const fn contains(self, right: Right) -> bool {
        self.0 & right.bit() != 0
    }

    /// The wire bitfield.
    pub const fn bits(self) -> u8 {
        self.0
    }
}

impl Serialize for ReceiptRights {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ReceiptRights {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bits = u8::deserialize(deserializer)?;
        let bits = check_owned_implications(bits).map_err(de::Error::custom)?;
        if bits & WRITE != 0 {
            return Err(de::Error::custom(RightsError::NotPermitted));
        }
        Ok(Self(bits))
    }
}

#[cfg(test)]
mod tests {
    use super::{ReceiptRights, Right, RightsError, WindowRights};

    #[test]
    fn valid_right_sets_encode_and_round_trip() {
        for set in [
            WindowRights::fetch(),
            WindowRights::fetch_read(),
            WindowRights::fetch_read_write(),
        ] {
            let encoded = postcard::to_stdvec(&set).expect("encode");
            let decoded: WindowRights = postcard::from_bytes(&encoded).expect("decode");
            assert_eq!(decoded, set);
        }

        for set in [ReceiptRights::fetch(), ReceiptRights::fetch_read()] {
            let encoded = postcard::to_stdvec(&set).expect("encode");
            let decoded: ReceiptRights = postcard::from_bytes(&encoded).expect("decode");
            assert_eq!(decoded, set);
        }
    }

    #[test]
    fn invalid_patterns_are_refused_at_construction_and_decode() {
        assert_eq!(WindowRights::new(&[]), Err(RightsError::Empty));
        assert_eq!(
            WindowRights::new(&[Right::Read]),
            Err(RightsError::ReadWithoutFetch)
        );
        assert_eq!(
            WindowRights::new(&[Right::Fetch, Right::Write]),
            Err(RightsError::WriteWithoutRead)
        );

        for bits in [0u8, 0b010, 0b100, 0b110, 0b1000] {
            let encoded = postcard::to_stdvec(&bits).expect("encode");
            assert!(
                postcard::from_bytes::<WindowRights>(&encoded).is_err(),
                "bits {bits:#b} must not decode as window rights"
            );
        }
    }

    #[test]
    fn receipts_refuse_write_at_construction_and_decode() {
        assert_eq!(
            ReceiptRights::new(&[Right::Fetch, Right::Write]),
            Err(RightsError::NotPermitted)
        );
        assert_eq!(
            ReceiptRights::new(&[Right::Fetch, Right::Read, Right::Write]),
            Err(RightsError::NotPermitted)
        );

        let encoded = postcard::to_stdvec(&0b111u8).expect("encode");
        assert!(postcard::from_bytes::<ReceiptRights>(&encoded).is_err());
    }
}
