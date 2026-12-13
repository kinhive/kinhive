//! Frozen-receipt admission: the predicate and this node's call site.
//!
//! A receipt is admitted only against a publication this node holds: the
//! caller resolves the expected `(K, R)` from its own publication store and the
//! crate verifies the receipt offline. Rung 3b holds no frozen publication, so
//! every receipt is refused here — the call-site test supplies a fixture
//! publication and proves the predicate admits the matching receipt.
//!
//! The receipt is never presented on the byte plane, and no request carries one
//! in rung 3b: the coverage exchange is #603's.
//!
//! Spec: specs/authorization.md § "Space Control Plane"

use std::collections::BTreeMap;

use kinhive_protocol::{FrozenReceipt, ReceiptError, SpaceId, VerifiedReceipt, admit_coverage};

/// The frozen publications this node holds, keyed by `K`.
#[derive(Debug, Default, Clone)]
pub struct HeldPublications {
    roots: BTreeMap<[u8; 32], [u8; 32]>,
}

impl HeldPublications {
    /// A node that holds no frozen publication.
    pub fn none() -> Self {
        Self::default()
    }

    /// A node holding one publication.
    pub fn with(space: SpaceId, root: [u8; 32]) -> Self {
        let mut roots = BTreeMap::new();
        roots.insert(*space.as_bytes(), root);
        Self { roots }
    }

    /// Whether this node holds `space`.
    pub fn holds(&self, space: &SpaceId) -> bool {
        self.roots.contains_key(space.as_bytes())
    }

    /// Admits `receipt` against the publication this node holds for its Space.
    ///
    /// A receipt naming a Space this node does not hold is refused; a receipt
    /// bound to another root of a held Space fails the `(K, R)` check.
    pub fn admit(&self, receipt: &FrozenReceipt) -> Result<VerifiedReceipt, ReceiptError> {
        let space = receipt.body().space;
        match self.roots.get(space.as_bytes()) {
            Some(root) => admit_coverage(receipt, space, root),
            None => Err(ReceiptError::NoPublicationHeld),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HeldPublications;
    use iroh::SecretKey;
    use kinhive_protocol::frozen::{FrozenReceiptBody, RECEIPT_VERSION, sign_receipt};
    use kinhive_protocol::{ReceiptError, ReceiptRights, SpaceId};

    const ROOT: [u8; 32] = [9u8; 32];

    fn receipt(key: &SecretKey) -> kinhive_protocol::FrozenReceipt {
        let body = FrozenReceiptBody {
            version: RECEIPT_VERSION,
            space: SpaceId::from_bytes(*key.public().as_bytes()),
            root: ROOT,
            holder: SecretKey::generate().public(),
            rights: ReceiptRights::fetch(),
            receipt_id: [4u8; 16],
            issued_at: 1_800_000_000,
        };
        sign_receipt(body, key).expect("sign receipt")
    }

    /// Spec: specs/authorization.md § "Space Control Plane" [AUTH-048]
    #[test]
    fn a_held_publication_admits_its_own_receipt() {
        let key = SecretKey::generate();
        let space = SpaceId::from_bytes(*key.public().as_bytes());
        let held = HeldPublications::with(space, ROOT);
        assert!(held.holds(&space));
        assert!(held.admit(&receipt(&key)).is_ok());
        assert_eq!(
            held.admit(&receipt(&SecretKey::generate())),
            Err(ReceiptError::NoPublicationHeld)
        );
    }
}
