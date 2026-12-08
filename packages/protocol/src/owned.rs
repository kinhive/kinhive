//! The owned capability window, its device certificate and its verifier.
//!
//! The window is a control-plane object. It authorizes operations on an owned
//! Space; it never authorizes a byte fetch, because the byte plane carries no
//! capability. Verification is pure: the clock, the clock-skew allowance and
//! the deny inputs are arguments, so the same call runs in a test and on a
//! node.

use std::fmt;

use iroh::{EndpointId, PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

use crate::bounded::{BoundError, BoundedBytes, BoundedVec};
use crate::id::SpaceId;
use crate::rights::{Right, WindowRights};

/// The wire version of an owned capability window.
pub const WINDOW_VERSION: u8 = 1;

/// Domain tag of a device certificate.
pub const DEVICE_CERT_TAG: &[u8] = b"kinhive/owner-device/v1";

/// Domain tag of an owned capability window.
pub const WINDOW_DOMAIN_TAG: &[u8] = b"kinhive/owned-window/v1";

/// Domain tag of the holder-signed extension nonce.
pub const EXTENSION_NONCE_TAG: &[u8] = b"kinhive/window-extension/v1";

/// The longest window interval the protocol allows, expressed in seconds.
pub const MAX_WINDOW_SECONDS: u64 = 366 * 24 * 60 * 60;

/// The longest `tag` field a certificate may carry.
pub const MAX_CERT_TAG_LEN: usize = 32;

/// The longest ceremony or extension nonce.
pub const MAX_NONCE_LEN: usize = 32;

/// The largest number of path prefixes a write scope may carry.
pub const MAX_SCOPE_PREFIXES: usize = 8;

/// The longest single path prefix in a write scope.
pub const MAX_SCOPE_PREFIX_LEN: usize = 1024;

const CERT_TAG_LEN: usize = DEVICE_CERT_TAG.len();

/// A failure to issue or verify a window.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowError {
    /// The window carries a version this implementation does not know.
    UnsupportedVersion(u8),
    /// The certificate is anchored to a different Space than the window.
    AnchorMismatch,
    /// The anchor is not a usable public key.
    AnchorNotAKey,
    /// The certificate's tag is not [`DEVICE_CERT_TAG`].
    CertificateTagMismatch,
    /// The certificate is not signed by the Space anchor.
    CertificateNotSignedByAnchor,
    /// The certificate's proof of possession does not verify.
    BadProofOfPossession,
    /// The window is not signed by the certified device.
    WindowNotSignedByDevice,
    /// The window names a different holder than the authenticated peer.
    HolderMismatch,
    /// The window's interval is empty.
    EmptyInterval,
    /// The window is longer than [`MAX_WINDOW_SECONDS`].
    WindowTooLong { seconds: u64 },
    /// The current time is outside the window's interval, skew included.
    OutsideInterval {
        now: u64,
        not_before: u64,
        expiry: u64,
    },
    /// The line's cycle and predecessor do not agree.
    LineShape,
    /// The extension's expired cycle is not below the current cycle.
    ExtensionCycle,
    /// The extension nonce is not signed by the holder.
    BadExtensionNonce,
    /// The path scope is present, and Write is not, or the other way round.
    ScopeMismatch,
    /// A line id, capability id or device key is denied.
    Denied,
    /// A bounded field does not fit its bound.
    Bound(BoundError),
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported window version {version}")
            }
            Self::AnchorMismatch => {
                f.write_str("certificate anchor differs from the window anchor")
            }
            Self::AnchorNotAKey => f.write_str("the Space anchor is not a public key"),
            Self::CertificateTagMismatch => {
                f.write_str("the certificate tag is not the device tag")
            }
            Self::CertificateNotSignedByAnchor => {
                f.write_str("the certificate is not signed by the Space anchor")
            }
            Self::BadProofOfPossession => {
                f.write_str("the certificate's proof of possession does not verify")
            }
            Self::WindowNotSignedByDevice => {
                f.write_str("the window is not signed by the certified device")
            }
            Self::HolderMismatch => f.write_str("the window names another holder"),
            Self::EmptyInterval => f.write_str("the window interval is empty"),
            Self::WindowTooLong { seconds } => {
                write!(
                    f,
                    "the window's {seconds} seconds exceed the protocol maximum"
                )
            }
            Self::OutsideInterval {
                now,
                not_before,
                expiry,
            } => write!(
                f,
                "time {now} is outside the window interval [{not_before}, {expiry})"
            ),
            Self::LineShape => f.write_str("the line's cycle and predecessor disagree"),
            Self::ExtensionCycle => {
                f.write_str("the extension's expired cycle is not below the current cycle")
            }
            Self::BadExtensionNonce => {
                f.write_str("the extension nonce is not signed by the holder")
            }
            Self::ScopeMismatch => {
                f.write_str("the write scope is not present exactly when Write is")
            }
            Self::Denied => f.write_str("a line id, capability id or device key is denied"),
            Self::Bound(err) => write!(f, "bounded field: {err}"),
        }
    }
}

