//! The signed manifest head, the term certificate and head acceptance.
//!
//! An owned v2 Space's sequencer signs one head per change. A head carries the
//! Space key `K`, the sequencer's term, the key epoch, a dense sequence number,
//! the snapshot root, the previous head's hash, a timestamp, the optional K2
//! envelope-set hash and the two deny registers. It travels with the
//! certificate chain that binds it to `K`: the device certificate, the term
//! certificate and the head signature.
//!
//! Verification is pure: no clock, no I/O. Acceptance (`(term, seq)`, lower
//! terms rejected, equivocation halts) is a state machine over verified heads.

use std::fmt;

use iroh::{EndpointId, PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::bounded::{BoundError, BoundedBytes, BoundedVec};
use crate::id::SpaceId;
use crate::key::deny_node_hash;
use crate::owned::{DenyKey, DenyView, DeviceCertificate, WindowError};

/// Version byte of a manifest head.
pub const HEAD_VERSION: u8 = 1;

/// Version byte of a term certificate.
pub const TERM_CERT_VERSION: u8 = 1;

/// Domain tag of a signed manifest head.
pub const HEAD_DOMAIN_TAG: &[u8] = b"kinhive/manifest-head/v1";

/// Domain tag of a term certificate.
pub const TERM_CERT_TAG: &[u8] = b"kinhive/term-certificate/v1";

/// Most entries either deny register may carry.
pub const MAX_HEAD_DENY_ENTRIES: usize = 128;

/// Most bytes the reserved device-set slot may carry.
pub const MAX_DEVICE_SET_BYTES: usize = 256;

/// The largest encoding of a whole head, certificate chain included.
///
/// A maximal head is far below this (two deny registers at 128 entries each
/// plus the certificate chain); the cap bounds a decoder before it allocates.
pub const MAX_HEAD_BYTES: usize = 32 * 1024;

/// A failure to issue or verify a term certificate or a head.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HeadError {
    /// A format version this implementation does not know.
    UnsupportedVersion(u8),
    /// The head or certificate names another Space.
    SpaceMismatch,
    /// The term certificate's term differs from the head's term.
    TermMismatch,
    /// The term certificate's device differs from the head's signing device.
    DeviceMismatch,
    /// The term certificate is not signed by `K`.
    TermCertificateNotSignedBySpace,
    /// The device certificate is not valid for `K`.
    DeviceCertificate(WindowError),
    /// The head is not signed by the named device.
    NotSignedByDevice,
    /// A genesis head must carry no `prev`; every later head must carry one.
    PrevShape,
    /// The encoding exceeds [`MAX_HEAD_BYTES`].
    TooLarge { bytes: usize },
    /// A bounded field does not fit its bound.
    Bound(BoundError),
}

impl fmt::Display for HeadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported head version {version}")
            }
            Self::SpaceMismatch => f.write_str("the head names another Space than K"),
            Self::TermMismatch => f.write_str("the term certificate names another term"),
            Self::DeviceMismatch => {
                f.write_str("the term certificate names another device than the signer")
            }
            Self::TermCertificateNotSignedBySpace => {
                f.write_str("the term certificate is not signed by K")
            }
            Self::DeviceCertificate(err) => write!(f, "device certificate: {err}"),
            Self::NotSignedByDevice => f.write_str("the head is not signed by the named device"),
            Self::PrevShape => {
                f.write_str("a genesis head carries no prev and every later head carries one")
            }
            Self::TooLarge { bytes } => {
                write!(f, "head encoding of {bytes} bytes exceeds the bound")
            }
            Self::Bound(err) => write!(f, "bounded field: {err}"),
        }
    }
}

impl std::error::Error for HeadError {}

impl From<BoundError> for HeadError {
    fn from(err: BoundError) -> Self {
        Self::Bound(err)
    }
}

fn signed_payload<T: Serialize>(tag: &[u8], body: &T) -> Vec<u8> {
    let body = postcard::to_stdvec(body).expect("postcard encodes bounded artefacts into a Vec");
    let mut payload = Vec::with_capacity(tag.len() + body.len());
    payload.extend_from_slice(tag);
    payload.extend_from_slice(&body);
    payload
}

