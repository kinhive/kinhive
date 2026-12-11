//! The owned capability window, its device certificate and its verifier.
//!
//! The window is a control-plane object. It authorizes operations on an owned
//! Space; it never authorizes a byte fetch, because the byte plane carries no
//! capability. Verification is pure: the clock, the clock-skew allowance and
//! the deny inputs are arguments, so the same call runs in a test and on a
//! node.

use std::fmt;

use iroh::{EndpointId, PublicKey, SecretKey, Signature};
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::bounded::{BoundError, BoundedBytes};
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

/// The largest number of entries a write scope may carry.
pub const MAX_SCOPE_ENTRIES: usize = 64;

/// The most a write scope's postcard encoding may occupy, its length prefix
/// included.
pub const MAX_SCOPE_BYTES: usize = 4096;

/// The longest plain entry in a write scope.
pub const MAX_SCOPE_PREFIX_LEN: usize = 1024;

/// The most components a write-scope path may carry.
pub const MAX_SCOPE_DEPTH: usize = 256;

/// The longest single component of a write-scope path.
///
/// This is the sync grammar's segment bound: a name longer than this cannot be
/// materialized, so a scope never names one.
pub const MAX_SCOPE_COMPONENT_LEN: usize = 1020;

/// The longest write-scope path, in bytes.
pub const MAX_SCOPE_PATH_BYTES: usize = 16 * 1024;

/// The domain tag the chain hash starts from.
pub const SCOPE_DOMAIN_TAG: &[u8] = b"kinhive/write-scope/v1";

/// The largest encoding of a whole window, body and signature included.
///
/// A maximal body encodes to 4 622 bytes and the signature adds 64, so a
/// maximal window is 4 686 bytes; the cap allows 5 KiB and a crate test asserts
/// both numbers.
pub const MAX_WINDOW_BYTES: usize = 5120;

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
    /// The window names a grant the deny view does not know.
    UnknownGrant,
    /// The window does not carry the grant's current epoch.
    StaleEpoch {
        /// The epoch the window carries.
        window: u64,
        /// The epoch the deny view reports for the grant.
        current: u64,
    },
    /// A grant, line id, capability id or device key is denied.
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
            Self::UnknownGrant => {
                f.write_str("the window names a grant the deny view does not know")
            }
            Self::StaleEpoch { window, current } => write!(
                f,
                "the window carries epoch {window}, the grant is at epoch {current}"
            ),
            Self::Denied => f.write_str("a grant, line id, capability id or device key is denied"),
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

/// A failure to build a write scope or one of its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScopeError {
    /// The path is empty, carries an empty component or a separator at either
    /// end, names `.` or `..`, or contains a NUL byte.
    NotCanonical,
    /// The path is not valid UTF-8.
    NotUtf8,
    /// The path carries more than [`MAX_SCOPE_DEPTH`] components.
    TooDeep,
    /// A depth-zero entry does not carry the whole-Space root hash.
    RootMismatch,
    /// A field does not fit its bound.
    Bound(BoundError),
}

impl fmt::Display for ScopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotCanonical => f.write_str("the path is not a canonical relative path"),
            Self::NotUtf8 => f.write_str("the path is not valid UTF-8"),
            Self::TooDeep => f.write_str("the path carries more components than the bound allows"),
            Self::RootMismatch => f.write_str("the depth-zero entry does not carry the root hash"),
            Self::Bound(err) => write!(f, "bounded field: {err}"),
        }
    }
}

impl std::error::Error for ScopeError {}

impl From<BoundError> for ScopeError {
    fn from(err: BoundError) -> Self {
        Self::Bound(err)
    }
}

/// The hash the empty component sequence hashes to.
fn scope_root_hash() -> [u8; 32] {
    *blake3::hash(SCOPE_DOMAIN_TAG).as_bytes()
}

/// The chain hashes `h_0 ..= h_n` of a canonical path's components.
fn chain_hashes(components: &[&str]) -> Vec<[u8; 32]> {
    let mut hashes = Vec::with_capacity(components.len() + 1);
    hashes.push(scope_root_hash());
    for component in components {
        let previous = *hashes.last().expect("the chain starts at the root hash");
        let mut hasher = blake3::Hasher::new();
        hasher.update(&previous);
        hasher.update(&(component.len() as u32).to_le_bytes());
        hasher.update(component.as_bytes());
        hashes.push(*hasher.finalize().as_bytes());
    }
    hashes
}