impl std::error::Error for WindowError {}

impl From<BoundError> for WindowError {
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

fn space_public_key(anchor: &SpaceId) -> Result<PublicKey, WindowError> {
    PublicKey::from_bytes(anchor.as_bytes()).map_err(|_| WindowError::AnchorNotAKey)
}

/// Proof that a device holds the secret key for its published device key,
/// bundled with the Space anchor's certification of that key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCertificate {
    /// Always [`DEVICE_CERT_TAG`].
    pub tag: BoundedBytes<MAX_CERT_TAG_LEN>,
    /// The Space this device is certified for.
    pub anchor: SpaceId,
    /// The device's public key.
    pub device: EndpointId,
    /// The ceremony nonce the device signed.
    pub nonce: BoundedBytes<MAX_NONCE_LEN>,
    /// The device's signature over the nonce, proving possession of its key.
    pub possession: Signature,
    /// The Space anchor's signature over the certificate body.
    pub signature: Signature,
}

#[derive(Serialize)]
struct PossessionBody<'a> {
    anchor: &'a SpaceId,
    device: &'a EndpointId,
    nonce: &'a [u8],
}

#[derive(Serialize)]
struct DeviceCertificateBody<'a> {
    tag: &'a [u8],
    anchor: &'a SpaceId,
    device: &'a EndpointId,
    nonce: &'a [u8],
    possession: &'a Signature,
}

impl DeviceCertificate {
    /// Issues a certificate for `device`, signed by the Space anchor `anchor`.
    pub fn issue(
        anchor: &SecretKey,
        device: &SecretKey,
        nonce: impl Into<Vec<u8>>,
    ) -> Result<Self, WindowError> {
        let nonce = BoundedBytes::new(nonce)?;
        let anchor_id = SpaceId::from_bytes(*anchor.public().as_bytes());
        let device_id = device.public();
        let possession = device.sign(&signed_payload(
            DEVICE_CERT_TAG,
            &PossessionBody {
                anchor: &anchor_id,
                device: &device_id,
                nonce: nonce.as_bytes(),
            },
        ));
        let body = DeviceCertificateBody {
            tag: &DEVICE_CERT_TAG[..CERT_TAG_LEN],
            anchor: &anchor_id,
            device: &device_id,
            nonce: nonce.as_bytes(),
            possession: &possession,
        };
        let signature = anchor.sign(&signed_payload(DEVICE_CERT_TAG, &body));
        Ok(Self {
            tag: BoundedBytes::new(DEVICE_CERT_TAG.to_vec())?,
            anchor: anchor_id,
            device: device_id,
            nonce,
            possession,
            signature,
        })
    }

    /// Checks the tag, the anchor's signature and the proof of possession.
    pub fn verify(&self, anchor: &PublicKey) -> Result<(), WindowError> {
        if self.tag.as_bytes() != DEVICE_CERT_TAG {
            return Err(WindowError::CertificateTagMismatch);
        }
        anchor
            .verify(&self.signing_payload(), &self.signature)
            .map_err(|_| WindowError::CertificateNotSignedByAnchor)?;
        self.device
            .verify(
                &signed_payload(
                    DEVICE_CERT_TAG,
                    &PossessionBody {
                        anchor: &self.anchor,
                        device: &self.device,
                        nonce: self.nonce.as_bytes(),
                    },
                ),
                &self.possession,
            )
            .map_err(|_| WindowError::BadProofOfPossession)
    }

