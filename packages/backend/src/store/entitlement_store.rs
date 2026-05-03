use anyhow::{Result, anyhow};
use rusqlite::{OptionalExtension, params};

use crate::ticket_policy::{TicketStatus, status_to_str, str_to_status};
use crate::ticket_store::SqliteTicketStore;

// ── SQL constants ────────────────────────────────────────────────────────────

const SQL_ENTITLEMENT_BY_ID: &str = "SELECT entitlement_id, issued_ticket_id, grantee_node_id, status, max_uses, \
     use_count, expires_at, created_at, cedar_policy \
     FROM entitlements WHERE entitlement_id = ?1";

const SQL_ENTITLEMENTS_FOR_TICKET: &str = "SELECT entitlement_id, issued_ticket_id, grantee_node_id, status, max_uses, \
     use_count, expires_at, created_at, cedar_policy \
     FROM entitlements WHERE issued_ticket_id = ?1 ORDER BY created_at ASC";

// ── Stored record type ───────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct StoredEntitlement {
    pub entitlement_id: String,
    pub issued_ticket_id: String,
    pub grantee_node_id: Option<String>,
    pub status: TicketStatus,
    pub max_uses: u64,
    pub use_count: u64,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub cedar_policy: Option<String>,
}

// ── Entitlement operations (on SqliteTicketStore) ────────────────────────────
//
// Entitlements share the same SQLite database and migration pipeline as tickets.
// We extend the existing SqliteTicketStore rather than creating a separate store.