/// Splits a canonical relative path into its components.
fn canonical_components(path: &str) -> Result<Vec<&str>, ScopeError> {
    if path.is_empty() {
        return Err(ScopeError::NotCanonical);
    }
    if path.len() > MAX_SCOPE_PATH_BYTES {
        return Err(BoundError::BytesAboveMax {
            declared: path.len() as u64,
            max: MAX_SCOPE_PATH_BYTES,
        }
        .into());
    }
    if path.contains('\0') {
        return Err(ScopeError::NotCanonical);
    }
    let mut components = Vec::new();
    for component in path.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(ScopeError::NotCanonical);
        }
        if component.len() > MAX_SCOPE_COMPONENT_LEN {
            return Err(BoundError::BytesAboveMax {
                declared: component.len() as u64,
                max: MAX_SCOPE_COMPONENT_LEN,
            }
            .into());
        }
        if components.len() == MAX_SCOPE_DEPTH {
            return Err(ScopeError::TooDeep);
        }
        components.push(component);
    }
    Ok(components)
}

/// The number of bytes postcard's varint uses for `value`.
fn varint_len(value: u64) -> usize {
    let mut len = 1;
    let mut rest = value >> 7;
    while rest != 0 {
        len += 1;
        rest >>= 7;
    }
    len
}

/// One entry of a write scope.
///
/// A plain entry is a canonical path prefix, matched on component boundaries. A
/// hashed entry names a path by its chain hash and covers exactly the subtree
/// under it; it is required for a path longer than a plain entry may be and
/// allowed for any path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScopeEntry {
    /// A canonical path prefix of at most [`MAX_SCOPE_PREFIX_LEN`] bytes.
    Plain(BoundedBytes<MAX_SCOPE_PREFIX_LEN>),
    /// A chain hash and the number of components hashed into it.
    Hashed {
        /// The number of components hashed into `hash`, at most
        /// [`MAX_SCOPE_DEPTH`]; zero is the whole Space.
        depth: u16,
        /// `h_depth`: the chain hash of the path's first `depth` components.
        hash: [u8; 32],
    },
}

/// The wire form of one entry: the variant is the postcard discriminant.
#[derive(Serialize, Deserialize)]
enum ScopeEntryWire {
    Plain(BoundedBytes<MAX_SCOPE_PREFIX_LEN>),
    Hashed { depth: u16, hash: [u8; 32] },
}

impl Serialize for ScopeEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Plain(prefix) => ScopeEntryWire::Plain(prefix.clone()).serialize(serializer),
            Self::Hashed { depth, hash } => ScopeEntryWire::Hashed {
                depth: *depth,
                hash: *hash,
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ScopeEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match ScopeEntryWire::deserialize(deserializer)? {
            ScopeEntryWire::Plain(prefix) => {
                Self::plain(prefix.as_bytes().to_vec()).map_err(de::Error::custom)
            }
            ScopeEntryWire::Hashed { depth, hash } => {
                Self::hashed_at(depth, hash).map_err(de::Error::custom)
            }
        }
    }
}

impl ScopeEntry {
    /// A plain entry naming `prefix`.
    pub fn plain(prefix: impl Into<Vec<u8>>) -> Result<Self, ScopeError> {
        let prefix = BoundedBytes::new(prefix.into())?;
        let path = std::str::from_utf8(prefix.as_bytes()).map_err(|_| ScopeError::NotUtf8)?;
        canonical_components(path)?;
        Ok(Self::Plain(prefix))
    }

    /// A hashed entry naming the subtree rooted at `path`.
    pub fn hashed(path: &str) -> Result<Self, ScopeError> {
        let components = canonical_components(path)?;
        let hashes = chain_hashes(&components);
        let depth = u16::try_from(components.len()).expect("a validated path fits a u16 depth");
        let hash = *hashes.last().expect("a validated path has a chain hash");
        Ok(Self::Hashed { depth, hash })
    }

    /// The whole-Space entry: depth zero at the fixed root hash.
    pub fn whole_space() -> Self {
        Self::Hashed {
            depth: 0,
            hash: scope_root_hash(),
        }
    }

    /// Builds a hashed entry from its wire fields.
    fn hashed_at(depth: u16, hash: [u8; 32]) -> Result<Self, ScopeError> {
        if usize::from(depth) > MAX_SCOPE_DEPTH {
            return Err(ScopeError::TooDeep);
        }
        if depth == 0 && hash != scope_root_hash() {
            return Err(ScopeError::RootMismatch);
        }
        Ok(Self::Hashed { depth, hash })
    }

