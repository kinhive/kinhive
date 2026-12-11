//! The frozen receipt and its verifier.
//!
//! A receipt is a control-plane object bound to a publication `(K, R)`. It has
//! no term, no line and no device chain: `K` signs it directly, and its
//! verifier checks the signature and the `(K, R)` binding and nothing else. It
//! never appears on the byte plane.

use std::fmt;

use iroh::{EndpointId, PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::id::SpaceId;
use crate::rights::ReceiptRights;

/// The wire version of a frozen receipt.
pub const RECEIPT_VERSION: u8 = 1;

/// Domain tag of a frozen receipt.
pub const RECEIPT_DOMAIN_TAG: &[u8] = b"kinhive/frozen-receipt/v1";

/// A failure to issue or verify a receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReceiptError {
    /// The receipt carries a version this implementation does not know.
    UnsupportedVersion(u8),
    /// The receipt is bound to a different publication than the expected one.
    PublicationMismatch,
    /// The receipt is not signed by the Space key.
    NotSignedByIssuer,
    /// The Space id is not a usable public key.
    SpaceNotAKey,
    /// The signing key does not match the Space the receipt names.
    SignerMismatch,
    /// This node holds no publication to admit the receipt against.
    NoPublicationHeld,
}

impl fmt::Display for ReceiptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported receipt version {version}")
            }
            Self::PublicationMismatch => f.write_str("the receipt is bound to another publication"),
            Self::NotSignedByIssuer => f.write_str("the receipt is not signed by the Space key"),
            Self::SpaceNotAKey => f.write_str("the Space id is not a public key"),
            Self::SignerMismatch => f.write_str("the signing key does not match the Space id"),
            Self::NoPublicationHeld => f.write_str("this node holds no matching publication"),
        }
    }
}

impl std::error::Error for ReceiptError {}

fn signed_payload<T: Serialize>(tag: &[u8], body: &T) -> Vec<u8> {
    let body = postcard::to_stdvec(body).expect("postcard encodes bounded artefacts into a Vec");
    let mut payload = Vec::with_capacity(tag.len() + body.len());
    payload.extend_from_slice(tag);
    payload.extend_from_slice(&body);
    payload
}

/// Every field of a frozen receipt except its signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenReceiptBody {
    /// Always [`RECEIPT_VERSION`].
    pub version: u8,
    /// The publication's key `K`.
    pub space: SpaceId,
    /// The publication's genesis root `R`.
    pub root: [u8; 32],
    /// The holder the receipt names.
    pub holder: EndpointId,
    /// The rights the publication granted: Fetch, and Read when key material
    /// was released.
    pub rights: ReceiptRights,
    /// The identifier of this receipt.
    pub receipt_id: [u8; 16],
    /// The second at which `K` issued this receipt.
    pub issued_at: u64,
}

/// A termless receipt for one holder of a frozen publication.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenReceipt {
    body: FrozenReceiptBody,
    signature: Signature,
}

impl FrozenReceipt {
    fn from_parts(body: FrozenReceiptBody, signature: Signature) -> Self {
        Self { body, signature }
    }

    /// The signed fields of this receipt.
    pub fn body(&self) -> &FrozenReceiptBody {
        &self.body
    }

    /// `K`'s signature.
    pub fn signature(&self) -> &Signature {
        &self.signature
    }
}

/// Signs a receipt as the publication key `K`.
pub fn sign_receipt(
    body: FrozenReceiptBody,
    key: &SecretKey,
) -> Result<FrozenReceipt, ReceiptError> {
    if body.version != RECEIPT_VERSION {
        return Err(ReceiptError::UnsupportedVersion(body.version));
    }
    let space = SpaceId::from_bytes(*key.public().as_bytes());
    if body.space != space {
        return Err(ReceiptError::SignerMismatch);
    }
    let signature = key.sign(&signed_payload(RECEIPT_DOMAIN_TAG, &body));
    Ok(FrozenReceipt::from_parts(body, signature))
}

/// The admission predicate for the coverage exchange.
///
/// A frozen receipt reaches exactly one consumer: the coverage exchange's
/// admission step. It is verified offline against the expected `(K, R)` —
/// the publication this node holds — and nothing else: no clock, no deny
/// input, no holder check. A node that holds no matching publication admits
/// nothing; resolving `(K, R)` is the caller's part, because only the caller
/// knows which publications it holds.
///
/// The receipt is never presented on the byte plane.
pub fn admit_coverage(
    receipt: &FrozenReceipt,
    expected_space: SpaceId,
    expected_root: &[u8; 32],
) -> Result<VerifiedReceipt, ReceiptError> {
    verify_receipt(receipt, expected_space, expected_root)
}

/// A receipt that passed every check.
///
/// Only [`verify_receipt`] constructs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedReceipt {
    space: SpaceId,
    root: [u8; 32],
    rights: ReceiptRights,
}

impl VerifiedReceipt {
    /// The publication key the receipt is bound to.
    pub const fn space(&self) -> SpaceId {
        self.space
    }

    /// The publication root the receipt is bound to.
    pub const fn root(&self) -> &[u8; 32] {
        &self.root
    }

