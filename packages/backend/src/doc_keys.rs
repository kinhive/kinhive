//! Canonical iroh-docs key formats for share metadata and file manifests.
//!
//! Key payloads after `file:` / `meta:file:` are TB-DOC-KEY v2 wire paths: raw
//! name bytes, canonical form (see `sync::safe_path`). Keys are byte strings on
//! the wire — do not round-trip them through `String`.

pub const FILE_PREFIX: &str = "file:";
pub const META_FILE_PREFIX: &str = "meta:file:";
pub const META_NAME: &str = "meta:name";
pub const META_CREATED_AT: &str = "meta:createdAt";
pub const META_ROOT_PATH: &str = "meta:rootPath";

pub fn file_key(rel_path: &str) -> String {
    format!("{FILE_PREFIX}{rel_path}")
}

pub fn meta_file_key(rel_path: &str) -> String {
    format!("{META_FILE_PREFIX}{rel_path}")
}

/// Build the document key for a wire path payload.
pub fn file_key_bytes(rel_path: &[u8]) -> Vec<u8> {
    let mut key = FILE_PREFIX.as_bytes().to_vec();
    key.extend_from_slice(rel_path);
    key
}

/// Build the metadata document key for a wire path payload.
pub fn meta_file_key_bytes(rel_path: &[u8]) -> Vec<u8> {
    let mut key = META_FILE_PREFIX.as_bytes().to_vec();
    key.extend_from_slice(rel_path);
    key
}

/// Strip the `file:` prefix from a raw document key, returning the wire path
/// payload. `None` for any other key shape.
pub fn file_key_payload(key: &[u8]) -> Option<&[u8]> {
    key.strip_prefix(FILE_PREFIX.as_bytes())
}

/// Strip the `meta:file:` prefix from a raw document key, returning the wire
/// path payload. `None` for any other key shape.
pub fn meta_file_key_payload(key: &[u8]) -> Option<&[u8]> {
    key.strip_prefix(META_FILE_PREFIX.as_bytes())
}

// ── iroh-docs ↔ domain Space identity boundary ──────────────────────────────

/// Convert an `iroh-docs` [`iroh_docs::NamespaceId`] into the domain [`SpaceId`](crate::domain::space::SpaceId).
pub fn space_id_from_namespace(ns: iroh_docs::NamespaceId) -> crate::domain::space::SpaceId {
    crate::domain::space::SpaceId::from_bytes(*ns.as_bytes())
}

/// Convert a domain [`SpaceId`](crate::domain::space::SpaceId) into an `iroh-docs` [`iroh_docs::NamespaceId`].
pub fn namespace_from_space_id(id: crate::domain::space::SpaceId) -> iroh_docs::NamespaceId {
    iroh_docs::NamespaceId::from(id.to_bytes())
}

/// Convert an `iroh-docs` [`iroh_docs::CapabilityKind`] into the domain [`SpaceCapability`](crate::domain::space::SpaceCapability).
pub fn space_capability_from_kind(
    kind: iroh_docs::CapabilityKind,
) -> crate::domain::space::SpaceCapability {
    match kind {
        iroh_docs::CapabilityKind::Write => crate::domain::space::SpaceCapability::Write,
        iroh_docs::CapabilityKind::Read => crate::domain::space::SpaceCapability::Read,
    }
}

#[cfg(test)]
mod tests {
    use super::{file_key_bytes, file_key_payload, meta_file_key_bytes, meta_file_key_payload};

    #[test]
    fn key_payload_round_trips_raw_name_bytes() {
        let wire = &[b'a', 0xFF, b'/', b'b', b':', b'c'][..];
        assert_eq!(file_key_payload(&file_key_bytes(wire)), Some(wire));
        assert_eq!(
            meta_file_key_payload(&meta_file_key_bytes(wire)),
            Some(wire)
        );
    }

    #[test]
    fn payload_extraction_rejects_foreign_keys() {
        assert_eq!(file_key_payload(b"meta:file:x"), None);
        assert_eq!(file_key_payload(b"meta:name"), None);
        assert_eq!(meta_file_key_payload(b"file:x"), None);
    }

    #[test]
    fn space_id_matches_iroh_namespace_hex_encoding() {
        use std::str::FromStr;

        let ns = iroh_docs::NamespaceSecret::from_bytes(&[0x5a; 32])
            .public_key()
            .into();
        let space_id = super::space_id_from_namespace(ns);
        assert_eq!(space_id.to_string(), ns.to_string());
        assert_eq!(super::namespace_from_space_id(space_id), ns);
        assert_eq!(
            crate::domain::space::SpaceId::from_str(&ns.to_string()),
            Ok(space_id)
        );
    }
}