fn space_public_key(space: &SpaceId) -> Result<PublicKey, HeadError> {
    PublicKey::from_bytes(space.as_bytes()).map_err(|_| HeadError::SpaceMismatch)
}

/// The sequencer's authority to sign heads at one term.
///
/// Signed by `K`, it names the one device allowed to sequence and a term. The
/// format reserves an optional device set, unused today, so a later automatic
/// handover needs no format change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermCertificateBody {
    /// Always [`TERM_CERT_VERSION`].
    pub version: u8,
    /// The Space key `K` this certificate is anchored to.
    pub space: SpaceId,
    /// The device allowed to sequence at this term.
    pub device: EndpointId,
    /// The term this certificate grants.
    pub term: u64,
    /// Reserved device set for a later automatic handover; `None` today.
    pub device_set: Option<BoundedBytes<MAX_DEVICE_SET_BYTES>>,
}

/// A term certificate body signed by the Space key `K`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermCertificate {
    body: TermCertificateBody,
    signature: Signature,
}

impl TermCertificate {
    /// Issues the certificate for `device` at `term`, signed by the Space key.
    pub fn issue(
        space_anchor: &SecretKey,
        device: EndpointId,
        term: u64,
    ) -> Result<Self, HeadError> {
        Self::issue_with_device_set(space_anchor, device, term, None)
    }

    /// Issues the certificate with the reserved device-set slot populated.
    pub fn issue_with_device_set(
        space_anchor: &SecretKey,
        device: EndpointId,
        term: u64,
        device_set: Option<Vec<u8>>,
    ) -> Result<Self, HeadError> {
        let device_set = match device_set {
            Some(bytes) => Some(BoundedBytes::new(bytes)?),
            None => None,
        };
        let body = TermCertificateBody {
            version: TERM_CERT_VERSION,
            space: SpaceId::from_bytes(*space_anchor.public().as_bytes()),
            device,
            term,
            device_set,
        };
        let signature = space_anchor.sign(&signed_payload(TERM_CERT_TAG, &body));
        Ok(Self { body, signature })
    }

    /// The signed fields.
    pub fn body(&self) -> &TermCertificateBody {
        &self.body
    }

    /// Checks the version and `K`'s signature over the body.
    pub fn verify(&self, space_key: &PublicKey) -> Result<(), HeadError> {
        if self.body.version != TERM_CERT_VERSION {
            return Err(HeadError::UnsupportedVersion(self.body.version));
        }
        if self.body.space.as_bytes() != space_key.as_bytes() {
            return Err(HeadError::SpaceMismatch);
        }
        space_key
            .verify(&signed_payload(TERM_CERT_TAG, &self.body), &self.signature)
            .map_err(|_| HeadError::TermCertificateNotSignedBySpace)
    }

    /// The encoded size of this certificate.
    pub fn encoded_len(&self) -> usize {
        postcard::to_stdvec(self)
            .map(|bytes| bytes.len())
            .unwrap_or(usize::MAX)
    }
}

/// Every field of a head except its signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadBody {
    /// Always [`HEAD_VERSION`].
    pub version: u8,
    /// The Space key `K`.
    pub space: SpaceId,
    /// The sequencer's term, carried from its term certificate.
    pub term: u64,
    /// The manifest key epoch the snapshot root was encrypted under.
    pub key_epoch: u64,
    /// Dense sequence number: one per sequenced change.
    pub seq: u64,
    /// The snapshot root: the BLAKE3 hash of the snapshot index blob.
    pub root: [u8; 32],
    /// The previous head's hash; `None` exactly for the genesis head.
    pub prev: Option<[u8; 32]>,
    /// Seconds since the Unix epoch at which this head was signed.
    pub timestamp: u64,
    /// Hash of the K2 envelope-set blob; absent when K2 is off.
    pub envelopes: Option<[u8; 32]>,
    /// Revoked grant ids, so a third-party verifier refuses a revoked window.
    pub denied_grants: BoundedVec<[u8; 16], MAX_HEAD_DENY_ENTRIES>,
    /// Per-Space keyed hashes of denied node ids (byte-plane deny register).
    pub denied_nodes: BoundedVec<[u8; 32], MAX_HEAD_DENY_ENTRIES>,
}

