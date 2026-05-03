//! Peer grant store: persistent, mutable access control for known peers.
//!
//! Each grant records `(node_id, share_id) → capability` in SQLite, replacing
//! the former JSON-based `PermissionStore`.  Grants are created when a peer
//! successfully joins via an entitlement and can be modified independently of
//! the original ticket/entitlement lifecycle.

use anyhow::Result;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::ticket_store::SqliteTicketStore;

// ── Types ────────────────────────────────────────────────────────────────────

/// App-layer capability for a peer on a specific share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum GrantCapability {
    Read,
    Write,
}

/// A stored peer grant row.
#[derive(Debug, Clone, Serialize)]
pub struct StoredPeerGrant {
    pub node_id: String,
    pub share_id: String,
    pub capability: GrantCapability,
    pub granted_via_entitlement_id: Option<String>,
    pub granted_at: String,
    pub updated_at: String,
}

fn capability_to_str(cap: GrantCapability) -> &'static str {
    match cap {
        GrantCapability::Read => "read",
        GrantCapability::Write => "write",
    }
}

fn str_to_capability(s: &str) -> GrantCapability {
    match s {
        "write" => GrantCapability::Write,
        _ => GrantCapability::Read,
    }
}

fn row_to_grant(row: &rusqlite::Row) -> rusqlite::Result<StoredPeerGrant> {
    let cap_str: String = row.get("capability")?;
    Ok(StoredPeerGrant {
        node_id: row.get("node_id")?,
        share_id: row.get("share_id")?,
        capability: str_to_capability(&cap_str),
        granted_via_entitlement_id: row.get("granted_via_entitlement_id")?,
        granted_at: row.get("granted_at")?,
        updated_at: row.get("updated_at")?,
    })
}

// ── Store implementation (extends SqliteTicketStore) ──────────────────────────

impl SqliteTicketStore {
    /// Upsert a peer grant.  If a grant already exists for (node_id, share_id),
    /// the capability and updated_at are overwritten.
    pub async fn upsert_peer_grant(
        &self,
        node_id: &str,
        share_id: &str,
        capability: GrantCapability,
        entitlement_id: Option<&str>,
    ) -> Result<StoredPeerGrant> {
        let now = chrono::Utc::now().to_rfc3339();
        let cap_str = capability_to_str(capability);
        let conn = self.connection().await;
        conn.execute(
            "INSERT INTO peer_grants (node_id, share_id, capability, granted_via_entitlement_id, granted_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(node_id, share_id) DO UPDATE SET
                 capability = excluded.capability,
                 updated_at = excluded.updated_at",
            params![node_id, share_id, cap_str, entitlement_id, now],
        )?;
        Ok(StoredPeerGrant {
            node_id: node_id.to_owned(),
            share_id: share_id.to_owned(),
            capability,
            granted_via_entitlement_id: entitlement_id.map(|s| s.to_owned()),
            granted_at: now.clone(),
            updated_at: now,
        })
    }