    /// The rights the publication granted this holder.
    pub const fn rights(&self) -> ReceiptRights {
        self.rights
    }
}

/// Verifies a receipt against the publication it must be bound to.
///
/// Checks the signature under `K`, the `(K, R)` binding and the version, and
/// nothing else: no clock, no deny list and no holder check.
pub fn verify_receipt(
    receipt: &FrozenReceipt,
    expected_space: SpaceId,
    expected_root: &[u8; 32],
) -> Result<VerifiedReceipt, ReceiptError> {
    if receipt.body.version != RECEIPT_VERSION {
        return Err(ReceiptError::UnsupportedVersion(receipt.body.version));
    }
    if receipt.body.space != expected_space || receipt.body.root != *expected_root {
        return Err(ReceiptError::PublicationMismatch);
    }
    let key =
        PublicKey::from_bytes(expected_space.as_bytes()).map_err(|_| ReceiptError::SpaceNotAKey)?;
    key.verify(
        &signed_payload(RECEIPT_DOMAIN_TAG, &receipt.body),
        &receipt.signature,
    )
    .map_err(|_| ReceiptError::NotSignedByIssuer)?;
    Ok(VerifiedReceipt {
        space: receipt.body.space,
        root: receipt.body.root,
        rights: receipt.body.rights,
    })
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::{
        FrozenReceipt, FrozenReceiptBody, RECEIPT_DOMAIN_TAG, RECEIPT_VERSION, ReceiptError,
        sign_receipt, verify_receipt,
    };
    use crate::id::SpaceId;
    use crate::rights::{ReceiptRights, Right};

    const ROOT: [u8; 32] = [9u8; 32];
    const ISSUED_AT: u64 = 1_800_000_000;

    fn space_of(key: &SecretKey) -> SpaceId {
        SpaceId::from_bytes(*key.public().as_bytes())
    }

    fn body(key: &SecretKey, rights: ReceiptRights) -> FrozenReceiptBody {
        FrozenReceiptBody {
            version: RECEIPT_VERSION,
            space: space_of(key),
            root: ROOT,
            holder: SecretKey::generate().public(),
            rights,
            receipt_id: [4u8; 16],
            issued_at: ISSUED_AT,
        }
    }

    #[test]
    fn fetch_and_fetch_read_receipts_verify() {
        let key = SecretKey::generate();
        let space = space_of(&key);
        for rights in [ReceiptRights::fetch(), ReceiptRights::fetch_read()] {
            let receipt = sign_receipt(body(&key, rights), &key).expect("sign receipt");
            let verified = verify_receipt(&receipt, space, &ROOT).expect("receipt verifies");
            assert_eq!(verified.space(), space);
            assert_eq!(verified.root(), &ROOT);
            assert_eq!(verified.rights(), rights);
            assert_eq!(
                verified.rights().contains(Right::Read),
                rights == ReceiptRights::fetch_read()
            );
        }
    }

    #[test]
    fn receipt_with_write_is_refused_at_issue_and_at_decode() {
        assert!(
            ReceiptRights::new(&[Right::Fetch, Right::Write]).is_err(),
            "a receipt never carries Write"
        );
        let encoded = postcard::to_stdvec(&0b101u8).expect("encode");
        assert!(postcard::from_bytes::<ReceiptRights>(&encoded).is_err());
    }

    #[test]
    fn receipt_for_other_root_or_space_is_refused() {
        let key = SecretKey::generate();
        let receipt = sign_receipt(body(&key, ReceiptRights::fetch()), &key).expect("sign receipt");
        assert_eq!(
            verify_receipt(&receipt, space_of(&key), &[8u8; 32]),
            Err(ReceiptError::PublicationMismatch)
        );
        assert_eq!(
            verify_receipt(&receipt, space_of(&SecretKey::generate()), &ROOT),
            Err(ReceiptError::PublicationMismatch)
        );
    }

    #[test]
    fn tampered_receipt_is_refused() {
        let key = SecretKey::generate();
        let receipt = sign_receipt(body(&key, ReceiptRights::fetch()), &key).expect("sign receipt");
        let mut tampered = receipt.body().clone();
        tampered.holder = SecretKey::generate().public();
        let forged = FrozenReceipt::from_parts(tampered, *receipt.signature());
        assert_eq!(
            verify_receipt(&forged, space_of(&key), &ROOT),
            Err(ReceiptError::NotSignedByIssuer)
        );
    }

    #[test]
    fn window_signature_does_not_verify_as_receipt() {
        let key = SecretKey::generate();
        let body = body(&key, ReceiptRights::fetch());
        let signature = key.sign(&{
            let mut payload = b"kinhive/owned-window/v1".to_vec();
            payload.extend_from_slice(&postcard::to_stdvec(&body).expect("encode"));
            payload
        });
        let forged = FrozenReceipt::from_parts(body, signature);
        assert_eq!(
            verify_receipt(&forged, space_of(&key), &ROOT),
            Err(ReceiptError::NotSignedByIssuer)
        );
        assert_ne!(RECEIPT_DOMAIN_TAG, b"kinhive/owned-window/v1");
    }
}