    /// The encoded size of this entry, in postcard bytes.
    pub fn encoded_len(&self) -> usize {
        match self {
            Self::Plain(prefix) => 1 + varint_len(prefix.len() as u64) + prefix.len(),
            Self::Hashed { .. } => 1 + 2 + 32,
        }
    }
}

/// The bounded entry set a write window authorizes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteScope(Vec<ScopeEntry>);

impl WriteScope {
    /// Builds a scope, refusing more than [`MAX_SCOPE_ENTRIES`] entries or an
    /// encoding above [`MAX_SCOPE_BYTES`].
    pub fn new(entries: impl Into<Vec<ScopeEntry>>) -> Result<Self, ScopeError> {
        let entries = entries.into();
        if entries.len() > MAX_SCOPE_ENTRIES {
            return Err(BoundError::ItemsAboveMax {
                declared: entries.len() as u64,
                max: MAX_SCOPE_ENTRIES,
            }
            .into());
        }
        let scope = Self(entries);
        let encoded = scope.encoded_len();
        if encoded > MAX_SCOPE_BYTES {
            return Err(BoundError::BytesAboveMax {
                declared: encoded as u64,
                max: MAX_SCOPE_BYTES,
            }
            .into());
        }
        Ok(scope)
    }

    /// The entries this scope carries.
    pub fn as_slice(&self) -> &[ScopeEntry] {
        &self.0
    }

    /// The number of entries this scope carries.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this scope carries no entry.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The encoded size of this scope, in postcard bytes.
    pub fn encoded_len(&self) -> usize {
        varint_len(self.0.len() as u64) + self.0.iter().map(ScopeEntry::encoded_len).sum::<usize>()
    }

