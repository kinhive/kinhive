//! Length-capped deserializers for protocol fields.
//!
//! Every variable-length field of a control-plane artefact is bounded, so a
//! frame can never make the decoder reserve memory on a length the peer chose.
//! The encoding matches a plain `Vec`, so a bounded field and its unbounded
//! counterpart share one wire layout.
//!
//! The bound is enforced twice: from the declared element count when the format
//! reports it, and from the elements that actually arrive. A frame that
//! declares more than the bound never reserves for the declared count, and a
//! frame that carries more than the bound fails as soon as the extra element
//! arrives. A frame that declares more than it carries is truncated, which the
//! framing layer reports as end-of-input.

use std::fmt;
use std::marker::PhantomData;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Failure to decode or construct a bounded field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundError {
    /// A byte string declared more bytes than its maximum.
    BytesAboveMax {
        /// The length the frame declared, or `max + 1` when the frame carried
        /// more elements than it declared.
        declared: u64,
        /// The maximum the type allows.
        max: usize,
    },
    /// A sequence declared more items than its maximum.
    ItemsAboveMax {
        /// The item count the frame declared, or `max + 1` when the frame
        /// carried more items than it declared.
        declared: u64,
        /// The maximum the type allows.
        max: usize,
    },
}

impl fmt::Display for BoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BytesAboveMax { declared, max } => {
                write!(f, "declared length {declared} exceeds maximum {max}")
            }
            Self::ItemsAboveMax { declared, max } => {
                write!(f, "declared item count {declared} exceeds maximum {max}")
            }
        }
    }
}

impl std::error::Error for BoundError {}

struct BoundedVisitor<T, const MAX: usize> {
    bytes: bool,
    item: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for BoundedVisitor<T, MAX> {
    type Value = Vec<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at most {MAX} elements")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let hint = seq.size_hint();
        if let Some(declared) = hint
            && declared > MAX
        {
            return Err(de::Error::custom(self.error(declared as u64)));
        }
        let mut items = Vec::with_capacity(hint.unwrap_or(0).min(MAX));
        while let Some(item) = seq.next_element()? {
            if items.len() >= MAX {
                return Err(de::Error::custom(self.error(MAX as u64 + 1)));
            }
            items.push(item);
        }
        Ok(items)
    }
}

impl<T, const MAX: usize> BoundedVisitor<T, MAX> {
    fn error(&self, declared: u64) -> BoundError {
        if self.bytes {
            BoundError::BytesAboveMax { declared, max: MAX }
        } else {
            BoundError::ItemsAboveMax { declared, max: MAX }
        }
    }
}

/// A byte string of at most `MAX` bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct BoundedBytes<const MAX: usize>(Vec<u8>);

impl<const MAX: usize> BoundedBytes<MAX> {
    /// Builds a bounded byte string, refusing anything longer than `MAX`.
    pub fn new(bytes: impl Into<Vec<u8>>) -> Result<Self, BoundError> {
        let bytes = bytes.into();
        if bytes.len() > MAX {
            return Err(BoundError::BytesAboveMax {
                declared: bytes.len() as u64,
                max: MAX,
            });
        }
        Ok(Self(bytes))
    }

    /// The bytes this value holds.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The number of bytes this value holds.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this value holds no bytes.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<const MAX: usize> Serialize for BoundedBytes<MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for BoundedBytes<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_seq(BoundedVisitor::<u8, MAX> {
                bytes: true,
                item: PhantomData,
            })
            .map(Self)
    }
}

/// A sequence of at most `MAX` items.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct BoundedVec<T, const MAX: usize>(Vec<T>);

impl<T, const MAX: usize> BoundedVec<T, MAX> {
    /// Builds a bounded sequence, refusing anything longer than `MAX`.
    pub fn new(items: impl Into<Vec<T>>) -> Result<Self, BoundError> {
        let items = items.into();
        if items.len() > MAX {
            return Err(BoundError::ItemsAboveMax {
                declared: items.len() as u64,
                max: MAX,
            });
        }
        Ok(Self(items))
    }

    /// The items this value holds.
    pub fn as_slice(&self) -> &[T] {
        &self.0
    }

    /// The number of items this value holds.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this value holds no items.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T: Serialize, const MAX: usize> Serialize for BoundedVec<T, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for BoundedVec<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer
            .deserialize_seq(BoundedVisitor::<T, MAX> {
                bytes: false,
                item: PhantomData,
            })
            .map(Self)
    }
}

#[cfg(test)]
mod tests {
    use super::{BoundError, BoundedBytes, BoundedVec};

    fn is_bound_error<T: serde::de::DeserializeOwned>(frame: &[u8]) -> bool {
        matches!(
            postcard::from_bytes::<T>(frame),
            Err(postcard::Error::SerdeDeCustom)
        )
    }

    #[test]
    fn bounded_bytes_rejects_oversize_prefix_before_allocating() {
        let mut frame = postcard::to_stdvec(&9u64).expect("encode length");
        frame.extend_from_slice(&[0u8; 9]);
        assert!(
            is_bound_error::<BoundedBytes<8>>(&frame),
            "a declared length above the bound fails as a bound error"
        );

        let mut frame = postcard::to_stdvec(&(u64::MAX - 1)).expect("encode length");
        frame.extend_from_slice(&[0u8; 9]);
        assert!(
            is_bound_error::<BoundedBytes<8>>(&frame),
            "a length near u64::MAX fails as a bound error"
        );

        let mut frame = postcard::to_stdvec(&9u64).expect("encode length");
        frame.extend_from_slice(&[0u8; 4]);
        assert!(
            matches!(
                postcard::from_bytes::<BoundedBytes<8>>(&frame),
                Err(postcard::Error::DeserializeUnexpectedEnd)
            ),
            "a frame that carries fewer bytes than it declares is truncated"
        );
    }

    #[test]
    fn bounded_vec_rejects_count_above_max() {
        let mut frame = postcard::to_stdvec(&3u32).expect("encode count");
        frame.extend_from_slice(&[0u8; 3]);
        assert!(
            is_bound_error::<BoundedVec<u32, 2>>(&frame),
            "a declared count above the bound fails as a bound error"
        );
    }

    #[test]
    fn bounded_types_round_trip_at_max_and_match_vec_encoding() {
        let bytes = BoundedBytes::<4>::new(vec![1u8, 2, 3, 4]).expect("within bound");
        let bounded = postcard::to_stdvec(&bytes).expect("encode");
        let plain = postcard::to_stdvec(&vec![1u8, 2, 3, 4]).expect("encode");
        assert_eq!(bounded, plain);
        assert_eq!(
            postcard::from_bytes::<BoundedBytes<4>>(&plain).expect("decode"),
            bytes
        );

        let items = BoundedVec::<u16, 3>::new(vec![7u16, 8, 9]).expect("within bound");
        let bounded = postcard::to_stdvec(&items).expect("encode");
        let plain = postcard::to_stdvec(&vec![7u16, 8, 9]).expect("encode");
        assert_eq!(bounded, plain);
        assert_eq!(
            postcard::from_bytes::<BoundedVec<u16, 3>>(&plain).expect("decode"),
            items
        );

        assert_eq!(
            BoundedBytes::<2>::new(vec![0u8; 3]),
            Err(BoundError::BytesAboveMax {
                declared: 3,
                max: 2
            })
        );
        assert_eq!(
            BoundedVec::<u8, 2>::new(vec![0u8; 3]),
            Err(BoundError::ItemsAboveMax {
                declared: 3,
                max: 2
            })
        );
    }
}