/// A head body signed by the term-certified device, with its chain to `K`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedHead {
    body: HeadBody,
    term_certificate: TermCertificate,
    device_certificate: DeviceCertificate,
    signature: Signature,
}

impl SignedHead {
    /// The signed fields.
    pub fn body(&self) -> &HeadBody {
        &self.body
    }

    /// The term certificate the head was signed under.
    pub fn term_certificate(&self) -> &TermCertificate {
        &self.term_certificate
    }

    /// The device certificate binding the signing device to `K`.
    pub fn device_certificate(&self) -> &DeviceCertificate {
        &self.device_certificate
    }

    /// The device's signature over the head body.
    pub fn signature(&self) -> &Signature {
        &self.signature
    }

    /// The hash of this head: the value the next head's `prev` carries.
    pub fn hash(&self) -> [u8; 32] {
        head_hash(&self.body)
    }
}

/// The hash of a head body: what the next head's `prev` field names.
pub fn head_hash(body: &HeadBody) -> [u8; 32] {
    *blake3::hash(&signed_payload(HEAD_DOMAIN_TAG, body)).as_bytes()
}

/// Signs `body` as the term-certified device.
///
/// Refuses a body whose chain does not agree: the term certificate and the
/// device certificate must both name `K`, the certificate's device must name
/// `device`, and the term must match. A genesis head (`seq == 0`) carries no
/// `prev`; every later head carries one.
pub fn sign_head(
    body: HeadBody,
    term_certificate: TermCertificate,
    device_certificate: DeviceCertificate,
    device: &SecretKey,
) -> Result<SignedHead, HeadError> {
    if body.version != HEAD_VERSION {
        return Err(HeadError::UnsupportedVersion(body.version));
    }
    if (body.seq == 0) != body.prev.is_none() {
        return Err(HeadError::PrevShape);
    }
    if term_certificate.body.version != TERM_CERT_VERSION {
        return Err(HeadError::UnsupportedVersion(term_certificate.body.version));
    }
    if term_certificate.body.space != body.space || device_certificate.anchor != body.space {
        return Err(HeadError::SpaceMismatch);
    }
    if term_certificate.body.term != body.term {
        return Err(HeadError::TermMismatch);
    }
    if term_certificate.body.device != device.public()
        || device_certificate.device != device.public()
    {
        return Err(HeadError::DeviceMismatch);
    }
    let signature = device.sign(&signed_payload(HEAD_DOMAIN_TAG, &body));
    let head = SignedHead {
        body,
        term_certificate,
        device_certificate,
        signature,
    };
    let encoded =
        postcard::to_stdvec(&head).map_err(|_| HeadError::TooLarge { bytes: usize::MAX })?;
    if encoded.len() > MAX_HEAD_BYTES {
        return Err(HeadError::TooLarge {
            bytes: encoded.len(),
        });
    }
    Ok(head)
}

/// Encodes a head, refusing anything above [`MAX_HEAD_BYTES`].
pub fn encode_head(head: &SignedHead) -> Result<Vec<u8>, HeadError> {
    let encoded =
        postcard::to_stdvec(head).map_err(|_| HeadError::TooLarge { bytes: usize::MAX })?;
    if encoded.len() > MAX_HEAD_BYTES {
        return Err(HeadError::TooLarge {
            bytes: encoded.len(),
        });
    }
    Ok(encoded)
}

/// Decodes a head, refusing a frame above [`MAX_HEAD_BYTES`] before decoding it.
pub fn decode_head(bytes: &[u8]) -> Result<SignedHead, HeadError> {
    if bytes.len() > MAX_HEAD_BYTES {
        return Err(HeadError::TooLarge { bytes: bytes.len() });
    }
    let head: SignedHead = postcard::from_bytes(bytes).map_err(|_| {
        HeadError::Bound(BoundError::BytesAboveMax {
            declared: bytes.len() as u64,
            max: MAX_HEAD_BYTES,
        })
    })?;
    Ok(head)
}