    fn signing_payload(&self) -> Vec<u8> {
        signed_payload(
            DEVICE_CERT_TAG,
            &DeviceCertificateBody {
                tag: self.tag.as_bytes(),
                anchor: &self.anchor,
                device: &self.device,
                nonce: self.nonce.as_bytes(),
                possession: &self.possession,
            },
        )
    }
}

/// A renewal or dormancy extension attached to a window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowExtension {
    /// The cycle whose window expired before this one was issued.
    pub expired_cycle: u64,
    /// The holder's nonce for this extension.
    pub holder_nonce: BoundedBytes<MAX_NONCE_LEN>,
    /// The holder's signature over [`EXTENSION_NONCE_TAG`] and the nonce body.
    pub holder_signature: Signature,
}

#[derive(Serialize)]
struct ExtensionNonceBody<'a> {
    line_id: &'a [u8; 16],
    expired_cycle: u64,
    holder_nonce: &'a [u8],
}

impl WindowExtension {
    /// Signs an extension nonce as the holder of the line.
    pub fn sign(
        holder: &SecretKey,
        line_id: &[u8; 16],
        expired_cycle: u64,
        nonce: impl Into<Vec<u8>>,
    ) -> Result<Self, WindowError> {
        let holder_nonce = BoundedBytes::new(nonce)?;
        let body = ExtensionNonceBody {
            line_id,
            expired_cycle,
            holder_nonce: holder_nonce.as_bytes(),
        };
        let holder_signature = holder.sign(&signed_payload(EXTENSION_NONCE_TAG, &body));
        Ok(Self {
            expired_cycle,
            holder_nonce,
            holder_signature,
        })
    }

    fn verify(&self, holder: &EndpointId, line_id: &[u8; 16]) -> Result<(), WindowError> {
        let body = ExtensionNonceBody {
            line_id,
            expired_cycle: self.expired_cycle,
            holder_nonce: self.holder_nonce.as_bytes(),
        };
        holder
            .verify(
                &signed_payload(EXTENSION_NONCE_TAG, &body),
                &self.holder_signature,
            )
            .map_err(|_| WindowError::BadExtensionNonce)
    }
}

/// Every field of an owned capability window except its signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedWindowBody {
    /// Always [`WINDOW_VERSION`].
    pub version: u8,
    /// The Space this window is anchored to.
    pub anchor: SpaceId,
    /// The certified device that issued this window.
    pub certificate: DeviceCertificate,
    /// The peer this window is bound to.
    pub holder: EndpointId,
    /// The rights this window carries.
    pub rights: WindowRights,
    /// The path prefixes Write may touch; present exactly when Write is.
    pub write_scope: Option<BoundedVec<BoundedBytes<MAX_SCOPE_PREFIX_LEN>, MAX_SCOPE_PREFIXES>>,
    /// The first second, inclusive, at which this window is valid.
    pub not_before: u64,
    /// The second, exclusive, at which this window stops being valid.
    pub expiry: u64,
    /// The identifier of this window.
    pub capability_id: [u8; 16],
    /// The grant line this window belongs to.
    pub line_id: [u8; 16],
    /// The line's cycle; zero for the first window of a line.
    pub cycle: u64,
    /// The capability id of the previous cycle's window.
    pub predecessor: Option<[u8; 16]>,
    /// The extension attached when a line resumes after dormancy.
    pub extension: Option<WindowExtension>,
}

/// A finite, line-bound, holder-bound capability window for an owned Space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedWindow {
    body: OwnedWindowBody,
    signature: Signature,
}

impl OwnedWindow {
    fn from_parts(body: OwnedWindowBody, signature: Signature) -> Self {
        Self { body, signature }
    }

    /// The signed fields of this window.
    pub fn body(&self) -> &OwnedWindowBody {
        &self.body
    }

    /// The issuing device's signature.
    pub fn signature(&self) -> &Signature {
        &self.signature
    }
}