    /// Whether `path` lies under one of the entries.
    ///
    /// A plain entry matches on component boundaries, so `docs` covers `docs/a`
    /// and not `docsx`. A hashed entry covers the subtree at the path whose
    /// chain reaches its hash. The empty path is the Space root and is covered
    /// by the depth-zero entry alone; a path that is not canonical is covered
    /// by nothing.
    pub fn covers(&self, path: &str) -> bool {
        let components = if path.is_empty() {
            Some(Vec::new())
        } else {
            canonical_components(path).ok()
        };
        let Some(components) = components else {
            return false;
        };
        let mut chain: Option<Vec<[u8; 32]>> = None;
        for entry in &self.0 {
            match entry {
                ScopeEntry::Plain(prefix) => {
                    let prefix = prefix.as_bytes();
                    let path = path.as_bytes();
                    if path.starts_with(prefix)
                        && (path.len() == prefix.len() || path[prefix.len()] == b'/')
                    {
                        return true;
                    }
                }
                ScopeEntry::Hashed { depth, hash } => {
                    let depth = usize::from(*depth);
                    if depth <= components.len() {
                        let hashes = chain.get_or_insert_with(|| chain_hashes(&components));
                        if hashes[depth] == *hash {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

impl Serialize for WriteScope {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Decodes a write scope, refusing a declared count above the bound before it
/// reads an entry and an encoding above [`MAX_SCOPE_BYTES`] as it goes.
struct ScopeVisitor;

impl<'de> Visitor<'de> for ScopeVisitor {
    type Value = WriteScope;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "at most {MAX_SCOPE_ENTRIES} write-scope entries within {MAX_SCOPE_BYTES} bytes"
        )
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let hint = seq.size_hint();
        if let Some(declared) = hint
            && declared > MAX_SCOPE_ENTRIES
        {
            return Err(de::Error::custom(BoundError::ItemsAboveMax {
                declared: declared as u64,
                max: MAX_SCOPE_ENTRIES,
            }));
        }
        let mut entries = Vec::with_capacity(hint.unwrap_or(0).min(MAX_SCOPE_ENTRIES));
        // The length prefix of a sequence of at most MAX_SCOPE_ENTRIES items is
        // one byte.
        let mut encoded = 1;
        while let Some(entry) = seq.next_element::<ScopeEntry>()? {
            if entries.len() == MAX_SCOPE_ENTRIES {
                return Err(de::Error::custom(BoundError::ItemsAboveMax {
                    declared: MAX_SCOPE_ENTRIES as u64 + 1,
                    max: MAX_SCOPE_ENTRIES,
                }));
            }
            encoded += entry.encoded_len();
            if encoded > MAX_SCOPE_BYTES {
                return Err(de::Error::custom(BoundError::BytesAboveMax {
                    declared: encoded as u64,
                    max: MAX_SCOPE_BYTES,
                }));
            }
            entries.push(entry);
        }
        Ok(WriteScope(entries))
    }
}

impl<'de> Deserialize<'de> for WriteScope {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(ScopeVisitor)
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
    /// The entries Write may touch; present exactly when Write is.
    pub write_scope: Option<WriteScope>,
    /// The first second, inclusive, at which this window is valid.
    pub not_before: u64,
    /// The second, exclusive, at which this window stops being valid.
    pub expiry: u64,
    /// The identifier of this window.
    pub capability_id: [u8; 16],
    /// The grant line this window belongs to.
    pub line_id: [u8; 16],
    /// The grant this window was issued under.
    pub grant_id: [u8; 16],
    /// The line's cycle; zero for the first window of a line.
    pub cycle: u64,
    /// The grant's epoch at issuance; the verifier accepts only the current one.
    pub epoch: u64,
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
    /// A grant is closed, covering every line it issued.
    Grant([u8; 16]),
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

    /// The grant's current epoch, or `None` when the view does not know the
    /// grant.
    fn current_epoch(&self, grant_id: [u8; 16]) -> Option<u64>;
}

/// A deny view that denies nothing.
///
/// It answers the genesis epoch, so it admits a window that carries epoch zero
/// and no other; a view that knows grants answers with each grant's own epoch.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllowAll;

impl DenyView for AllowAll {
    fn is_denied(&self, _entry: DenyKey) -> bool {
        false
    }

    fn current_epoch(&self, _grant_id: [u8; 16]) -> Option<u64> {
        Some(0)
    }
}

/// A window that passed every check.
///
/// Only [`verify_window`] constructs it, and it exposes the rights, the scope's
/// coverage and the capability id, never the plaintext scope or the line state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedWindow {
    rights: WindowRights,
    write_scope: Option<WriteScope>,
    capability_id: [u8; 16],
}

impl VerifiedWindow {
    /// The rights this window grants.
    pub const fn rights(&self) -> WindowRights {
        self.rights
    }

    /// Whether the window's write scope covers `path`.
    ///
    /// Always false when the window carries no Write right.
    pub fn covers(&self, path: &str) -> bool {
        self.write_scope
            .as_ref()
            .is_some_and(|scope| scope.covers(path))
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
    if deny.is_denied(DenyKey::Grant(body.grant_id))
        || deny.is_denied(DenyKey::Line(body.line_id))
        || deny.is_denied(DenyKey::Capability(body.capability_id))
        || deny.is_denied(DenyKey::Device(body.certificate.device))
    {
        return Err(WindowError::Denied);
    }
    match deny.current_epoch(body.grant_id) {
        Some(current) if current == body.epoch => {}
        Some(current) => {
            return Err(WindowError::StaleEpoch {
                window: body.epoch,
                current,
            });
        }
        None => return Err(WindowError::UnknownGrant),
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
        AllowAll, DenyKey, DenyView, DeviceCertificate, MAX_SCOPE_BYTES, MAX_SCOPE_COMPONENT_LEN,
        MAX_SCOPE_ENTRIES, MAX_SCOPE_PREFIX_LEN, MAX_WINDOW_BYTES, MAX_WINDOW_SECONDS, OwnedWindow,
        OwnedWindowBody, ScopeEntry, ScopeEntryWire, ScopeError, WindowError, WindowExtension,
        WriteScope, sign_window, verify_window,
    };
    use crate::bounded::BoundError;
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
        let write_scope = rights.contains(Right::Write).then(|| {
            WriteScope::new(vec![
                ScopeEntry::plain(b"docs".to_vec()).expect("prefix"),
                ScopeEntry::plain(b"media".to_vec()).expect("prefix"),
            ])
            .expect("scope")
        });
        OwnedWindowBody {
            version: super::WINDOW_VERSION,
            anchor: keys.anchor_id(),
            certificate: keys.certificate(),
            holder: keys.holder_id(),
            rights,
            write_scope,
            not_before: NOW - 300,
            expiry: NOW + 300,
            capability_id: [1u8; 16],
            line_id: [2u8; 16],
            grant_id: [3u8; 16],
            cycle: 0,
            epoch: 0,
            predecessor: None,
            extension: None,
        }
    }

    fn window(keys: &TestKeys) -> OwnedWindow {
        sign_window(body(keys, WindowRights::fetch_read()), &keys.device).expect("sign window")
    }

    #[derive(Debug, Default)]
    struct Deny {
        keys: Vec<DenyKey>,
        epochs: Vec<([u8; 16], u64)>,
    }

    impl Deny {
        fn denying(key: DenyKey) -> Self {
            Self {
                keys: vec![key],
                epochs: Vec::new(),
            }
        }

        fn allowing(grant_id: [u8; 16], epoch: u64) -> Self {
            Self {
                keys: Vec::new(),
                epochs: vec![(grant_id, epoch)],
            }
        }
    }

    impl DenyView for Deny {
        fn is_denied(&self, entry: DenyKey) -> bool {
            self.keys.contains(&entry)
        }

        fn current_epoch(&self, grant_id: [u8; 16]) -> Option<u64> {
            self.epochs
                .iter()
                .find(|(id, _)| *id == grant_id)
                .map(|(_, epoch)| *epoch)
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
    fn denied_grant_line_capability_or_device_is_refused() {
        let keys = TestKeys::new();
        let window = window(&keys);
        for key in [
            DenyKey::Grant(window.body().grant_id),
            DenyKey::Line(window.body().line_id),
            DenyKey::Capability(window.body().capability_id),
            DenyKey::Device(window.body().certificate.device),
        ] {
            assert_eq!(
                verify_window(&window, &keys.holder_id(), NOW, SKEW, &Deny::denying(key)),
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
        read.write_scope = Some(WriteScope::new(Vec::new()).expect("scope"));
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

    fn scope_of(entries: impl Into<Vec<ScopeEntry>>) -> WriteScope {
        WriteScope::new(entries).expect("scope")
    }

    #[test]
    fn scope_over_64_entries_or_4096_bytes_is_rejected_before_allocation() {
        // A frame that declares and carries 65 entries is refused from its
        // length prefix, before a single entry is read.
        let entries: Vec<ScopeEntry> = (0..=MAX_SCOPE_ENTRIES)
            .map(|i| ScopeEntry::plain(format!("e{i}")).expect("entry"))
            .collect();
        let frame = postcard::to_stdvec(&entries).expect("encode entries");
        assert!(matches!(
            postcard::from_bytes::<WriteScope>(&frame),
            Err(postcard::Error::SerdeDeCustom)
        ));

        // A frame that declares far more entries than it carries is truncated,
        // and the decode reserves for at most MAX_SCOPE_ENTRIES either way.
        let mut frame = postcard::to_stdvec(&u64::MAX).expect("encode count");
        frame.extend_from_slice(&[0u8; 100]);
        assert!(postcard::from_bytes::<WriteScope>(&frame).is_err());

        assert_eq!(
            WriteScope::new(entries.clone()),
            Err(ScopeError::Bound(BoundError::ItemsAboveMax {
                declared: MAX_SCOPE_ENTRIES as u64 + 1,
                max: MAX_SCOPE_ENTRIES,
            }))
        );

        let entries: Vec<ScopeEntry> = (0..MAX_SCOPE_ENTRIES)
            .map(|i| ScopeEntry::plain(format!("e{i}")).expect("entry"))
            .collect();
        assert_eq!(scope_of(entries).len(), MAX_SCOPE_ENTRIES);

        // Four maximal plain entries fit the byte bound; the fifth crosses it.
        let entries: Vec<ScopeEntry> = (0..4)
            .map(|_| ScopeEntry::plain(vec![b'a'; 1000]).expect("entry"))
            .collect();
        let scope = scope_of(entries);
        assert_eq!(scope.encoded_len(), 4013);
        assert_eq!(
            postcard::to_stdvec(&scope).expect("encode scope").len(),
            scope.encoded_len(),
            "the computed size is the encoded size"
        );

        let entries: Vec<ScopeEntry> = (0..5)
            .map(|_| ScopeEntry::plain(vec![b'a'; 1000]).expect("entry"))
            .collect();
        assert_eq!(
            WriteScope::new(entries.clone()),
            Err(ScopeError::Bound(BoundError::BytesAboveMax {
                declared: 5016,
                max: MAX_SCOPE_BYTES,
            }))
        );
        let frame = postcard::to_stdvec(&entries).expect("encode entries");
        assert!(matches!(
            postcard::from_bytes::<WriteScope>(&frame),
            Err(postcard::Error::SerdeDeCustom)
        ));
    }

    #[test]
    fn plain_entry_over_1024_bytes_is_rejected() {
        let longest = format!("{}/abc", "a".repeat(MAX_SCOPE_PREFIX_LEN - 4));
        assert_eq!(longest.len(), MAX_SCOPE_PREFIX_LEN);
        assert!(
            ScopeEntry::plain(longest).is_ok(),
            "the bound itself is allowed"
        );

        let over = format!("{}/abcd", "a".repeat(MAX_SCOPE_PREFIX_LEN - 4));
        assert_eq!(
            ScopeEntry::plain(over),
            Err(ScopeError::Bound(BoundError::BytesAboveMax {
                declared: MAX_SCOPE_PREFIX_LEN as u64 + 1,
                max: MAX_SCOPE_PREFIX_LEN,
            }))
        );

        // The decoder refuses the declared length before it reserves the body.
        let mut frame = vec![0u8];
        frame.extend_from_slice(
            &postcard::to_stdvec(&(MAX_SCOPE_PREFIX_LEN as u32 + 1)).expect("encode length"),
        );
        frame.extend_from_slice(&vec![b'a'; MAX_SCOPE_PREFIX_LEN + 1]);
        assert!(matches!(
            postcard::from_bytes::<ScopeEntry>(&frame),
            Err(postcard::Error::SerdeDeCustom)
        ));
    }

    #[test]
    fn plain_prefix_matches_on_component_boundary_only() {
        let scope = scope_of(vec![ScopeEntry::plain(b"a/b".to_vec()).expect("entry")]);
        for covered in ["a/b", "a/b/c", "a/b/c.txt"] {
            assert!(scope.covers(covered), "{covered} is under a/b");
        }
        for uncovered in ["a", "a/bc", "a/bb", "", "a/b/", "a//b", "a/b/../c", "x/a/b"] {
            assert!(!scope.covers(uncovered), "{uncovered} is not under a/b");
        }
    }

    #[test]
    fn hashed_entry_covers_exactly_its_subtree() {
        let long = "a".repeat(MAX_SCOPE_COMPONENT_LEN);
        let path = format!("{long}/deep.txt");
        assert_eq!(path.len(), 1029);
        assert!(
            ScopeEntry::plain(path.clone()).is_err(),
            "a path above the plain bound needs a hashed entry"
        );

        let entry = ScopeEntry::hashed(&path).expect("hashed entry");
        assert_eq!(entry.encoded_len(), 35);
        let scope = scope_of(vec![entry]);
        for covered in [
            path.clone(),
            format!("{path}/child"),
            format!("{path}/child/deep"),
        ] {
            assert!(scope.covers(&covered), "{covered} is under the hashed path");
        }
        for uncovered in [
            "a".to_string(),
            long,
            format!("{path}x"),
            "b/deep.txt".to_string(),
        ] {
            assert!(
                !scope.covers(&uncovered),
                "{uncovered} is outside the hashed path"
            );
        }

        assert_eq!(
            ScopeEntry::hashed("a/b").expect("entry"),
            ScopeEntry::hashed("a/b").expect("entry"),
            "the chain hash is a function of the path"
        );
        assert_ne!(
            ScopeEntry::hashed("a/b").expect("entry"),
            ScopeEntry::hashed("a/c").expect("entry")
        );
    }

    #[test]
    fn depth_zero_entry_covers_the_whole_space() {
        let scope = scope_of(vec![ScopeEntry::whole_space()]);
        for covered in ["", "a", "a/b", "x/y/z.txt"] {
            assert!(scope.covers(covered), "{covered} is in the whole Space");
        }
        assert_eq!(ScopeEntry::whole_space().encoded_len(), 35);

        let deeper = scope_of(vec![ScopeEntry::hashed("a").expect("entry")]);
        assert!(!deeper.covers(""), "a deeper entry does not cover the root");

        let frame = postcard::to_stdvec(&ScopeEntryWire::Hashed {
            depth: 0,
            hash: [0u8; 32],
        })
        .expect("encode entry");
        assert!(
            matches!(
                postcard::from_bytes::<ScopeEntry>(&frame),
                Err(postcard::Error::SerdeDeCustom)
            ),
            "a depth-zero entry carrying another hash is malformed"
        );

        let frame = postcard::to_stdvec(&ScopeEntryWire::Hashed {
            depth: 257,
            hash: [0u8; 32],
        })
        .expect("encode entry");
        assert!(
            matches!(
                postcard::from_bytes::<ScopeEntry>(&frame),
                Err(postcard::Error::SerdeDeCustom)
            ),
            "a depth above the bound is malformed"
        );
    }

    #[test]
    fn stale_epoch_is_refused() {
        let keys = TestKeys::new();
        let grant_id = body(&keys, WindowRights::fetch()).grant_id;

        let mut stale = body(&keys, WindowRights::fetch());
        stale.epoch = 1;
        let window = sign_window(stale, &keys.device).expect("sign window");
        assert_eq!(
            verify_window(
                &window,
                &keys.holder_id(),
                NOW,
                SKEW,
                &Deny::allowing(grant_id, 2)
            ),
            Err(WindowError::StaleEpoch {
                window: 1,
                current: 2
            })
        );

        let mut newer = body(&keys, WindowRights::fetch());
        newer.epoch = 3;
        let window = sign_window(newer, &keys.device).expect("sign window");
        assert_eq!(
            verify_window(
                &window,
                &keys.holder_id(),
                NOW,
                SKEW,
                &Deny::allowing(grant_id, 2)
            ),
            Err(WindowError::StaleEpoch {
                window: 3,
                current: 2
            }),
            "a newer epoch is not the current one either"
        );

        let mut current = body(&keys, WindowRights::fetch());
        current.epoch = 2;
        let window = sign_window(current, &keys.device).expect("sign window");
        assert!(
            verify_window(
                &window,
                &keys.holder_id(),
                NOW,
                SKEW,
                &Deny::allowing(grant_id, 2)
            )
            .is_ok()
        );
    }

    #[test]
    fn unknown_grant_is_refused() {
        let keys = TestKeys::new();
        let window = window(&keys);
        assert_eq!(
            verify_window(&window, &keys.holder_id(), NOW, SKEW, &Deny::default()),
            Err(WindowError::UnknownGrant)
        );
        assert_eq!(
            verify_window(
                &window,
                &keys.holder_id(),
                NOW,
                SKEW,
                &Deny::allowing([9u8; 16], 0)
            ),
            Err(WindowError::UnknownGrant),
            "another grant's epoch does not admit this window"
        );
    }

    #[test]
    fn maximal_window_fits_the_window_bound() {
        let keys = TestKeys::new();
        let certificate =
            DeviceCertificate::issue(&keys.anchor, &keys.device, vec![0u8; super::MAX_NONCE_LEN])
                .expect("certificate");
        let extension = WindowExtension::sign(
            &keys.holder,
            &[2u8; 16],
            u64::MAX - 2,
            vec![0u8; super::MAX_NONCE_LEN],
        )
        .expect("extension");
        let entries: Vec<ScopeEntry> = (0..4)
            .map(|_| ScopeEntry::plain(vec![b'a'; MAX_SCOPE_COMPONENT_LEN]).expect("entry"))
            .collect();
        let scope = scope_of(entries);
        let body = OwnedWindowBody {
            version: super::WINDOW_VERSION,
            anchor: keys.anchor_id(),
            certificate,
            holder: keys.holder_id(),
            rights: WindowRights::fetch_read_write(),
            write_scope: Some(scope),
            not_before: u64::MAX - 1,
            expiry: u64::MAX,
            capability_id: [1u8; 16],
            line_id: [2u8; 16],
            grant_id: [3u8; 16],
            cycle: u64::MAX,
            epoch: u64::MAX,
            predecessor: Some([4u8; 16]),
            extension: Some(extension),
        };
        let encoded = postcard::to_stdvec(&body).expect("encode body").len();
        let window = encoded + iroh::Signature::LENGTH;
        assert_eq!(
            window, 4686,
            "the derivations in WIRE.md and MAX_WINDOW_BYTES must move together"
        );
        assert!(
            window <= MAX_WINDOW_BYTES,
            "a maximal window encodes to {window} bytes"
        );
        assert!(
            MAX_WINDOW_BYTES - window < MAX_WINDOW_BYTES / 10,
            "the cap is {MAX_WINDOW_BYTES} bytes and a maximal window uses {window}"
        );
    }
}
