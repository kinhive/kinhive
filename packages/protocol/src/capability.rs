//! Space capability presentation and asynchronous verification boundary.
//!
//! Storage and projection policy stay in the embedding application and enter
//! `kinhive-protocol` through [`CapabilityVerifier`]. `MintPolicy` and concrete
//! delegation wire variants are intentionally omitted until Story #374 Open
//! Question 1 settles the delegation fork, so positional discriminants on
//! `/kinhive/space/0` remain clean.

use std::fmt;
use std::future::Future;

use serde::{Deserialize, Serialize};

use crate::bounded::BoundedBytes;
use crate::id::{SpaceCapability, SpaceId};

/// Wire format version for pre-freeze `/kinhive/space/0` capabilities.
pub const CAPABILITY_WIRE_V0: u8 = 0;

/// Maximum byte length of the opaque cryptographic proof attached to a [`Capability`].
pub const MAX_CAPABILITY_PROOF_BYTES: usize = 512;

/// Holder-bound Space capability presented in the first request of a Space stream.
///
/// Every variable-length field uses [`BoundedBytes`] so unauthenticated
/// `postcard` deserialization cannot trigger unbounded inner allocations before
/// [`CapabilityVerifier::verify`] executes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    pub version: u8,
    pub space: SpaceId,
    pub holder: [u8; 32],
    pub kind: SpaceCapability,
    pub capability_id: [u8; 32],
    pub expires_at_unix_secs: Option<u64>,
    pub proof: BoundedBytes<MAX_CAPABILITY_PROOF_BYTES>,
}

impl Capability {
    pub fn new(
        space: SpaceId,
        holder: [u8; 32],
        kind: SpaceCapability,
        capability_id: [u8; 32],
        expires_at_unix_secs: Option<u64>,
        proof: BoundedBytes<MAX_CAPABILITY_PROOF_BYTES>,
    ) -> Self {
        Self {
            version: CAPABILITY_WIRE_V0,
            space,
            holder,
            kind,
            capability_id,
            expires_at_unix_secs,
            proof,
        }
    }

    /// Returns `true` if `self.kind` satisfies `required` (`Write` satisfies both
    /// `Read` and `Write`; `Read` satisfies only `Read`).
    pub const fn satisfies(&self, required: SpaceCapability) -> bool {
        matches!(
            (self.kind, required),
            (SpaceCapability::Write, _) | (SpaceCapability::Read, SpaceCapability::Read)
        )
    }
}

/// Proof token produced exclusively after [`CapabilityVerifier`] validates a
/// [`Capability`] against the TLS-authenticated peer identity.
#[derive(Debug, PartialEq, Eq)]
pub struct Verified {
    space: SpaceId,
    holder: iroh::PublicKey,
    kind: SpaceCapability,
    capability_id: [u8; 32],
}

impl Verified {
    /// Constructs a [`Verified`] witness inside a [`CapabilityVerifier`]
    /// implementation after all checks have passed.
    pub fn from_verified(cap: &Capability, holder: iroh::PublicKey) -> Self {
        Self {
            space: cap.space,
            holder,
            kind: cap.kind,
            capability_id: cap.capability_id,
        }
    }

    pub const fn space(&self) -> SpaceId {
        self.space
    }

    pub const fn holder(&self) -> iroh::PublicKey {
        self.holder
    }

    pub const fn kind(&self) -> SpaceCapability {
        self.kind
    }

    pub const fn capability_id(&self) -> &[u8; 32] {
        &self.capability_id
    }
}

/// Typed verification failure returned by [`CapabilityVerifier`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapabilityError {
    UnsupportedVersion(u8),
    WrongSpace {
        expected: SpaceId,
        actual: SpaceId,
    },
    WrongPeer,
    InsufficientCapability {
        required: SpaceCapability,
        actual: SpaceCapability,
    },
    Expired {
        expires_at_unix_secs: u64,
        now_unix_secs: u64,
    },
    Revoked,
    InvalidProof,
    VerifierUnavailable,
}

impl fmt::Display for CapabilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported capability wire version {v}"),
            Self::WrongSpace { expected, actual } => {
                write!(f, "capability is for space {actual}, expected {expected}")
            }
            Self::WrongPeer => {
                f.write_str("capability holder does not match TLS-authenticated peer")
            }
            Self::InsufficientCapability { required, actual } => write!(
                f,
                "capability kind {actual:?} does not satisfy required {required:?}"
            ),
            Self::Expired {
                expires_at_unix_secs,
                now_unix_secs,
            } => write!(
                f,
                "capability expired at {expires_at_unix_secs} (now {now_unix_secs})"
            ),
            Self::Revoked => f.write_str("capability has no active grant or was revoked"),
            Self::InvalidProof => f.write_str("capability cryptographic proof is invalid"),
            Self::VerifierUnavailable => {
                f.write_str("capability verifier backing store is unavailable")
            }
        }
    }
}

impl std::error::Error for CapabilityError {}

/// Asynchronous Space capability verifier implemented by the host application.
pub trait CapabilityVerifier: Send + Sync {
    /// Verifies that `cap` is authentic, unrevoked, unexpired, and bound to the
    /// TLS-authenticated `peer`.
    fn verify(
        &self,
        cap: &Capability,
        peer: &iroh::PublicKey,
    ) -> impl Future<Output = Result<Verified, CapabilityError>> + Send;