impl SqliteTicketStore {
    pub async fn insert_entitlement(&self, ent: &StoredEntitlement) -> Result<()> {
        let conn = self.connection().await;
        conn.execute(
            "INSERT INTO entitlements (
                entitlement_id, issued_ticket_id, grantee_node_id, status,
                max_uses, use_count, expires_at, created_at, cedar_policy
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                ent.entitlement_id,
                ent.issued_ticket_id,
                ent.grantee_node_id,
                status_to_str(&ent.status),
                ent.max_uses as i64,
                ent.use_count as i64,
                ent.expires_at,
                ent.created_at,
                ent.cedar_policy,
            ],
        )?;
        Ok(())
    }

    pub async fn get_entitlement_by_id(&self, id: &str) -> Result<Option<StoredEntitlement>> {
        let conn = self.connection().await;
        let result = conn
            .query_row(SQL_ENTITLEMENT_BY_ID, params![id], row_to_entitlement)
            .optional()?;
        Ok(result)
    }

    pub async fn list_entitlements_for_ticket(
        &self,
        ticket_id: &str,
    ) -> Result<Vec<StoredEntitlement>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(SQL_ENTITLEMENTS_FOR_TICKET)?;
        let rows = stmt
            .query_map(params![ticket_id], row_to_entitlement)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Atomically claim an entitlement for a given node.
    ///
    /// - If `grantee_node_id` is NULL, binds it to `node_id` on first claim.
    /// - If already bound to `node_id`, allows re-claim (idempotent up to `max_uses`).
    /// - If bound to a different node, returns an error.
    /// - Increments `use_count` and transitions to `claimed` when cap reached.
    pub async fn claim_entitlement(
        &self,
        entitlement_id: &str,
        node_id: &str,
    ) -> Result<StoredEntitlement> {
        let conn = self.connection().await;

        // Fetch current state inside the lock to guarantee atomicity.
        let ent: StoredEntitlement = conn
            .query_row(
                SQL_ENTITLEMENT_BY_ID,
                params![entitlement_id],
                row_to_entitlement,
            )
            .optional()?
            .ok_or_else(|| anyhow!("entitlement not found"))?;

        // Status gate
        match ent.status {
            TicketStatus::Revoked => return Err(anyhow!("entitlement revoked")),
            TicketStatus::Expired => return Err(anyhow!("entitlement expired")),
            TicketStatus::Claimed => {
                // Allow re-claim only if the same grantee
                if ent.grantee_node_id.as_deref() != Some(node_id) {
                    return Err(anyhow!("entitlement already claimed by another node"));
                }
                // Already fully claimed by this node — return as-is (idempotent)
                return Ok(ent);
            }
            TicketStatus::Pending => {}
            #[allow(unreachable_patterns)]
            _ => return Err(anyhow!("unknown entitlement status")),
        }

        // Expiry check
        if let Some(ref exp) = ent.expires_at {
            let now = chrono::Utc::now().to_rfc3339();
            if now >= *exp {
                conn.execute(
                    "UPDATE entitlements SET status = 'expired' WHERE entitlement_id = ?1",
                    params![entitlement_id],
                )?;
                return Err(anyhow!("entitlement expired"));
            }
        }

        // Grantee binding check
        if let Some(ref bound) = ent.grantee_node_id
            && bound != node_id
        {
            return Err(anyhow!("entitlement bound to a different node"));
        }

        // Use count check
        if ent.use_count >= ent.max_uses {
            return Err(anyhow!("entitlement usage limit reached"));
        }

        // Perform the atomic claim: bind grantee + increment use_count
        let new_count = ent.use_count + 1;
        let new_status = if new_count >= ent.max_uses {
            "claimed"
        } else {
            "pending"
        };

        conn.execute(
            "UPDATE entitlements SET grantee_node_id = ?1, use_count = ?2, status = ?3
             WHERE entitlement_id = ?4",
            params![node_id, new_count as i64, new_status, entitlement_id],
        )?;

        // Return the updated record
        let updated = conn
            .query_row(
                SQL_ENTITLEMENT_BY_ID,
                params![entitlement_id],
                row_to_entitlement,
            )
            .optional()?
            .ok_or_else(|| anyhow!("entitlement disappeared after update"))?;

        Ok(updated)
    }

    pub async fn revoke_entitlement(&self, entitlement_id: &str) -> Result<()> {
        let conn = self.connection().await;
        let affected = conn.execute(
            "UPDATE entitlements SET status = 'revoked' WHERE entitlement_id = ?1",
            params![entitlement_id],
        )?;
        if affected == 0 {
            return Err(anyhow!("entitlement not found"));
        }
        Ok(())
    }

    pub async fn revoke_all_entitlements_for_ticket(&self, ticket_id: &str) -> Result<u64> {
        let conn = self.connection().await;
        let affected = conn.execute(
            "UPDATE entitlements SET status = 'revoked'
             WHERE issued_ticket_id = ?1 AND status = 'pending'",
            params![ticket_id],
        )?;
        Ok(affected as u64)
    }

    pub async fn expire_due_entitlements(&self) -> Result<u64> {
        let conn = self.connection().await;
        let now = chrono::Utc::now().to_rfc3339();
        let affected = conn.execute(
            "UPDATE entitlements SET status = 'expired'
             WHERE status = 'pending' AND expires_at IS NOT NULL AND expires_at <= ?1",
            params![now],
        )?;
        Ok(affected as u64)
    }

    /// Expire due entitlements and return the IDs of those that were expired.
    /// Also expires entitlements with status `claimed` (not just `pending`),
    /// so that active grants linked to claimed entitlements are also caught.
    pub async fn expire_due_entitlements_returning_ids(&self) -> Result<Vec<String>> {
        let conn = self.connection().await;
        let now = chrono::Utc::now().to_rfc3339();
        let mut stmt = conn.prepare(
            "SELECT entitlement_id FROM entitlements
             WHERE status IN ('pending', 'claimed')
               AND expires_at IS NOT NULL AND expires_at <= ?1",
        )?;
        let ids: Vec<String> = stmt
            .query_map(params![now], |row| row.get(0))?
            .filter_map(|r| r.ok())
            .collect();
        if !ids.is_empty() {
            conn.execute(
                "UPDATE entitlements SET status = 'expired'
                 WHERE status IN ('pending', 'claimed')
                   AND expires_at IS NOT NULL AND expires_at <= ?1",
                params![now],
            )?;
        }
        Ok(ids)
    }
}

// ── Row mapping ──────────────────────────────────────────────────────────────

fn row_to_entitlement(row: &rusqlite::Row) -> rusqlite::Result<StoredEntitlement> {
    let status_str: String = row.get(3)?;
    Ok(StoredEntitlement {
        entitlement_id: row.get(0)?,
        issued_ticket_id: row.get(1)?,
        grantee_node_id: row.get(2)?,
        status: str_to_status(&status_str),
        max_uses: row.get::<_, i64>(4)? as u64,
        use_count: row.get::<_, i64>(5)? as u64,
        expires_at: row.get(6)?,
        created_at: row.get(7)?,
        cedar_policy: row.get(8)?,
    })
}