fn check_scope(body: &OwnedWindowBody) -> Result<(), WindowError> {
    if body.rights.contains(Right::Write) != body.write_scope.is_some() {
        return Err(WindowError::ScopeMismatch);
    }
    Ok(())
}

fn check_interval(body: &OwnedWindowBody) -> Result<(), WindowError> {
    if body.expiry <= body.not_before {
        return Err(WindowError::EmptyInterval);
    }
    let seconds = body.expiry - body.not_before;
    if seconds > MAX_WINDOW_SECONDS {
        return Err(WindowError::WindowTooLong { seconds });
    }
    Ok(())
}

fn check_line(body: &OwnedWindowBody) -> Result<(), WindowError> {
    let shape_ok = if body.cycle == 0 {
        body.predecessor.is_none()
    } else {
        body.predecessor.is_some()
    };
    if !shape_ok {
        return Err(WindowError::LineShape);
    }
    if let Some(extension) = &body.extension
        && extension.expired_cycle >= body.cycle
    {
        return Err(WindowError::ExtensionCycle);
    }
    Ok(())
}

/// Signs a window as the certified device.
///
/// Refuses a body this crate would not verify: invalid rights or scope
/// coherence, an empty or over-long interval, or a line whose cycle and
/// predecessor disagree.
pub fn sign_window(body: OwnedWindowBody, device: &SecretKey) -> Result<OwnedWindow, WindowError> {
    if body.version != WINDOW_VERSION {
        return Err(WindowError::UnsupportedVersion(body.version));
    }
    if body.certificate.tag.as_bytes() != DEVICE_CERT_TAG {
        return Err(WindowError::CertificateTagMismatch);
    }
    if body.certificate.anchor != body.anchor {
        return Err(WindowError::AnchorMismatch);
    }
    if body.certificate.device != device.public() {
        return Err(WindowError::WindowNotSignedByDevice);
    }
    check_scope(&body)?;
    check_interval(&body)?;
    check_line(&body)?;
    let signature = device.sign(&signed_payload(WINDOW_DOMAIN_TAG, &body));
    Ok(OwnedWindow::from_parts(body, signature))
}

/// The inputs a deny list offers a verifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DenyKey {
    /// A grant line is closed.
    Line([u8; 16]),
    /// A single window is revoked.
    Capability([u8; 16]),
    /// A device is revoked, covering everything it signed.
    Device(EndpointId),
}

/// The deny inputs of one verification.
pub trait DenyView {
    /// Whether `entry` is denied.
    fn is_denied(&self, entry: DenyKey) -> bool;
}

/// A deny view that denies nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllowAll;

impl DenyView for AllowAll {
    fn is_denied(&self, _entry: DenyKey) -> bool {
        false
    }
}

/// A window that passed every check.
///
/// Only [`verify_window`] constructs it, and it exposes the rights and the
/// scope, never the signature or the line state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedWindow {
    rights: WindowRights,
    write_scope: Option<BoundedVec<BoundedBytes<MAX_SCOPE_PREFIX_LEN>, MAX_SCOPE_PREFIXES>>,
    capability_id: [u8; 16],
}

impl VerifiedWindow {
    /// The rights this window grants.
    pub const fn rights(&self) -> WindowRights {
        self.rights
    }

    /// The path prefixes Write may touch, when Write is granted.
    pub fn write_scope(&self) -> Option<&[BoundedBytes<MAX_SCOPE_PREFIX_LEN>]> {
        self.write_scope.as_ref().map(BoundedVec::as_slice)
    }

    /// The identifier of the window that was verified.
    pub const fn capability_id(&self) -> &[u8; 16] {
        &self.capability_id
    }
}