    /// Verifies `cap` against `peer` and additionally enforces `expected_space`
    /// and `required_kind` before delegating to [`Self::verify`].
    fn verify_for_space(
        &self,
        cap: &Capability,
        peer: &iroh::PublicKey,
        expected_space: &SpaceId,
        required_kind: SpaceCapability,
    ) -> impl Future<Output = Result<Verified, CapabilityError>> + Send {
        async move {
            if cap.version != CAPABILITY_WIRE_V0 {
                return Err(CapabilityError::UnsupportedVersion(cap.version));
            }
            if &cap.space != expected_space {
                return Err(CapabilityError::WrongSpace {
                    expected: *expected_space,
                    actual: cap.space,
                });
            }
            if &cap.holder != peer.as_bytes() {
                return Err(CapabilityError::WrongPeer);
            }
            if !cap.satisfies(required_kind) {
                return Err(CapabilityError::InsufficientCapability {
                    required: required_kind,
                    actual: cap.kind,
                });
            }
            self.verify(cap, peer).await
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use iroh::SecretKey;

    use super::{CAPABILITY_WIRE_V0, Capability, CapabilityError, CapabilityVerifier, Verified};
    use crate::bounded::BoundedBytes;
    use crate::id::{SpaceCapability, SpaceId};

    struct MapVerifier {
        now_unix_secs: u64,
        grants: HashMap<(SpaceId, [u8; 32]), SpaceCapability>,
    }

    impl CapabilityVerifier for MapVerifier {
        async fn verify(
            &self,
            cap: &Capability,
            peer: &iroh::PublicKey,
        ) -> Result<Verified, CapabilityError> {
            if cap.version != CAPABILITY_WIRE_V0 {
                return Err(CapabilityError::UnsupportedVersion(cap.version));
            }
            if &cap.holder != peer.as_bytes() {
                return Err(CapabilityError::WrongPeer);
            }
            if let Some(exp) = cap.expires_at_unix_secs
                && self.now_unix_secs >= exp
            {
                return Err(CapabilityError::Expired {
                    expires_at_unix_secs: exp,
                    now_unix_secs: self.now_unix_secs,
                });
            }
            let Some(&granted) = self.grants.get(&(cap.space, cap.holder)) else {
                return Err(CapabilityError::Revoked);
            };
            let grant_ok = matches!(
                (granted, cap.kind),
                (SpaceCapability::Write, _) | (SpaceCapability::Read, SpaceCapability::Read)
            );
            if !grant_ok {
                return Err(CapabilityError::InsufficientCapability {
                    required: cap.kind,
                    actual: granted,
                });
            }
            Ok(Verified::from_verified(cap, *peer))
        }
    }

    fn peer_key(seed: u8) -> iroh::PublicKey {
        SecretKey::from_bytes(&[seed; 32]).public()
    }

    #[tokio::test]
    async fn verifier_accepts_valid_and_rejects_wrong_space_wrong_peer_and_insufficient_kind() {
        let space_a = SpaceId::from_bytes([0x11; 32]);
        let space_b = SpaceId::from_bytes([0x22; 32]);
        let alice = peer_key(1);
        let bob = peer_key(2);

        let mut grants = HashMap::new();
        grants.insert((space_a, *alice.as_bytes()), SpaceCapability::Read);

        let verifier = MapVerifier {
            now_unix_secs: 1_000,
            grants,
        };

        let read_cap = Capability::new(
            space_a,
            *alice.as_bytes(),
            SpaceCapability::Read,
            [0xaa; 32],
            Some(2_000),
            BoundedBytes::empty(),
        );

        let verified = verifier
            .verify_for_space(&read_cap, &alice, &space_a, SpaceCapability::Read)
            .await
            .expect("valid read capability should pass");
        assert_eq!(verified.space(), space_a);
        assert_eq!(verified.holder(), alice);
        assert_eq!(verified.kind(), SpaceCapability::Read);

        // Wrong space
        let err = verifier
            .verify_for_space(&read_cap, &alice, &space_b, SpaceCapability::Read)
            .await
            .expect_err("mismatched expected_space must fail");
        assert_eq!(
            err,
            CapabilityError::WrongSpace {
                expected: space_b,
                actual: space_a,
            }
        );

        // Wrong peer
        let err = verifier
            .verify_for_space(&read_cap, &bob, &space_a, SpaceCapability::Read)
            .await
            .expect_err("holder != TLS peer must fail");
        assert_eq!(err, CapabilityError::WrongPeer);

        // Insufficient kind at request requirement
        let err = verifier
            .verify_for_space(&read_cap, &alice, &space_a, SpaceCapability::Write)
            .await
            .expect_err("Read capability must not satisfy Write requirement");
        assert_eq!(
            err,
            CapabilityError::InsufficientCapability {
                required: SpaceCapability::Write,
                actual: SpaceCapability::Read,
            }
        );

        // Insufficient kind against backing grant (Read holder claiming Write)
        let forged_write = Capability::new(
            space_a,
            *alice.as_bytes(),
            SpaceCapability::Write,
            [0xbb; 32],
            Some(2_000),
            BoundedBytes::empty(),
        );
        let err = verifier
            .verify_for_space(&forged_write, &alice, &space_a, SpaceCapability::Write)
            .await
            .expect_err("Read grant must reject Write capability claim");
        assert_eq!(
            err,
            CapabilityError::InsufficientCapability {
                required: SpaceCapability::Write,
                actual: SpaceCapability::Read,
            }
        );

        // Expired capability
        let expired = Capability::new(
            space_a,
            *alice.as_bytes(),
            SpaceCapability::Read,
            [0xcc; 32],
            Some(1_000),
            BoundedBytes::empty(),
        );
        let err = verifier
            .verify(&expired, &alice)
            .await
            .expect_err("capability at or past expiry must fail");
        assert_eq!(
            err,
            CapabilityError::Expired {
                expires_at_unix_secs: 1_000,
                now_unix_secs: 1_000,
            }
        );
    }
}