/// A head that verified against its certificate chain up to `K`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedHead {
    body: HeadBody,
}

impl VerifiedHead {
    /// The verified head body.
    pub fn body(&self) -> &HeadBody {
        &self.body
    }

    /// The Space key `K`.
    pub fn space(&self) -> &SpaceId {
        &self.body.space
    }

    /// The sequencer term.
    pub fn term(&self) -> u64 {
        self.body.term
    }

    /// The manifest key epoch.
    pub fn key_epoch(&self) -> u64 {
        self.body.key_epoch
    }

    /// The sequence number.
    pub fn seq(&self) -> u64 {
        self.body.seq
    }

    /// The snapshot root.
    pub fn root(&self) -> &[u8; 32] {
        &self.body.root
    }

    /// The previous head's hash.
    pub fn prev(&self) -> Option<&[u8; 32]> {
        self.body.prev.as_ref()
    }

    /// The signing timestamp.
    pub fn timestamp(&self) -> u64 {
        self.body.timestamp
    }

    /// The K2 envelope-set hash, when present.
    pub fn envelopes(&self) -> Option<&[u8; 32]> {
        self.body.envelopes.as_ref()
    }

    /// The revoked grant ids.
    pub fn denied_grants(&self) -> &[[u8; 16]] {
        self.body.denied_grants.as_slice()
    }

    /// The keyed hashes of denied node ids.
    pub fn denied_nodes(&self) -> &[[u8; 32]] {
        self.body.denied_nodes.as_slice()
    }

    /// The hash of this head.
    pub fn hash(&self) -> [u8; 32] {
        head_hash(&self.body)
    }
}

/// Verifies a head's certificate chain up to `K` and the head's signature.
///
/// Checks the version and the size bound; the term certificate under `K`
/// (space, term, device); the device certificate under `K`; that both
/// certificates name the same device; that the device signed the head body;
/// and the genesis/later `prev` shape.
pub fn verify_head(head: &SignedHead) -> Result<VerifiedHead, HeadError> {
    let body = &head.body;
    if body.version != HEAD_VERSION {
        return Err(HeadError::UnsupportedVersion(body.version));
    }
    let space_key = space_public_key(&body.space)?;
    if body.seq == 0 && body.prev.is_some() || body.seq > 0 && body.prev.is_none() {
        return Err(HeadError::PrevShape);
    }
    if head.term_certificate.body.version != TERM_CERT_VERSION {
        return Err(HeadError::UnsupportedVersion(
            head.term_certificate.body.version,
        ));
    }
    head.term_certificate.verify(&space_key)?;
    if head.term_certificate.body.term != body.term {
        return Err(HeadError::TermMismatch);
    }
    if head.term_certificate.body.space != body.space
        || head.device_certificate.anchor != body.space
    {
        return Err(HeadError::SpaceMismatch);
    }
    head.device_certificate
        .verify(&space_key)
        .map_err(HeadError::DeviceCertificate)?;
    if head.term_certificate.body.device != head.device_certificate.device {
        return Err(HeadError::DeviceMismatch);
    }
    head.device_certificate
        .device
        .verify(&signed_payload(HEAD_DOMAIN_TAG, body), &head.signature)
        .map_err(|_| HeadError::NotSignedByDevice)?;
    Ok(VerifiedHead { body: body.clone() })
}

/// The outcome of offering a head to a holder's tracker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadAcceptance {
    /// The head is newer and became the highest held head.
    Accepted,
    /// The same head (same `(term, seq)`, same root) as the highest held.
    Duplicate,
    /// The head's term is below the highest term seen: rejected.
    LowerTerm,
    /// The head is below the highest hold at the same term: ignored.
    Older,
    /// Two heads at the same `(term, seq)` carry different roots.
    Equivocation,
    /// The tracker already halted on an equivocation and accepts nothing.
    Halted,
    /// The head was signed for another Space: rejected.
    ForeignSpace,
}

/// A holder's head acceptance state for one Space.
///
/// Accepts the highest valid `(term, seq)`, term first; rejects any head whose
/// term is below the highest term seen; and halts on equivocation (two heads
/// with the same `(term, seq)` and different roots), keeping no winner.
#[derive(Debug, Clone, Default)]
pub struct HeadTracker {
    highest: Option<VerifiedHead>,
    halted: Option<(VerifiedHead, VerifiedHead)>,
}