/// Verifies an owned window against the authenticated peer, the clock and the
/// deny inputs.
///
/// Performs no I/O and reads no clock: `now` and `skew` are arguments.
pub fn verify_window(
    window: &OwnedWindow,
    peer: &EndpointId,
    now: u64,
    skew: u64,
    deny: &dyn DenyView,
) -> Result<VerifiedWindow, WindowError> {
    let body = &window.body;
    if body.version != WINDOW_VERSION {
        return Err(WindowError::UnsupportedVersion(body.version));
    }
    if body.certificate.anchor != body.anchor {
        return Err(WindowError::AnchorMismatch);
    }
    body.certificate.verify(&space_public_key(&body.anchor)?)?;
    body.certificate
        .device
        .verify(&signed_payload(WINDOW_DOMAIN_TAG, body), &window.signature)
        .map_err(|_| WindowError::WindowNotSignedByDevice)?;

    if body.holder != *peer {
        return Err(WindowError::HolderMismatch);
    }
    let start = body.not_before.saturating_sub(skew);
    let end = body.expiry.saturating_add(skew);
    if now < start || now >= end {
        return Err(WindowError::OutsideInterval {
            now,
            not_before: body.not_before,
            expiry: body.expiry,
        });
    }
    check_interval(body)?;
    check_line(body)?;
    check_scope(body)?;
    if let Some(extension) = &body.extension {
        extension.verify(&body.holder, &body.line_id)?;
    }
    if deny.is_denied(DenyKey::Line(body.line_id))
        || deny.is_denied(DenyKey::Capability(body.capability_id))
        || deny.is_denied(DenyKey::Device(body.certificate.device))
    {
        return Err(WindowError::Denied);
    }
    Ok(VerifiedWindow {
        rights: body.rights,
        write_scope: body.write_scope.clone(),
        capability_id: body.capability_id,
    })
}

#[cfg(test)]
mod tests {
    use iroh::{EndpointId, SecretKey};

    use super::{
        AllowAll, DenyKey, DenyView, DeviceCertificate, MAX_WINDOW_SECONDS, OwnedWindow,
        OwnedWindowBody, WindowError, WindowExtension, sign_window, verify_window,
    };
    use crate::bounded::{BoundedBytes, BoundedVec};
    use crate::id::SpaceId;
    use crate::rights::{Right, WindowRights};

    const NOW: u64 = 1_800_000_000;
    const SKEW: u64 = 60;

    struct TestKeys {
        anchor: SecretKey,
        device: SecretKey,
        holder: SecretKey,
        other: SecretKey,
    }

    impl TestKeys {
        fn new() -> Self {
            Self {
                anchor: SecretKey::generate(),
                device: SecretKey::generate(),
                holder: SecretKey::generate(),
                other: SecretKey::generate(),
            }
        }

        fn anchor_id(&self) -> SpaceId {
            SpaceId::from_bytes(*self.anchor.public().as_bytes())
        }

        fn holder_id(&self) -> EndpointId {
            self.holder.public()
        }

        fn certificate(&self) -> DeviceCertificate {
            DeviceCertificate::issue(&self.anchor, &self.device, vec![7u8; 16])
                .expect("issue certificate")
        }
    }

    fn body(keys: &TestKeys, rights: WindowRights) -> OwnedWindowBody {
        let scope = rights.contains(Right::Write).then(|| {
            BoundedVec::new(vec![
                BoundedBytes::new(b"docs/".to_vec()).expect("prefix"),
                BoundedBytes::new(b"media/".to_vec()).expect("prefix"),
            ])
            .expect("scope")
        });
        OwnedWindowBody {
            version: super::WINDOW_VERSION,
            anchor: keys.anchor_id(),
            certificate: keys.certificate(),
            holder: keys.holder_id(),
            rights,
            write_scope: scope,
            not_before: NOW - 300,
            expiry: NOW + 300,
            capability_id: [1u8; 16],
            line_id: [2u8; 16],
            cycle: 0,
            predecessor: None,
            extension: None,
        }
    }

    fn window(keys: &TestKeys) -> OwnedWindow {
        sign_window(body(keys, WindowRights::fetch_read()), &keys.device).expect("sign window")
    }

    struct Deny([DenyKey; 1]);

    impl DenyView for Deny {
        fn is_denied(&self, entry: DenyKey) -> bool {
            self.0.contains(&entry)
        }
    }

