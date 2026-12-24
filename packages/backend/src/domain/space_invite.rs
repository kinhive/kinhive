//! Space Invite: user-facing sharing primitive.
//!
//! A Space Invite wraps a `space_id`, `entitlement_id`, and `source_nodes` list
//! into a compact, shareable string. It replaces raw DocTickets as the user-facing
//! sharing unit.
//!
//! Spec: specs/authorization.md § "Directional Trust Model"

use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// A source node that can provide content for this invite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteSource {
    /// The node's public key / EndpointId as hex string.
    pub node_id: String,
    /// Optional relay URL for NAT traversal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
    /// Direct socket addresses (for LAN/local connections without relay).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub direct_addresses: Vec<String>,
}

/// A Space Invite — the user-facing sharing primitive.
///
/// Contains everything needed to join a space without exposing the namespace
/// secret key (always read-only access).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceInvite {
    /// The namespace ID of the space to join.
    pub space_id: String,
    /// The entitlement ID for authorization (first-claimer-wins binding).
    pub entitlement_id: String,
    /// Nodes that can provide content for this space.
    pub source_nodes: Vec<InviteSource>,
    /// Capability of the re-share edge this invite offers its joiner.
    ///
    /// The transport ticket is Read-mode regardless; a `Write` edge is an
    /// app-level permission the joiner exercises over the write-forward channel.
    #[serde(default)]
    pub edge_capability: crate::domain::edge_reducer::EdgeCapability,
    /// RFC 3339 UTC deadline for redeeming this invite, with second precision.
    ///
    /// Display-only: it lets the joiner see the deadline before redeeming. The
    /// issuer's stored `link_expires_at` is the only one the claim gate reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_expires_at: Option<String>,
    /// The Space's engine: `v2` for an owned v2 Space, absent for v1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
}

/// Prefix for invite strings to distinguish from raw DocTickets.
const INVITE_PREFIX: &str = "kinhive1_";

impl SpaceInvite {
    /// Serialize this invite to a compact, shareable string.
    ///
    /// Format: `kinhive1_<BASE32(JSON)>`
    pub fn to_string_repr(&self) -> String {
        let json = serde_json::to_vec(self).expect("SpaceInvite is always serializable");
        let encoded = data_encoding::BASE32_NOPAD.encode(&json);
        format!("{INVITE_PREFIX}{}", encoded.to_lowercase())
    }