impl HeadTracker {
    /// A tracker holding no head.
    pub fn new() -> Self {
        Self::default()
    }

    /// The highest accepted head, when one was accepted.
    pub fn highest(&self) -> Option<&VerifiedHead> {
        self.highest.as_ref()
    }

    /// Whether the tracker halted on an equivocation.
    pub fn is_halted(&self) -> bool {
        self.halted.is_some()
    }

    /// The two conflicting heads, when the tracker halted.
    pub fn equivocation(&self) -> Option<(&VerifiedHead, &VerifiedHead)> {
        self.halted.as_ref().map(|(a, b)| (a, b))
    }

    /// Offers a verified head to the tracker.
    pub fn evaluate(&mut self, head: &VerifiedHead) -> HeadAcceptance {
        if self.halted.is_some() {
            return HeadAcceptance::Halted;
        }
        let Some(highest) = &self.highest else {
            self.highest = Some(head.clone());
            return HeadAcceptance::Accepted;
        };
        if head.term() < highest.term() {
            return HeadAcceptance::LowerTerm;
        }
        if head.term() > highest.term() {
            self.highest = Some(head.clone());
            return HeadAcceptance::Accepted;
        }
        match head.seq().cmp(&highest.seq()) {
            std::cmp::Ordering::Greater => {
                self.highest = Some(head.clone());
                HeadAcceptance::Accepted
            }
            std::cmp::Ordering::Less => HeadAcceptance::Older,
            std::cmp::Ordering::Equal => {
                if head.root() == highest.root() {
                    HeadAcceptance::Duplicate
                } else {
                    self.halted = Some((highest.clone(), head.clone()));
                    HeadAcceptance::Equivocation
                }
            }
        }
    }

    /// Verifies `head` against its chain and offers it to the tracker.
    pub fn consider(&mut self, head: &SignedHead) -> Result<HeadAcceptance, HeadError> {
        let verified = verify_head(head)?;
        Ok(self.evaluate(&verified))
    }
}

/// A [`DenyView`] over a verified head, for a non-owner node serving `Head`.
///
/// A third-party verifier does not know grant epochs: it checks only the
/// revoked grant ids the head carries, plus the head's keyed node hashes for a
/// denied device. The grant-epoch check is the issuing node's alone.
#[derive(Debug, Clone, Copy)]
pub struct HeadDenyView<'a> {
    head: &'a VerifiedHead,
}

impl<'a> HeadDenyView<'a> {
    /// Builds the view over `head`.
    pub fn new(head: &'a VerifiedHead) -> Self {
        Self { head }
    }
}

