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

/// Most chunks one content plaintext may be split into: the chunk count field
/// is a `u32`, so a plaintext is bounded only by the filesystem its Space is
/// mirrored on (at most `u32::MAX` chunks of 256 KiB).
pub const MAX_CHUNKS: usize = u32::MAX as usize;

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

#[derive(Clone, Copy)]
struct ContentHeader {
    total_len: u64,
    chunk_count: u32,
}

fn cipher_for(key: &SymKey) -> Aes256Gcm {
    Aes256Gcm::new(&Key::<Aes256Gcm>::try_from(&key[..]).expect("32-byte key"))
}

/// Appends `value` as an unsigned LEB128 varint, the encoding postcard gives an
/// unsigned field.
fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Parses one varint from the front of `buf`; `None` means more bytes are needed.
fn take_varint(buf: &[u8]) -> Result<Option<(u64, usize)>, KeyError> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for (index, &byte) in buf.iter().enumerate() {
        if index >= 10 {
            return Err(KeyError::DecryptFailed);
        }
        let low = u64::from(byte & 0x7f);
        if shift == 63 && low > 1 {
            return Err(KeyError::DecryptFailed);
        }
        value |= low << shift;
        if byte & 0x80 == 0 {
            if index > 0 && byte == 0 {
                return Err(KeyError::DecryptFailed);
            }
            return Ok(Some((value, index + 1)));
        }
        shift += 7;
    }
    Ok(None)
}

fn seal_chunk(
    cipher: &Aes256Gcm,
    index: u64,
    chunk_count: u32,
    total_len: u64,
    plaintext: &[u8],
) -> Result<Vec<u8>, KeyError> {
    let nonce = chunk_nonce(index);
    let aad = chunk_aad(index, chunk_count, total_len);
    cipher
        .encrypt(
            &AesNonce::try_from(&nonce[..]).expect("12-byte nonce"),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| KeyError::DecryptFailed)
}

fn open_chunk(
    cipher: &Aes256Gcm,
    index: u64,
    header: ContentHeader,
    ciphertext: &[u8],
) -> Result<Vec<u8>, KeyError> {
    let nonce = chunk_nonce(index);
    let aad = chunk_aad(index, header.chunk_count, header.total_len);
    cipher
        .decrypt(
            &AesNonce::try_from(&nonce[..]).expect("12-byte nonce"),
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| KeyError::DecryptFailed)
}

/// Streaming sealer for the content framing: emits the exact bytes of
/// [`encrypt_content`] one chunk at a time.
///
/// Call [`ContentSealer::header`], feed the plaintext through
/// [`ContentSealer::seal`] in pieces of any size, then [`ContentSealer::finish`].
/// Working memory is one pending 256 KiB chunk plus what a single call hands in.
pub struct ContentSealer {
    cipher: Aes256Gcm,
    total_len: u64,
    chunk_count: u32,
    next_index: u32,
    pending: Vec<u8>,
    fed: u64,
}

impl ContentSealer {
    /// Seals a plaintext of `total_len` bytes under `key`; the caller must feed
    /// exactly that many bytes.
    pub fn new(key: &SymKey, total_len: u64) -> Result<Self, KeyError> {
        let chunk_count = total_len.div_ceil(CHUNK_SIZE as u64);
        if chunk_count > MAX_CHUNKS as u64 {
            return Err(KeyError::DecryptFailed);
        }
        Ok(Self {
            cipher: cipher_for(key),
            total_len,
            chunk_count: chunk_count as u32,
            next_index: 0,
            pending: Vec::new(),
            fed: 0,
        })
    }

