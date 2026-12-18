//! Key hierarchy and symmetric primitives for an owned v2 Space.
//!
//! Content keys are derived from the Space secret and the plaintext hash, so
//! identical content inside one Space converges on one ciphertext. Content is
//! encrypted as chunked AES-256-GCM with a fixed chunk size. A K2 envelope
//! seals one epoch key to a holder's endpoint key with an ephemeral X25519
//! exchange (the holder key converted from Ed25519) and AES-256-GCM.
//!
//! Domain tags separate every use of the same primitive: content keys, chunk
//! AEAD, envelope sealing, the deny register and the envelope lookup key.

use std::fmt;

use aes_gcm::aead::{Aead, Key, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce as AesNonce};
use curve25519_dalek::montgomery::MontgomeryPoint;
use ed25519_dalek::{SigningKey, VerifyingKey};
use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};

use crate::bounded::{BoundError, BoundedBytes};
use crate::id::SpaceId;

/// Length of every symmetric key this module handles.
pub const KEY_LEN: usize = 32;

/// A 32-byte symmetric key (Space secret, epoch key or content key).
pub type SymKey = [u8; KEY_LEN];

/// The fixed content chunk size, in plaintext bytes.
///
/// Fixed by prototype 5 (chunked AEAD throughput and verified ranges): 256 KiB
/// keeps a one-chunk range request cheap while every chunk still fits one
/// QUIC packet batch and one AES-GCM call.
pub const CHUNK_SIZE: usize = 256 * 1024;

/// Version byte of the content ciphertext framing.
pub const CONTENT_VERSION: u8 = 1;

/// Domain tag of a content key derivation.
pub const CONTENT_KEY_TAG: &[u8] = b"kinhive/content-key/v1";

/// Domain tag of a content chunk's associated data.
pub const CONTENT_CHUNK_TAG: &[u8] = b"kinhive/content-chunk/v1";

/// Domain tag of a K2 envelope.
pub const ENVELOPE_DOMAIN_TAG: &[u8] = b"kinhive/key-envelope/v1";

/// Domain tag of the per-Space keyed hash of a denied node id.
pub const DENY_NODE_TAG: &[u8] = b"kinhive/head-deny-node/v1";

/// Domain tag of the per-Space keyed hash that indexes a K2 envelope.
pub const ENVELOPE_LOOKUP_TAG: &[u8] = b"kinhive/envelope-lookup/v1";

/// Version byte of a K2 envelope.
pub const ENVELOPE_VERSION: u8 = 1;

/// Most chunks one content plaintext may be split into.
pub const MAX_CHUNKS: usize = 4096;

/// Largest ciphertext body of one K2 envelope (a key plus its tag).
pub const MAX_ENVELOPE_CIPHERTEXT: usize = 64;

/// A failure to encrypt, decrypt or seal key material.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyError {
    /// A format version this implementation does not know.
    UnsupportedVersion(u8),
    /// Authentication failed or the ciphertext is malformed.
    DecryptFailed,
    /// The envelope's keyed lookup names another holder.
    EnvelopeMismatch,
    /// The holder's endpoint key is not a usable Ed25519 key.
    BadHolderKey,
    /// A bounded field does not fit its bound.
    Bound(BoundError),
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported key format version {version}")
            }
            Self::DecryptFailed => f.write_str("ciphertext authentication failed"),
            Self::EnvelopeMismatch => f.write_str("the envelope is sealed to another holder"),
            Self::BadHolderKey => f.write_str("the holder endpoint key is not usable"),
            Self::Bound(err) => write!(f, "bounded field: {err}"),
        }
    }
}

impl std::error::Error for KeyError {}

impl From<BoundError> for KeyError {
    fn from(err: BoundError) -> Self {
        Self::Bound(err)
    }
}

/// The BLAKE3-256 hash of `bytes`.
pub fn plaintext_hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

/// The content key of one plaintext version: `KDF(Space secret, plaintext hash)`.
pub fn content_key(space_secret: &SymKey, plaintext_hash: &[u8; 32]) -> SymKey {
    let mut hasher = blake3::Hasher::new_keyed(space_secret);
    hasher.update(CONTENT_KEY_TAG);
    hasher.update(plaintext_hash);
    *hasher.finalize().as_bytes()
}

