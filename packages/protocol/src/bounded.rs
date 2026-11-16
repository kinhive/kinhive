//! Deserializer-bounded byte and sequence wrappers.
//!
//! `irpc` decodes the full outer `postcard` request frame before handler code
//! executes. While `irpc::rpc::MAX_MESSAGE_SIZE` (`16 MiB`) caps the raw frame
//! buffer (`vec![0; size]`), an unbounded `Vec<u8>` or `Vec<Vec<u8>>` inside a
//! request struct can still trigger large inner allocations during deserialization
//! before capability verification runs. [`BoundedBytes`] and [`BoundedVec`]
//! reject length prefixes exceeding `MAX` inside their `serde::Deserialize`
//! visitors before allocating beyond `MAX`.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::ser::{Serialize, Serializer};

/// Error returned when a slice or vector exceeds a compile-time `MAX` bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LengthExceededError {
    pub actual: usize,
    pub max: usize,
}

impl fmt::Display for LengthExceededError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "length {} exceeds maximum allowed bound {}",
            self.actual, self.max
        )
    }
}

impl std::error::Error for LengthExceededError {}

/// Byte buffer bounded at compile time to at most `MAX` bytes.
///
/// Serializes identically to a byte slice (`serialize_bytes`) and rejects
/// length prefixes above `MAX` inside its [`Deserialize`](serde::Deserialize)
/// visitor before copying or retaining oversized buffers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct BoundedBytes<const MAX: usize>(Vec<u8>);

impl<const MAX: usize> BoundedBytes<MAX> {
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn try_from_vec(bytes: Vec<u8>) -> Result<Self, LengthExceededError> {
        if bytes.len() > MAX {
            return Err(LengthExceededError {
                actual: bytes.len(),
                max: MAX,
            });
        }
        Ok(Self(bytes))
    }

    pub fn try_from_slice(bytes: &[u8]) -> Result<Self, LengthExceededError> {
        if bytes.len() > MAX {
            return Err(LengthExceededError {
                actual: bytes.len(),
                max: MAX,
            });
        }
        Ok(Self(bytes.to_vec()))
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.0
    }
}

impl<const MAX: usize> Deref for BoundedBytes<MAX> {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<const MAX: usize> AsRef<[u8]> for BoundedBytes<MAX> {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl<const MAX: usize> TryFrom<Vec<u8>> for BoundedBytes<MAX> {
    type Error = LengthExceededError;

    fn try_from(value: Vec<u8>) -> Result<Self, Self::Error> {
        Self::try_from_vec(value)
    }
}

impl<const MAX: usize> TryFrom<&[u8]> for BoundedBytes<MAX> {
    type Error = LengthExceededError;

    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        Self::try_from_slice(value)
    }
}

impl<const MAX: usize> Serialize for BoundedBytes<MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de, const MAX: usize> serde::Deserialize<'de> for BoundedBytes<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BoundedBytesVisitor<const MAX: usize>;

        impl<'de, const MAX: usize> Visitor<'de> for BoundedBytesVisitor<MAX> {
            type Value = BoundedBytes<MAX>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "a byte array of at most {MAX} bytes")
            }

            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
                BoundedBytes::try_from_slice(v).map_err(E::custom)
            }

            fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Self::Value, E> {
                BoundedBytes::try_from_vec(v).map_err(E::custom)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                if let Some(hint) = seq.size_hint()
                    && hint > MAX
                {
                    return Err(de::Error::custom(LengthExceededError {
                        actual: hint,
                        max: MAX,
                    }));
                }
                let cap = seq.size_hint().unwrap_or(0).min(MAX);
                let mut out = Vec::with_capacity(cap);
                while let Some(byte) = seq.next_element::<u8>()? {
                    if out.len() == MAX {
                        return Err(de::Error::custom(LengthExceededError {
                            actual: MAX + 1,
                            max: MAX,
                        }));
                    }
                    out.push(byte);
                }
                Ok(BoundedBytes(out))
            }
        }

        deserializer.deserialize_bytes(BoundedBytesVisitor::<MAX>)
    }
}

/// Sequence wrapper bounded at compile time to at most `MAX` elements.
///
/// Rejects `size_hint() > MAX` before allocating and stops pushing once `MAX`
/// elements have been read, preventing inner fan-out amplification on nested
/// collections (`BoundedVec<BoundedBytes<M>, N>`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BoundedVec<T, const MAX: usize>(Vec<T>);