    /// List all grants for a specific peer.
    pub async fn list_grants_for_node(&self, node_id: &str) -> Result<Vec<StoredPeerGrant>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT node_id, share_id, capability, granted_via_entitlement_id, granted_at, updated_at
             FROM peer_grants WHERE node_id = ?1 ORDER BY granted_at",
        )?;
        let grants = stmt
            .query_map(params![node_id], row_to_grant)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(grants)
    }

    /// List all grants for a specific share.
    pub async fn list_grants_for_share(&self, share_id: &str) -> Result<Vec<StoredPeerGrant>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT node_id, share_id, capability, granted_via_entitlement_id, granted_at, updated_at
             FROM peer_grants WHERE share_id = ?1 ORDER BY granted_at",
        )?;
        let grants = stmt
            .query_map(params![share_id], row_to_grant)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(grants)
    }

    /// Return a snapshot of all peer grants grouped by node_id.
    pub async fn all_peer_grants(
        &self,
    ) -> Result<std::collections::HashMap<String, Vec<StoredPeerGrant>>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT node_id, share_id, capability, granted_via_entitlement_id, granted_at, updated_at
             FROM peer_grants ORDER BY node_id, granted_at",
        )?;
        let rows = stmt
            .query_map([], row_to_grant)?
            .collect::<Result<Vec<_>, _>>()?;
        let mut map: std::collections::HashMap<String, Vec<StoredPeerGrant>> =
            std::collections::HashMap::new();
        for grant in rows {
            map.entry(grant.node_id.clone()).or_default().push(grant);
        }
        Ok(map)
    }

    /// Update the capability of an existing grant.  Returns the updated grant
    /// or `None` if no grant exists for (node_id, share_id).
    pub async fn update_grant_capability(
        &self,
        node_id: &str,
        share_id: &str,
        capability: GrantCapability,
    ) -> Result<Option<StoredPeerGrant>> {
        let now = chrono::Utc::now().to_rfc3339();
        let cap_str = capability_to_str(capability);
        let conn = self.connection().await;
        let updated = conn.execute(
            "UPDATE peer_grants SET capability = ?1, updated_at = ?2
             WHERE node_id = ?3 AND share_id = ?4",
            params![cap_str, now, node_id, share_id],
        )?;
        if updated == 0 {
            return Ok(None);
        }
        let mut stmt = conn.prepare(
            "SELECT node_id, share_id, capability, granted_via_entitlement_id, granted_at, updated_at
             FROM peer_grants WHERE node_id = ?1 AND share_id = ?2",
        )?;
        let grant = stmt.query_row(params![node_id, share_id], row_to_grant)?;
        Ok(Some(grant))
    }

    /// Revoke all grants for a specific peer.  Returns the number of grants removed.
    pub async fn revoke_peer_grants(&self, node_id: &str) -> Result<usize> {
        let conn = self.connection().await;
        let removed = conn.execute(
            "DELETE FROM peer_grants WHERE node_id = ?1",
            params![node_id],
        )?;
        Ok(removed)
    }

    /// Revoke a single grant for (node_id, share_id).  Returns true if a grant was removed.
    pub async fn revoke_peer_share_grant(&self, node_id: &str, share_id: &str) -> Result<bool> {
        let conn = self.connection().await;
        let removed = conn.execute(
            "DELETE FROM peer_grants WHERE node_id = ?1 AND share_id = ?2",
            params![node_id, share_id],
        )?;
        Ok(removed > 0)
    }

    /// Check if a peer has at least the required capability for a share.
    pub async fn check_grant(
        &self,
        node_id: &str,
        share_id: &str,
        required: GrantCapability,
    ) -> Result<bool> {
        let conn = self.connection().await;
        let cap_str: Option<String> = conn
            .query_row(
                "SELECT capability FROM peer_grants WHERE node_id = ?1 AND share_id = ?2",
                params![node_id, share_id],
                |row| row.get(0),
            )
            .optional()?;
        match cap_str {
            None => Ok(false),
            Some(ref s) => {
                let cap = str_to_capability(s);
                Ok(match (required, cap) {
                    (GrantCapability::Read, _) => true,
                    (GrantCapability::Write, GrantCapability::Write) => true,
                    (GrantCapability::Write, GrantCapability::Read) => false,
                })
            }
        }
    }

    /// Find all grants that were issued via any of the given entitlement IDs.
    pub async fn list_grants_by_entitlement_ids(
        &self,
        entitlement_ids: &[String],
    ) -> Result<Vec<StoredPeerGrant>> {
        if entitlement_ids.is_empty() {
            return Ok(vec![]);
        }
        let conn = self.connection().await;
        let placeholders: String = entitlement_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT node_id, share_id, capability, granted_via_entitlement_id, granted_at, updated_at
             FROM peer_grants WHERE granted_via_entitlement_id IN ({placeholders})"
        );
        let mut stmt = conn.prepare(&sql)?;
        let params: Vec<&dyn rusqlite::types::ToSql> = entitlement_ids
            .iter()
            .map(|s| s as &dyn rusqlite::types::ToSql)
            .collect();
        let grants = stmt
            .query_map(params.as_slice(), row_to_grant)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(grants)
    }
}