    /// Parse a Space Invite from its string representation.
    pub fn from_string_repr(s: &str) -> Result<Self, AppError> {
        let body = s
            .strip_prefix(INVITE_PREFIX)
            .ok_or_else(|| AppError::bad_request("invalid invite: missing prefix"))?;

        let bytes = data_encoding::BASE32_NOPAD
            .decode(body.to_uppercase().as_bytes())
            .map_err(|_| AppError::bad_request("invalid invite: bad encoding"))?;

        serde_json::from_slice(&bytes)
            .map_err(|_| AppError::bad_request("invalid invite: malformed payload"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_invite() -> SpaceInvite {
        SpaceInvite {
            space_id: "abc123def456".to_string(),
            entitlement_id: "ent-789".to_string(),
            edge_capability: crate::domain::edge_reducer::EdgeCapability::Write,
            link_expires_at: None,
            engine: None,
            source_nodes: vec![
                InviteSource {
                    node_id: "node_aaa".to_string(),
                    relay_url: Some("https://relay.example.com".to_string()),
                    direct_addresses: vec![],
                },
                InviteSource {
                    node_id: "node_bbb".to_string(),
                    relay_url: None,
                    direct_addresses: vec![],
                },
            ],
        }
    }

    #[test]
    fn round_trip_serialization() {
        let invite = sample_invite();
        let encoded = invite.to_string_repr();

        assert!(encoded.starts_with("kinhive1_"));
        assert!(!encoded.contains(char::is_uppercase)); // lowercase base32

        let decoded = SpaceInvite::from_string_repr(&encoded).unwrap();
        assert_eq!(decoded, invite);
    }

    #[test]
    fn rejects_missing_prefix() {
        let result = SpaceInvite::from_string_repr("not_an_invite_string");
        assert!(result.is_err());
    }

    #[test]
    fn rejects_bad_encoding() {
        let result = SpaceInvite::from_string_repr("kinhive1_!!!invalid!!!");
        assert!(result.is_err());
    }

    #[test]
    fn rejects_malformed_json() {
        let bad_json = b"not json at all";
        let encoded = data_encoding::BASE32_NOPAD.encode(bad_json);
        let invite_str = format!("kinhive1_{}", encoded.to_lowercase());
        let result = SpaceInvite::from_string_repr(&invite_str);
        assert!(result.is_err());
    }

    #[test]
    fn does_not_contain_namespace_secret() {
        let invite = sample_invite();
        let encoded = invite.to_string_repr();
        // The encoded string should NOT contain any raw key material
        // (space_id is a public namespace ID, not a secret)
        assert!(!encoded.contains("secret"));
    }

    #[test]
    fn minimal_invite_round_trips() {
        let invite = SpaceInvite {
            space_id: "ns1".to_string(),
            entitlement_id: "e1".to_string(),
            edge_capability: crate::domain::edge_reducer::EdgeCapability::Read,
            link_expires_at: None,
            engine: None,
            source_nodes: vec![InviteSource {
                node_id: "n1".to_string(),
                relay_url: None,
                direct_addresses: vec![],
            }],
        };
        let encoded = invite.to_string_repr();
        let decoded = SpaceInvite::from_string_repr(&encoded).unwrap();
        assert_eq!(decoded, invite);
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite String Format"
    #[test]
    fn round_trip_carries_the_link_deadline() {
        let invite = SpaceInvite {
            link_expires_at: Some("2026-11-11T14:30:00Z".to_string()),
            ..sample_invite()
        };
        let encoded = invite.to_string_repr();

        let json = serde_json::to_value(&invite).expect("invite serializes to JSON");
        assert_eq!(
            json.get("link_expires_at").and_then(|v| v.as_str()),
            Some("2026-11-11T14:30:00Z"),
            "the deadline travels under the link_expires_at key"
        );

        let decoded = SpaceInvite::from_string_repr(&encoded).unwrap();
        assert_eq!(
            decoded.link_expires_at.as_deref(),
            Some("2026-11-11T14:30:00Z")
        );
        assert_eq!(decoded, invite);
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite String Format"
    #[test]
    fn string_without_the_link_deadline_parses() {
        // A payload written before the field existed: no link_expires_at key.
        let legacy = br#"{"space_id":"ns1","entitlement_id":"ent-1","source_nodes":[],"edge_capability":"Read"}"#;
        let encoded = data_encoding::BASE32_NOPAD.encode(legacy);
        let invite_str = format!("kinhive1_{}", encoded.to_lowercase());

        let decoded = SpaceInvite::from_string_repr(&invite_str).unwrap();
        assert_eq!(decoded.link_expires_at, None);
        assert_eq!(decoded.space_id, "ns1");
        assert_eq!(decoded.entitlement_id, "ent-1");
    }

    /// Spec: specs/ticket-lifecycle.md § "Invite String Format"
    #[test]
    fn string_with_an_unknown_field_parses() {
        let with_extra = br#"{"space_id":"ns1","entitlement_id":"ent-1","source_nodes":[],"edge_capability":"Read","future_hint":"ignored"}"#;
        let encoded = data_encoding::BASE32_NOPAD.encode(with_extra);
        let invite_str = format!("kinhive1_{}", encoded.to_lowercase());

        let decoded = SpaceInvite::from_string_repr(&invite_str).unwrap();
        assert_eq!(decoded.space_id, "ns1");
        assert_eq!(decoded.link_expires_at, None);
    }
}