/// The keyed hash of a node id under the Space key and one domain tag.
///
/// `K` is public, so this is a public salt: whoever knows a node id can test
/// the hash. Nobody learns a node id it did not already know.
pub fn keyed_node_hash(tag: &[u8], space: &SpaceId, node: &EndpointId) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_keyed(space.as_bytes());
    hasher.update(tag);
    hasher.update(node.as_bytes());
    *hasher.finalize().as_bytes()
}

/// The byte-plane deny register entry of a node id.
pub fn deny_node_hash(space: &SpaceId, node: &EndpointId) -> [u8; 32] {
    keyed_node_hash(DENY_NODE_TAG, space, node)
}

/// The K2 envelope lookup key of a holder.
pub fn envelope_lookup(space: &SpaceId, holder: &EndpointId) -> [u8; 32] {
    keyed_node_hash(ENVELOPE_LOOKUP_TAG, space, holder)
}

fn chunk_aad(chunk_index: u64, chunk_count: u32, total_len: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(CONTENT_CHUNK_TAG.len() + 20);
    aad.extend_from_slice(CONTENT_CHUNK_TAG);
    aad.extend_from_slice(&chunk_index.to_le_bytes());
    aad.extend_from_slice(&chunk_count.to_le_bytes());
    aad.extend_from_slice(&total_len.to_le_bytes());
    aad
}

fn chunk_nonce(chunk_index: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&chunk_index.to_be_bytes());
    nonce
}

#[derive(Serialize, Deserialize)]
struct ContentWire {
    version: u8,
    total_len: u64,
    chunk_count: u32,
    chunks: Vec<BoundedBytes<{ CHUNK_SIZE + 16 }>>,
}

/// Encrypts `plaintext` under `key` as chunked AES-256-GCM.
///
/// The framing is a version byte, the plaintext length, the chunk count and
/// one length-prefixed ciphertext per chunk. The chunk count and the plaintext
/// length are authenticated in every chunk's associated data, so a reordered,
/// dropped or padded chunk fails to decrypt.
pub fn encrypt_content(key: &SymKey, plaintext: &[u8]) -> Result<Vec<u8>, KeyError> {
    let chunk_count = plaintext.len().div_ceil(CHUNK_SIZE);
    if chunk_count > MAX_CHUNKS {
        return Err(KeyError::DecryptFailed);
    }
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::try_from(&key[..]).expect("32-byte key"));
    let total_len = plaintext.len() as u64;
    let mut chunks = Vec::with_capacity(chunk_count);
    for (index, chunk) in plaintext.chunks(CHUNK_SIZE).enumerate() {
        let nonce = chunk_nonce(index as u64);
        let aad = chunk_aad(index as u64, chunk_count as u32, total_len);
        let ciphertext = cipher
            .encrypt(
                &AesNonce::try_from(&nonce[..]).expect("12-byte nonce"),
                Payload {
                    msg: chunk,
                    aad: &aad,
                },
            )
            .map_err(|_| KeyError::DecryptFailed)?;
        chunks.push(BoundedBytes::new(ciphertext)?);
    }
    let wire = ContentWire {
        version: CONTENT_VERSION,
        total_len,
        chunk_count: chunk_count as u32,
        chunks,
    };
    postcard::to_stdvec(&wire).map_err(|_| KeyError::DecryptFailed)
}

/// Decrypts a ciphertext produced by [`encrypt_content`].
pub fn decrypt_content(key: &SymKey, ciphertext: &[u8]) -> Result<Vec<u8>, KeyError> {
    let wire: ContentWire =
        postcard::from_bytes(ciphertext).map_err(|_| KeyError::DecryptFailed)?;
    if wire.version != CONTENT_VERSION {
        return Err(KeyError::UnsupportedVersion(wire.version));
    }
    if wire.chunks.len() != wire.chunk_count as usize || wire.chunk_count as usize > MAX_CHUNKS {
        return Err(KeyError::DecryptFailed);
    }
    if wire.total_len > (wire.chunk_count as u64).saturating_mul(CHUNK_SIZE as u64) {
        return Err(KeyError::DecryptFailed);
    }
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::try_from(&key[..]).expect("32-byte key"));
    let mut plaintext = Vec::with_capacity(wire.total_len as usize);
    for (index, chunk) in wire.chunks.iter().enumerate() {
        let nonce = chunk_nonce(index as u64);
        let aad = chunk_aad(index as u64, wire.chunk_count, wire.total_len);
        let clear = cipher
            .decrypt(
                &AesNonce::try_from(&nonce[..]).expect("12-byte nonce"),
                Payload {
                    msg: chunk.as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| KeyError::DecryptFailed)?;
        plaintext.extend_from_slice(&clear);
    }
    if plaintext.len() as u64 != wire.total_len {
        return Err(KeyError::DecryptFailed);
    }
    Ok(plaintext)
}