    /// The framing header: version byte, plaintext length, chunk count and
    /// the chunk list's length prefix (postcard repeats the count for the
    /// `Vec` field).
    pub fn header(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12);
        out.push(CONTENT_VERSION);
        put_varint(&mut out, self.total_len);
        put_varint(&mut out, u64::from(self.chunk_count));
        put_varint(&mut out, u64::from(self.chunk_count));
        out
    }

    /// Consumes the next piece of plaintext, appending framed ciphertext to `out`.
    pub fn seal(&mut self, mut plaintext: &[u8], out: &mut Vec<u8>) -> Result<(), KeyError> {
        self.fed += plaintext.len() as u64;
        if self.fed > self.total_len {
            return Err(KeyError::DecryptFailed);
        }
        while !plaintext.is_empty() {
            if self.pending.is_empty() && plaintext.len() >= CHUNK_SIZE {
                let (chunk, rest) = plaintext.split_at(CHUNK_SIZE);
                self.emit_chunk(chunk, out)?;
                plaintext = rest;
            } else {
                let take = (CHUNK_SIZE - self.pending.len()).min(plaintext.len());
                self.pending.extend_from_slice(&plaintext[..take]);
                plaintext = &plaintext[take..];
                if self.pending.len() == CHUNK_SIZE {
                    let chunk = std::mem::take(&mut self.pending);
                    self.emit_chunk(&chunk, out)?;
                }
            }
        }
        Ok(())
    }

    /// Seals the final partial chunk and checks that exactly `total_len` bytes
    /// were fed.
    pub fn finish(mut self, out: &mut Vec<u8>) -> Result<(), KeyError> {
        if self.fed != self.total_len {
            return Err(KeyError::DecryptFailed);
        }
        if !self.pending.is_empty() {
            let chunk = std::mem::take(&mut self.pending);
            self.emit_chunk(&chunk, out)?;
        }
        if self.next_index != self.chunk_count {
            return Err(KeyError::DecryptFailed);
        }
        Ok(())
    }

    fn emit_chunk(&mut self, chunk: &[u8], out: &mut Vec<u8>) -> Result<(), KeyError> {
        let ciphertext = seal_chunk(
            &self.cipher,
            u64::from(self.next_index),
            self.chunk_count,
            self.total_len,
            chunk,
        )?;
        put_varint(out, ciphertext.len() as u64);
        out.extend_from_slice(&ciphertext);
        self.next_index += 1;
        Ok(())
    }
}

/// Streaming reader for the content framing: accepts ciphertext in pieces of
/// any size and appends the decrypted plaintext to the caller's buffer.
///
/// After each [`ContentReader::push`] the internal buffer holds at most one
/// unfinished chunk, so working memory stays bounded by a chunk plus the piece
/// handed in. [`ContentReader::finish`] verifies the framing is complete.
pub struct ContentReader {
    cipher: Aes256Gcm,
    header: Option<ContentHeader>,
    buf: Vec<u8>,
    next_index: u32,
    written: u64,
}

impl ContentReader {
    /// Reads content sealed under `key`.
    pub fn new(key: &SymKey) -> Self {
        Self {
            cipher: cipher_for(key),
            header: None,
            buf: Vec::new(),
            next_index: 0,
            written: 0,
        }
    }