impl DenyView for HeadDenyView<'_> {
    fn is_denied(&self, entry: DenyKey) -> bool {
        match entry {
            DenyKey::Grant(grant_id) => self.head.body.denied_grants.as_slice().contains(&grant_id),
            DenyKey::Line(_) | DenyKey::Capability(_) => false,
            DenyKey::Device(device) => {
                let hash = deny_node_hash(&self.head.body.space, &device);
                self.head.body.denied_nodes.as_slice().contains(&hash)
            }
        }
    }

    fn current_epoch(&self, _grant_id: [u8; 16]) -> Option<u64> {
        None
    }

    fn epoch_ok(&self, _grant_id: [u8; 16], _window_epoch: u64) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::{
        HeadAcceptance, HeadBody, HeadError, HeadTracker, MAX_HEAD_BYTES, MAX_HEAD_DENY_ENTRIES,
        SignedHead, TermCertificate, encode_head, head_hash, sign_head, verify_head,
    };
    use crate::id::SpaceId;
    use crate::owned::DeviceCertificate;

    struct Keys {
        anchor: SecretKey,
        device: SecretKey,
    }

    impl Keys {
        fn new() -> Self {
            Self {
                anchor: SecretKey::generate(),
                device: SecretKey::generate(),
            }
        }

        fn space(&self) -> SpaceId {
            SpaceId::from_bytes(*self.anchor.public().as_bytes())
        }

        fn term_cert(&self, term: u64) -> TermCertificate {
            TermCertificate::issue(&self.anchor, self.device.public(), term).expect("term cert")
        }

        fn device_cert(&self) -> DeviceCertificate {
            DeviceCertificate::issue(&self.anchor, &self.device, vec![1u8; 8]).expect("device cert")
        }
    }

    fn body(keys: &Keys, term: u64, seq: u64, root: [u8; 32], prev: Option<[u8; 32]>) -> HeadBody {
        HeadBody {
            version: super::HEAD_VERSION,
            space: keys.space(),
            term,
            key_epoch: 0,
            seq,
            root,
            prev,
            timestamp: 1_800_000_000 + seq,
            envelopes: None,
            denied_grants: Default::default(),
            denied_nodes: Default::default(),
        }
    }

    fn head(
        keys: &Keys,
        term: u64,
        seq: u64,
        root: [u8; 32],
        prev: Option<[u8; 32]>,
    ) -> SignedHead {
        sign_head(
            body(keys, term, seq, root, prev),
            keys.term_cert(term),
            keys.device_cert(),
            &keys.device,
        )
        .expect("sign head")
    }

    #[test]
    fn head_signature_chains_to_k() {
        let keys = Keys::new();
        let signed = head(&keys, 1, 0, [4u8; 32], None);
        let verified = verify_head(&signed).expect("head verifies");
        assert_eq!(verified.space(), &keys.space());
        assert_eq!(verified.term(), 1);
        assert_eq!(verified.seq(), 0);
        assert_eq!(verified.root(), &[4u8; 32]);

        // A head signed by another anchor's chain under this Space's name fails.
        let other = Keys::new();
        let mut forged = signed.clone();
        forged.term_certificate = other.term_cert(1);
        assert!(verify_head(&forged).is_err());

        // A device certificate for another device breaks the chain.
        let mut wrong_device = signed.clone();
        let stranger = SecretKey::generate();
        wrong_device.device_certificate =
            DeviceCertificate::issue(&keys.anchor, &stranger, vec![1u8; 8]).expect("cert");
        assert_eq!(verify_head(&wrong_device), Err(HeadError::DeviceMismatch));

        // A signature from a different device over the same body fails.
        let stranger = SecretKey::generate();
        let forged = sign_head_with_device(&keys, &stranger, 1, 0, [4u8; 32], None);
        assert!(matches!(
            verify_head(&forged),
            Err(HeadError::DeviceMismatch) | Err(HeadError::NotSignedByDevice)
        ));
    }

    fn sign_head_with_device(
        keys: &Keys,
        device: &SecretKey,
        term: u64,
        seq: u64,
        root: [u8; 32],
        prev: Option<[u8; 32]>,
    ) -> SignedHead {
        // Build an internally consistent chain for `device` signed by the same
        // anchor, then swap the signature for one made by a different key.
        let mut forged = sign_head(
            body(keys, term, seq, root, prev),
            keys.term_cert(term),
            keys.device_cert(),
            &keys.device,
        )
        .expect("sign head");
        let signature = device.sign(&super::signed_payload(
            super::HEAD_DOMAIN_TAG,
            forged.body(),
        ));
        forged.signature = signature;
        forged
    }

    #[test]
    fn lower_term_head_is_rejected() {
        let keys = Keys::new();
        let mut tracker = HeadTracker::new();
        let term_two = head(&keys, 2, 0, [1u8; 32], None);
        assert_eq!(
            tracker.consider(&term_two).expect("verify"),
            HeadAcceptance::Accepted
        );

        let term_one = head(&keys, 1, 9, [2u8; 32], Some([0u8; 32]));
        assert_eq!(
            tracker.consider(&term_one).expect("verify"),
            HeadAcceptance::LowerTerm,
            "a head below the highest term seen is rejected"
        );
        assert_eq!(tracker.highest().expect("highest").term(), 2);

        let term_three = head(&keys, 3, 0, [3u8; 32], None);
        assert_eq!(
            tracker.consider(&term_three).expect("verify"),
            HeadAcceptance::Accepted
        );
        assert_eq!(tracker.highest().expect("highest").term(), 3);

        let newer_same_term = head(&keys, 3, 4, [4u8; 32], Some([3u8; 32]));
        assert_eq!(
            tracker.consider(&newer_same_term).expect("verify"),
            HeadAcceptance::Accepted,
            "a higher seq within the highest term is accepted"
        );
        let older_same_term = head(&keys, 3, 3, [5u8; 32], Some([3u8; 32]));
        assert_eq!(
            tracker.consider(&older_same_term).expect("verify"),
            HeadAcceptance::Older
        );
        assert_eq!(tracker.highest().expect("highest").seq(), 4);
    }

    #[test]
    fn equal_term_seq_with_different_roots_is_equivocation() {
        let keys = Keys::new();
        let mut tracker = HeadTracker::new();
        let first = head(&keys, 1, 3, [7u8; 32], Some([1u8; 32]));
        assert_eq!(
            tracker.consider(&first).expect("verify"),
            HeadAcceptance::Accepted
        );
        // The identical head is only a duplicate.
        assert_eq!(
            tracker.consider(&first.clone()).expect("verify"),
            HeadAcceptance::Duplicate
        );

        let conflicting = head(&keys, 1, 3, [8u8; 32], Some([1u8; 32]));
        assert_eq!(
            tracker.consider(&conflicting).expect("verify"),
            HeadAcceptance::Equivocation
        );
        assert!(tracker.is_halted());
        let (a, b) = tracker.equivocation().expect("evidence");
        assert_eq!(a.root(), &[7u8; 32]);
        assert_eq!(b.root(), &[8u8; 32]);

        // Once halted, nothing is accepted again.
        let later = head(&keys, 2, 4, [9u8; 32], Some(head_hash(first.body())));
        assert_eq!(
            tracker.consider(&later).expect("verify"),
            HeadAcceptance::Halted
        );
        assert_eq!(tracker.highest().expect("highest").seq(), 3);
    }

    #[test]
    fn every_head_field_is_bounded_before_allocation() {
        // A frame above the whole-head bound is refused before decoding.
        let big = vec![0u8; MAX_HEAD_BYTES + 1];
        assert_eq!(
            super::decode_head(&big),
            Err(HeadError::TooLarge {
                bytes: MAX_HEAD_BYTES + 1
            })
        );

        // A deny register declaring more entries than the bound fails as a
        // bound error, not as an allocation.
        let keys = Keys::new();
        let valid = head(&keys, 1, 0, [4u8; 32], None);
        let encoded = encode_head(&valid).expect("encode");
        assert!(encoded.len() < MAX_HEAD_BYTES);

        #[derive(serde::Serialize)]
        struct RawBody {
            version: u8,
            space: SpaceId,
            term: u64,
            key_epoch: u64,
            seq: u64,
            root: [u8; 32],
            prev: Option<[u8; 32]>,
            timestamp: u64,
            envelopes: Option<[u8; 32]>,
            denied_grants: Vec<[u8; 16]>,
            denied_nodes: Vec<[u8; 32]>,
        }
        let raw = RawBody {
            version: 1,
            space: keys.space(),
            term: 1,
            key_epoch: 0,
            seq: 0,
            root: [0u8; 32],
            prev: None,
            timestamp: 0,
            envelopes: None,
            denied_grants: vec![[0u8; 16]; MAX_HEAD_DENY_ENTRIES + 1],
            denied_nodes: Vec::new(),
        };
        let frame = postcard::to_stdvec(&raw).expect("encode raw");
        assert!(
            matches!(
                postcard::from_bytes::<HeadBody>(&frame),
                Err(postcard::Error::SerdeDeCustom)
            ),
            "a deny register above the bound must fail as a bound error"
        );

        // The reserved device set is bounded too.
        let oversized = TermCertificate::issue_with_device_set(
            &keys.anchor,
            keys.device.public(),
            1,
            Some(vec![0u8; super::MAX_DEVICE_SET_BYTES + 1]),
        );
        assert!(matches!(oversized, Err(HeadError::Bound(_))));
    }
}