/// A K2 envelope: one epoch key sealed to one holder's endpoint key.
///
/// `lookup` is the per-Space keyed hash of the holder's node id, so the map of
/// envelopes carries no node id in clear. The sealing key is derived from the
/// ephemeral-static X25519 shared secret with the lookup key and the ephemeral
/// public key in the derivation input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEnvelope {
    /// Always [`ENVELOPE_VERSION`].
    pub version: u8,
    /// The holder's envelope lookup key.
    pub lookup: [u8; 32],
    /// The ephemeral X25519 public key.
    pub ephemeral: [u8; 32],
    /// The AES-256-GCM nonce.
    pub nonce: [u8; 12],
    /// The sealed epoch key.
    pub ciphertext: BoundedBytes<MAX_ENVELOPE_CIPHERTEXT>,
}

fn envelope_public_key(holder: &EndpointId) -> Result<MontgomeryPoint, KeyError> {
    let verifying =
        VerifyingKey::from_bytes(holder.as_bytes()).map_err(|_| KeyError::BadHolderKey)?;
    Ok(verifying.to_montgomery())
}

fn envelope_sealing_key(
    shared: &[u8; 32],
    lookup: &[u8; 32],
    ephemeral: &[u8; 32],
    space: &SpaceId,
) -> SymKey {
    let mut hasher = blake3::Hasher::new();
    hasher.update(ENVELOPE_DOMAIN_TAG);
    hasher.update(shared);
    hasher.update(lookup);
    hasher.update(ephemeral);
    hasher.update(space.as_bytes());
    *hasher.finalize().as_bytes()
}

/// Seals `epoch_key` to `holder` for `space`.
///
/// `ephemeral_secret` and `nonce` are caller-supplied randomness: the crate
/// keeps the primitive deterministic so a test vector pins it.
pub fn seal_epoch_key(
    space: &SpaceId,
    epoch_key: &SymKey,
    holder: &EndpointId,
    ephemeral_secret: &[u8; 32],
    nonce: [u8; 12],
) -> Result<KeyEnvelope, KeyError> {
    let holder_point = envelope_public_key(holder)?;
    let ephemeral_point = MontgomeryPoint::mul_base_clamped(*ephemeral_secret);
    let shared = holder_point.mul_clamped(*ephemeral_secret).to_bytes();
    let lookup = envelope_lookup(space, holder);
    let sealing = envelope_sealing_key(&shared, &lookup, &ephemeral_point.to_bytes(), space);
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::try_from(&sealing[..]).expect("32-byte key"));
    let ciphertext = cipher
        .encrypt(
            &AesNonce::try_from(&nonce[..]).expect("12-byte nonce"),
            Payload {
                msg: epoch_key,
                aad: &lookup,
            },
        )
        .map_err(|_| KeyError::DecryptFailed)?;
    Ok(KeyEnvelope {
        version: ENVELOPE_VERSION,
        lookup,
        ephemeral: ephemeral_point.to_bytes(),
        nonce,
        ciphertext: BoundedBytes::new(ciphertext)?,
    })
}