impl<T, const MAX: usize> Default for BoundedVec<T, MAX> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T, const MAX: usize> BoundedVec<T, MAX> {
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    pub fn try_from_vec(items: Vec<T>) -> Result<Self, LengthExceededError> {
        if items.len() > MAX {
            return Err(LengthExceededError {
                actual: items.len(),
                max: MAX,
            });
        }
        Ok(Self(items))
    }

    pub fn as_slice(&self) -> &[T] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<T> {
        self.0
    }
}

impl<T, const MAX: usize> Deref for BoundedVec<T, MAX> {
    type Target = [T];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T, const MAX: usize> AsRef<[T]> for BoundedVec<T, MAX> {
    fn as_ref(&self) -> &[T] {
        &self.0
    }
}

impl<T, const MAX: usize> TryFrom<Vec<T>> for BoundedVec<T, MAX> {
    type Error = LengthExceededError;

    fn try_from(value: Vec<T>) -> Result<Self, Self::Error> {
        Self::try_from_vec(value)
    }
}

impl<T: Serialize, const MAX: usize> Serialize for BoundedVec<T, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de, T: serde::Deserialize<'de>, const MAX: usize> serde::Deserialize<'de>
    for BoundedVec<T, MAX>
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BoundedVecVisitor<T, const MAX: usize>(PhantomData<T>);

        impl<'de, T: serde::Deserialize<'de>, const MAX: usize> Visitor<'de> for BoundedVecVisitor<T, MAX> {
            type Value = BoundedVec<T, MAX>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "a sequence of at most {MAX} elements")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                if let Some(hint) = seq.size_hint()
                    && hint > MAX
                {
                    return Err(de::Error::custom(LengthExceededError {
                        actual: hint,
                        max: MAX,
                    }));
                }
                let cap = seq.size_hint().unwrap_or(0).min(MAX);
                let mut out = Vec::with_capacity(cap);
                while let Some(item) = seq.next_element::<T>()? {
                    if out.len() == MAX {
                        return Err(de::Error::custom(LengthExceededError {
                            actual: MAX + 1,
                            max: MAX,
                        }));
                    }
                    out.push(item);
                }
                Ok(BoundedVec(out))
            }
        }

        deserializer.deserialize_seq(BoundedVecVisitor::<T, MAX>(PhantomData))
    }
}

#[cfg(test)]
mod tests {
    use super::{BoundedBytes, BoundedVec, LengthExceededError};

    #[test]
    fn bounded_bytes_round_trips_up_to_cap_and_rejects_above() {
        let ok = BoundedBytes::<8>::try_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8])
            .expect("8 bytes fit in MAX=8");
        let encoded = postcard::to_stdvec(&ok).expect("encode");
        let decoded: BoundedBytes<8> = postcard::from_bytes(&encoded).expect("decode");
        assert_eq!(decoded.as_slice(), &[1, 2, 3, 4, 5, 6, 7, 8]);

        assert_eq!(
            BoundedBytes::<8>::try_from_slice(&[0u8; 9]),
            Err(LengthExceededError { actual: 9, max: 8 })
        );

        let oversized_wire = postcard::to_stdvec(&vec![0xabu8; 64]).expect("encode raw vec");
        let err = postcard::from_bytes::<BoundedBytes<8>>(&oversized_wire)
            .expect_err("wire payload exceeding MAX=8 must fail");
        assert_eq!(err, postcard::Error::SerdeDeCustom);
    }

    #[test]
    fn bounded_vec_round_trips_and_rejects_oversized_length_prefix() {
        let vec_ok = BoundedVec::<u32, 4>::try_from_vec(vec![10, 20, 30, 40]).expect("4 items fit");
        let encoded = postcard::to_stdvec(&vec_ok).expect("encode");
        let decoded: BoundedVec<u32, 4> = postcard::from_bytes(&encoded).expect("decode");
        assert_eq!(decoded.as_slice(), &[10, 20, 30, 40]);

        assert_eq!(
            BoundedVec::<u32, 4>::try_from_vec(vec![1, 2, 3, 4, 5]),
            Err(LengthExceededError { actual: 5, max: 4 })
        );

        let oversized_wire =
            postcard::to_stdvec(&vec![1u32, 2, 3, 4, 5]).expect("encode 5 elements");
        let err = postcard::from_bytes::<BoundedVec<u32, 4>>(&oversized_wire)
            .expect_err("wire sequence exceeding MAX=4 must fail");
        assert_eq!(err, postcard::Error::SerdeDeCustom);
    }
}