    #[test]
    fn valid_window_verifies() {
        let keys = TestKeys::new();
        let window = window(&keys);
        let verified = verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll)
            .expect("window verifies");
        assert!(verified.rights().contains(Right::Read));
        assert_eq!(verified.capability_id(), &[1u8; 16]);
    }

    #[test]
    fn window_for_another_peer_is_refused() {
        let keys = TestKeys::new();
        let window = window(&keys);
        assert_eq!(
            verify_window(&window, &keys.other.public(), NOW, SKEW, &AllowAll),
            Err(WindowError::HolderMismatch)
        );
    }

    #[test]
    fn window_outside_its_interval_is_refused_with_skew_applied() {
        let keys = TestKeys::new();
        let window = window(&keys);
        let last = window.body().expiry;
        assert!(
            verify_window(&window, &keys.holder_id(), last + SKEW - 1, SKEW, &AllowAll).is_ok()
        );
        assert_eq!(
            verify_window(&window, &keys.holder_id(), last + SKEW, SKEW, &AllowAll),
            Err(WindowError::OutsideInterval {
                now: last + SKEW,
                not_before: window.body().not_before,
                expiry: last,
            })
        );
        let first = window.body().not_before;
        assert!(verify_window(&window, &keys.holder_id(), first - SKEW, SKEW, &AllowAll).is_ok());
        assert!(
            verify_window(
                &window,
                &keys.holder_id(),
                first - SKEW - 1,
                SKEW,
                &AllowAll
            )
            .is_err()
        );
    }

    #[test]
    fn window_longer_than_protocol_maximum_is_refused() {
        let keys = TestKeys::new();
        let mut body = body(&keys, WindowRights::fetch());
        body.expiry = body.not_before + MAX_WINDOW_SECONDS + 1;
        assert_eq!(
            sign_window(body, &keys.device),
            Err(WindowError::WindowTooLong {
                seconds: MAX_WINDOW_SECONDS + 1
            })
        );
    }

    #[test]
    fn certificate_not_signed_by_anchor_is_refused() {
        let keys = TestKeys::new();
        let mut body = body(&keys, WindowRights::fetch());
        let mut certificate =
            DeviceCertificate::issue(&keys.other, &keys.device, vec![1u8; 8]).expect("certificate");
        certificate.anchor = keys.anchor_id();
        body.certificate = certificate;
        let window = sign_window(body, &keys.device).expect("sign window");
        assert_eq!(
            verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll),
            Err(WindowError::CertificateNotSignedByAnchor)
        );
    }

    #[test]
    fn certificate_with_bad_proof_of_possession_is_refused() {
        let keys = TestKeys::new();
        let mut body = body(&keys, WindowRights::fetch());
        let mut certificate = DeviceCertificate::issue(&keys.anchor, &keys.device, vec![1u8; 8])
            .expect("certificate");
        certificate.possession = keys.other.sign(b"not the possession message");
        certificate.signature = keys.anchor.sign(&certificate.signing_payload());
        body.certificate = certificate;
        let window = sign_window(body, &keys.device).expect("sign window");
        assert_eq!(
            verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll),
            Err(WindowError::BadProofOfPossession)
        );
    }

    #[test]
    fn window_not_signed_by_certified_device_is_refused() {
        let keys = TestKeys::new();
        let mut body = body(&keys, WindowRights::fetch());
        body.certificate =
            DeviceCertificate::issue(&keys.anchor, &keys.other, vec![1u8; 8]).expect("certificate");
        let signature = keys
            .device
            .sign(&super::signed_payload(super::WINDOW_DOMAIN_TAG, &body));
        let window = OwnedWindow::from_parts(body, signature);
        assert_eq!(
            verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll),
            Err(WindowError::WindowNotSignedByDevice)
        );
    }

    #[test]
    fn denied_line_capability_or_device_is_refused() {
        let keys = TestKeys::new();
        let window = window(&keys);
        for key in [
            DenyKey::Line(window.body().line_id),
            DenyKey::Capability(window.body().capability_id),
            DenyKey::Device(window.body().certificate.device),
        ] {
            assert_eq!(
                verify_window(&window, &keys.holder_id(), NOW, SKEW, &Deny([key])),
                Err(WindowError::Denied)
            );
        }
        assert!(verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll).is_ok());
    }

    #[test]
    fn invalid_rights_patterns_do_not_decode() {
        for bits in [0b000u8, 0b010, 0b100, 0b110] {
            let encoded = postcard::to_stdvec(&bits).expect("encode");
            assert!(postcard::from_bytes::<WindowRights>(&encoded).is_err());
        }
    }

    #[test]
    fn scope_present_iff_write() {
        let keys = TestKeys::new();
        let mut write = body(&keys, WindowRights::fetch_read_write());
        assert!(write.write_scope.is_some());
        write.write_scope = None;
        assert_eq!(
            sign_window(write, &keys.device),
            Err(WindowError::ScopeMismatch)
        );

        let mut read = body(&keys, WindowRights::fetch_read());
        read.write_scope = Some(BoundedVec::new(Vec::new()).expect("scope"));
        assert_eq!(
            sign_window(read, &keys.device),
            Err(WindowError::ScopeMismatch)
        );
    }

    #[test]
    fn line_shape_is_checked() {
        let keys = TestKeys::new();

        let mut first = body(&keys, WindowRights::fetch());
        first.predecessor = Some([9u8; 16]);
        assert_eq!(
            sign_window(first, &keys.device),
            Err(WindowError::LineShape)
        );

        let mut later = body(&keys, WindowRights::fetch());
        later.cycle = 3;
        assert_eq!(
            sign_window(later, &keys.device),
            Err(WindowError::LineShape)
        );

        let mut extended = body(&keys, WindowRights::fetch());
        extended.cycle = 3;
        extended.predecessor = Some([3u8; 16]);
        extended.extension = Some(
            WindowExtension::sign(&keys.holder, &extended.line_id, 3, vec![5u8; 8])
                .expect("extension"),
        );
        assert_eq!(
            sign_window(extended, &keys.device),
            Err(WindowError::ExtensionCycle)
        );

        let mut good = body(&keys, WindowRights::fetch());
        good.cycle = 3;
        good.predecessor = Some([3u8; 16]);
        good.extension = Some(
            WindowExtension::sign(&keys.holder, &good.line_id, 2, vec![5u8; 8]).expect("extension"),
        );
        let window = sign_window(good, &keys.device).expect("sign window");
        assert!(verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll).is_ok());

        let mut bad_nonce = window.body().clone();
        bad_nonce.extension = Some(
            WindowExtension::sign(&keys.other, &[2u8; 16], 2, vec![5u8; 8]).expect("extension"),
        );
        let signature = keys
            .device
            .sign(&super::signed_payload(super::WINDOW_DOMAIN_TAG, &bad_nonce));
        let window = OwnedWindow::from_parts(bad_nonce, signature);
        assert_eq!(
            verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll),
            Err(WindowError::BadExtensionNonce)
        );
    }

    #[test]
    fn receipt_signature_does_not_verify_as_window() {
        let keys = TestKeys::new();
        let body = body(&keys, WindowRights::fetch());
        let signature = keys.device.sign(&{
            let mut payload = crate::frozen::RECEIPT_DOMAIN_TAG.to_vec();
            payload.extend_from_slice(&postcard::to_stdvec(&body).expect("encode"));
            payload
        });
        let window = OwnedWindow::from_parts(body, signature);
        assert_eq!(
            verify_window(&window, &keys.holder_id(), NOW, SKEW, &AllowAll),
            Err(WindowError::WindowNotSignedByDevice)
        );
    }

    #[test]
    fn tampered_field_breaks_signature() {
        let keys = TestKeys::new();
        let window = window(&keys);
        let mut tampered = window.body().clone();
        tampered.holder = keys.other.public();
        let forged = OwnedWindow::from_parts(tampered, *window.signature());
        assert_eq!(
            verify_window(&forged, &keys.other.public(), NOW, SKEW, &AllowAll),
            Err(WindowError::WindowNotSignedByDevice)
        );
    }

    #[test]
    fn body_and_signature_encode_as_one_flat_struct() {
        let keys = TestKeys::new();
        let window = window(&keys);
        let encoded = postcard::to_stdvec(&window).expect("encode window");
        let body = postcard::to_stdvec(window.body()).expect("encode body");
        assert_eq!(encoded.len(), body.len() + iroh::Signature::LENGTH);
        assert_eq!(&encoded[..body.len()], body.as_slice());
    }
}