/// Opens an envelope sealed to `holder` under `space`.
pub fn open_epoch_key(
    space: &SpaceId,
    envelope: &KeyEnvelope,
    holder: &SecretKey,
) -> Result<SymKey, KeyError> {
    if envelope.version != ENVELOPE_VERSION {
        return Err(KeyError::UnsupportedVersion(envelope.version));
    }
    let expected = envelope_lookup(space, &holder.public());
    if expected != envelope.lookup {
        return Err(KeyError::EnvelopeMismatch);
    }
    let scalar = SigningKey::from_bytes(&holder.to_bytes()).to_scalar_bytes();
    let shared = MontgomeryPoint(envelope.ephemeral)
        .mul_clamped(scalar)
        .to_bytes();
    let sealing = envelope_sealing_key(&shared, &expected, &envelope.ephemeral, space);
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::try_from(&sealing[..]).expect("32-byte key"));
    let clear = cipher
        .decrypt(
            &AesNonce::try_from(&envelope.nonce[..]).expect("12-byte nonce"),
            Payload {
                msg: envelope.ciphertext.as_bytes(),
                aad: &expected,
            },
        )
        .map_err(|_| KeyError::DecryptFailed)?;
    let key: SymKey = clear.try_into().map_err(|_| KeyError::DecryptFailed)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::{
        KeyError, SymKey, content_key, decrypt_content, encrypt_content, envelope_lookup,
        keyed_node_hash, open_epoch_key, plaintext_hash, seal_epoch_key,
    };
    use crate::id::SpaceId;

    fn space() -> SpaceId {
        SpaceId::from_bytes([9u8; 32])
    }

    #[test]
    fn content_encrypts_and_decrypts_across_chunk_boundaries() {
        let key: SymKey = [7u8; 32];
        for len in [0usize, 1, 1024, super::CHUNK_SIZE, super::CHUNK_SIZE + 17] {
            let plaintext: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let ciphertext = encrypt_content(&key, &plaintext).expect("encrypt");
            if !plaintext.is_empty() {
                assert_ne!(
                    ciphertext.get(..plaintext.len()),
                    Some(plaintext.as_slice()),
                    "ciphertext must not carry the plaintext"
                );
            }
            let clear = decrypt_content(&key, &ciphertext).expect("decrypt");
            assert_eq!(clear, plaintext, "len {len} must round-trip");
        }
    }

    #[test]
    fn a_wrong_key_or_tampered_chunk_refuses_to_decrypt() {
        let key: SymKey = [7u8; 32];
        let plaintext = vec![3u8; 1024];
        let ciphertext = encrypt_content(&key, &plaintext).expect("encrypt");
        assert_eq!(
            decrypt_content(&[8u8; 32], &ciphertext),
            Err(KeyError::DecryptFailed)
        );
        let mut tampered = ciphertext.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert_eq!(
            decrypt_content(&key, &tampered),
            Err(KeyError::DecryptFailed)
        );
    }

    #[test]
    fn content_key_is_deterministic_per_space_secret_and_plaintext() {
        let secret: SymKey = [1u8; 32];
        let hash = plaintext_hash(b"hello");
        assert_eq!(content_key(&secret, &hash), content_key(&secret, &hash));
        assert_ne!(
            content_key(&secret, &hash),
            content_key(&[2u8; 32], &hash),
            "a different Space secret derives a different key"
        );
        assert_ne!(
            content_key(&secret, &hash),
            content_key(&secret, &plaintext_hash(b"other"))
        );
    }

    #[test]
    fn an_envelope_opens_only_for_its_holder() {
        let space = space();
        let holder = SecretKey::generate();
        let other = SecretKey::generate();
        let epoch_key: SymKey = [42u8; 32];
        let envelope = seal_epoch_key(&space, &epoch_key, &holder.public(), &[5u8; 32], [6u8; 12])
            .expect("seal");
        assert_eq!(
            envelope.lookup,
            envelope_lookup(&space, &holder.public()),
            "the envelope is indexed by the holder's keyed hash"
        );
        assert_eq!(
            open_epoch_key(&space, &envelope, &holder).expect("open"),
            epoch_key
        );
        assert_eq!(
            open_epoch_key(&space, &envelope, &other),
            Err(KeyError::EnvelopeMismatch)
        );
    }

    #[test]
    fn keyed_node_hashes_separate_their_domain_tags() {
        let space = space();
        let node = SecretKey::generate().public();
        assert_ne!(
            keyed_node_hash(b"kinhive/head-deny-node/v1", &space, &node),
            keyed_node_hash(b"kinhive/envelope-lookup/v1", &space, &node),
            "two domain tags produce two different hashes"
        );
        assert_eq!(
            keyed_node_hash(b"kinhive/head-deny-node/v1", &space, &node),
            keyed_node_hash(b"kinhive/head-deny-node/v1", &space, &node)
        );
    }
}