    /// Feeds ciphertext bytes, appending any plaintext they complete to `out`.
    ///
    /// The plaintext is complete only after [`ContentReader::finish`] succeeds.
    pub fn push(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(), KeyError> {
        self.buf.extend_from_slice(bytes);
        self.drain(out)
    }

    /// Verifies the framing is complete and returns the plaintext length.
    pub fn finish(self) -> Result<u64, KeyError> {
        let header = self.header.ok_or(KeyError::DecryptFailed)?;
        if self.next_index != header.chunk_count
            || !self.buf.is_empty()
            || self.written != header.total_len
        {
            return Err(KeyError::DecryptFailed);
        }
        Ok(header.total_len)
    }

    fn drain(&mut self, out: &mut Vec<u8>) -> Result<(), KeyError> {
        loop {
            if self.header.is_none() {
                let Some((header, used)) = parse_content_header(&self.buf)? else {
                    return Ok(());
                };
                self.header = Some(header);
                self.buf.drain(..used);
            }
            let header = self.header.expect("header parsed above");
            if self.next_index == header.chunk_count {
                return if self.buf.is_empty() {
                    Ok(())
                } else {
                    Err(KeyError::DecryptFailed)
                };
            }
            let Some((len, used)) = take_varint(&self.buf)? else {
                return Ok(());
            };
            let len = usize::try_from(len).map_err(|_| KeyError::DecryptFailed)?;
            let expected_plain = if self.next_index + 1 == header.chunk_count {
                header.total_len - u64::from(header.chunk_count - 1) * CHUNK_SIZE as u64
            } else {
                CHUNK_SIZE as u64
            };
            if len != (expected_plain + 16) as usize {
                return Err(KeyError::DecryptFailed);
            }
            if self.buf.len() < used + len {
                return Ok(());
            }
            let clear = open_chunk(
                &self.cipher,
                u64::from(self.next_index),
                header,
                &self.buf[used..used + len],
            )?;
            if clear.len() as u64 != expected_plain {
                return Err(KeyError::DecryptFailed);
            }
            self.written += clear.len() as u64;
            out.extend_from_slice(&clear);
            self.next_index += 1;
            self.buf.drain(..used + len);
        }
    }
}

fn parse_content_header(buf: &[u8]) -> Result<Option<(ContentHeader, usize)>, KeyError> {
    let Some(&version) = buf.first() else {
        return Ok(None);
    };
    if version != CONTENT_VERSION {
        return Err(KeyError::UnsupportedVersion(version));
    }
    let Some((total_len, len_bytes)) = take_varint(&buf[1..])? else {
        return Ok(None);
    };
    let mut used = 1 + len_bytes;
    let Some((chunk_count, count_bytes)) = take_varint(&buf[used..])? else {
        return Ok(None);
    };
    used += count_bytes;
    let Some((list_len, list_bytes)) = take_varint(&buf[used..])? else {
        return Ok(None);
    };
    used += list_bytes;
    if chunk_count > MAX_CHUNKS as u64
        || chunk_count != total_len.div_ceil(CHUNK_SIZE as u64)
        || list_len != chunk_count
    {
        return Err(KeyError::DecryptFailed);
    }
    Ok(Some((
        ContentHeader {
            total_len,
            chunk_count: chunk_count as u32,
        },
        used,
    )))
}

/// Encrypts `plaintext` under `key` as chunked AES-256-GCM.
///
/// The framing is a version byte, the plaintext length, the chunk count and
/// one length-prefixed ciphertext per chunk. The chunk count and the plaintext
/// length are authenticated in every chunk's associated data, so a reordered,
/// dropped or padded chunk fails to decrypt. Convenience for small in-memory
/// values: the whole ciphertext is held in RAM. Large content streams through
/// [`ContentSealer`] / [`ContentReader`].
pub fn encrypt_content(key: &SymKey, plaintext: &[u8]) -> Result<Vec<u8>, KeyError> {
    let mut sealer = ContentSealer::new(key, plaintext.len() as u64)?;
    let mut out = sealer.header();
    sealer.seal(plaintext, &mut out)?;
    sealer.finish(&mut out)?;
    Ok(out)
}

/// Decrypts a ciphertext produced by [`encrypt_content`].
///
/// Buffers the whole plaintext; streaming callers use [`ContentReader`].
pub fn decrypt_content(key: &SymKey, ciphertext: &[u8]) -> Result<Vec<u8>, KeyError> {
    let mut reader = ContentReader::new(key);
    let mut plaintext = Vec::new();
    for piece in ciphertext.chunks(CHUNK_SIZE + 32) {
        reader.push(piece, &mut plaintext)?;
    }
    reader.finish()?;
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
        CONTENT_VERSION, ContentReader, ContentSealer, KeyError, SymKey, content_key,
        decrypt_content, encrypt_content, envelope_lookup, keyed_node_hash, open_epoch_key,
        plaintext_hash, seal_epoch_key,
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
    fn streaming_sealer_emits_the_postcard_wire_byte_for_byte() {
        #[derive(serde::Serialize)]
        struct ContentWire {
            version: u8,
            total_len: u64,
            chunk_count: u32,
            chunks: Vec<Vec<u8>>,
        }
        let key: SymKey = [7u8; 32];
        for len in [
            0usize,
            1,
            1024,
            super::CHUNK_SIZE - 1,
            super::CHUNK_SIZE,
            super::CHUNK_SIZE + 17,
            super::CHUNK_SIZE * 2,
            super::CHUNK_SIZE * 2 + 5,
        ] {
            let plaintext: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
            let whole = encrypt_content(&key, &plaintext).expect("encrypt");
            let chunk_count = len.div_ceil(super::CHUNK_SIZE);
            let cipher = super::cipher_for(&key);
            let chunks: Vec<Vec<u8>> = (0..chunk_count)
                .map(|index| {
                    let start = index * super::CHUNK_SIZE;
                    let end = (start + super::CHUNK_SIZE).min(len);
                    super::seal_chunk(
                        &cipher,
                        index as u64,
                        chunk_count as u32,
                        len as u64,
                        &plaintext[start..end],
                    )
                    .expect("chunk")
                })
                .collect();
            let reference = postcard::to_stdvec(&ContentWire {
                version: CONTENT_VERSION,
                total_len: len as u64,
                chunk_count: chunk_count as u32,
                chunks,
            })
            .expect("reference wire");
            assert_eq!(
                whole, reference,
                "the sealer framing equals the postcard wire (len {len})"
            );

            let mut sealer = ContentSealer::new(&key, len as u64).expect("sealer");
            let mut streamed = sealer.header();
            let mut offset = 0usize;
            let mut step = 1usize;
            while offset < plaintext.len() {
                let end = (offset + step).min(plaintext.len());
                sealer
                    .seal(&plaintext[offset..end], &mut streamed)
                    .expect("seal");
                offset = end;
                step = (step * 3 + 1) % 90_011;
                if step == 0 {
                    step = 1;
                }
            }
            sealer.finish(&mut streamed).expect("finish");
            assert_eq!(
                streamed, whole,
                "piecewise sealing matches one-shot sealing (len {len})"
            );
        }
    }

    #[test]
    fn streaming_reader_takes_small_pushes_and_refuses_damage() {
        let key: SymKey = [7u8; 32];
        let plaintext: Vec<u8> = (0..(super::CHUNK_SIZE * 2 + 13))
            .map(|i| (i % 253) as u8)
            .collect();
        let ciphertext = encrypt_content(&key, &plaintext).expect("encrypt");

        let mut reader = ContentReader::new(&key);
        let mut clear = Vec::new();
        for piece in ciphertext.chunks(7) {
            reader.push(piece, &mut clear).expect("push");
        }
        assert_eq!(reader.finish().expect("finish"), plaintext.len() as u64);
        assert_eq!(clear, plaintext);

        let mut reader = ContentReader::new(&[8u8; 32]);
        let mut clear = Vec::new();
        assert_eq!(
            reader.push(&ciphertext, &mut clear),
            Err(KeyError::DecryptFailed)
        );

        let mut reader = ContentReader::new(&key);
        let mut clear = Vec::new();
        reader
            .push(&ciphertext[..ciphertext.len() - 1], &mut clear)
            .expect("partial chunk");
        assert_eq!(reader.finish(), Err(KeyError::DecryptFailed));

        let mut reader = ContentReader::new(&key);
        let mut clear = Vec::new();
        reader.push(&ciphertext, &mut clear).expect("push");
        assert_eq!(
            reader.push(&[0u8], &mut clear),
            Err(KeyError::DecryptFailed),
            "trailing bytes after the last chunk are refused"
        );
    }

    #[test]
    fn sealed_content_length_must_match_the_declared_total() {
        let key: SymKey = [7u8; 32];
        let mut sealer = ContentSealer::new(&key, 10).expect("sealer");
        let mut out = sealer.header();
        sealer.seal(b"short", &mut out).expect("partial");
        assert_eq!(sealer.finish(&mut out), Err(KeyError::DecryptFailed));
    }

    #[test]
    fn content_framing_matches_a_known_answer() {
        let key: SymKey = [7u8; 32];
        let plaintext = b"kinhive streaming known answer";
        let ciphertext = encrypt_content(&key, plaintext).expect("encrypt");
        let expected = concat!(
            "011e01012e0ab1cada92e46ec89273fd01a51622c0dacfc2971cabc57b777bf3bf2",
            "a9b6f5b77264c179368f91c92a10933e1cc"
        );
        let expected: Vec<u8> = (0..expected.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&expected[i..i + 2], 16).expect("hex"))
            .collect();
        assert_eq!(ciphertext, expected);
        assert_eq!(
            decrypt_content(&key, &expected).expect("decrypt"),
            plaintext
        );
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
