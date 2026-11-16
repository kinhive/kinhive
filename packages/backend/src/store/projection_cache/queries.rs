//! Read surface over the projection caches.

use std::collections::BTreeSet;
use std::str::FromStr;

use anyhow::{Context, Result};
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::auth::AuthHook;
use crate::domain::peer_reducer::PeerAccessState;
use crate::store::entitlement_store::StoredEntitlement;
use crate::store::peer_grant_store::StoredPeerGrant;
use crate::store::ticket_store::SqliteTicketStore;
use crate::store::ticket_store::StoredIssuedTicket;
use crate::ticket_policy::TicketStatus;

use super::{
    PeerStateCacheRow, TicketStateCacheRow, TrustStateCacheRow, prefix_upper_bound,
    ticket_status_from_state,
};

impl SqliteTicketStore {
    /// Share ids marked removed: their `sync:` event stream recorded
    /// `AllSyncStopped`, which removal dual-writes and nothing else emits.
    /// Removal is terminal for a namespace id and sync streams are never
    /// compacted, so one recorded stop is a persistent removal marker.
    pub async fn removed_share_ids(&self) -> Result<BTreeSet<String>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT stream_id FROM events \
             WHERE stream_id LIKE 'sync:%' AND event_type = 'AllSyncStopped'",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut removed = BTreeSet::new();
        for row in rows {
            let stream_id = row?;
            if let Some(share_id) = stream_id.strip_prefix("sync:") {
                removed.insert(share_id.to_owned());
            }
        }
        Ok(removed)
    }

    pub async fn get_ticket_status(&self, ticket_id: &str) -> Result<Option<TicketStatus>> {
        let stream_id = format!("ticket:{ticket_id}");
        let row = self.load_ticket_state_cache(&stream_id).await?;
        Ok(row.map(|cached| ticket_status_from_state(&cached.state)))
    }

    pub async fn get_projected_issued_ticket(
        &self,
        ticket_id: &str,
    ) -> Result<Option<StoredIssuedTicket>> {
        self.materialize_issued_ticket_stream(&format!("ticket:{ticket_id}"))
            .await
    }

    pub async fn find_projected_issued_ticket_by_string(
        &self,
        ticket_str: &str,
    ) -> Result<Option<StoredIssuedTicket>> {
        Ok(self
            .list_projected_issued_tickets()
            .await?
            .into_iter()
            .find(|ticket| ticket.ticket == ticket_str))
    }

    /// Find the earliest future `expires_at` among pending/claimed entitlements.
    /// Deadlines already in the past are left to the fallback sweep. Returns
    /// `None` when no entitlement has a schedulable deadline.
    pub async fn next_entitlement_expiry(&self) -> Result<Option<chrono::DateTime<chrono::Utc>>> {
        let stream_ids = self.list_stream_ids("ticket:%").await?;
        let mut earliest: Option<chrono::DateTime<chrono::Utc>> = None;
        for stream_id in stream_ids {
            if let Some(projection) = self.materialize_ticket_projection(&stream_id).await? {
                for ent in &projection.entitlements {
                    if !matches!(ent.status, TicketStatus::Pending | TicketStatus::Claimed) {
                        continue;
                    }
                    if let Some(ref expires_at_str) = ent.expires_at
                        && let Ok(deadline) = chrono::DateTime::parse_from_rfc3339(expires_at_str)
                    {
                        let deadline_utc = deadline.with_timezone(&chrono::Utc);
                        // A spent redemption deadline is not actionable: waking on
                        // it busy-spins the enforcement loop against a deadline the
                        // sweep cannot clear.
                        if deadline_utc <= chrono::Utc::now() {
                            continue;
                        }
                        if earliest.is_none_or(|e| deadline_utc < e) {
                            earliest = Some(deadline_utc);
                        }
                    }
                }
            }
        }
        Ok(earliest)
    }

    pub async fn list_projected_issued_tickets(&self) -> Result<Vec<StoredIssuedTicket>> {
        let stream_ids = self.list_stream_ids("ticket:%").await?;
        let mut tickets = Vec::new();
        for stream_id in stream_ids {
            if let Some(ticket) = self.materialize_issued_ticket_stream(&stream_id).await? {
                tickets.push(ticket);
            }
        }

        tickets.sort_by(|left, right| {
            right
                .created_at
                .cmp(&left.created_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(tickets)
    }

    /// List all entitlements for a given space, across all tickets for that space.
    /// Uses the projection cache (event-sourced read model).
    pub async fn projected_entitlements_for_space(
        &self,
        space_id: &str,
    ) -> Result<Vec<StoredEntitlement>> {
        let stream_ids = self.list_stream_ids("ticket:%").await?;
        let mut entitlements = Vec::new();
        for stream_id in stream_ids {
            if let Some(projection) = self.materialize_ticket_projection(&stream_id).await?
                && projection.ticket.share_id == space_id
            {
                entitlements.extend(projection.entitlements);
            }
        }
        entitlements.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(entitlements)
    }

    pub async fn projected_entitlements_for_ticket(
        &self,
        ticket_id: &str,
    ) -> Result<Vec<StoredEntitlement>> {
        let stream_id = format!("ticket:{ticket_id}");
        Ok(self
            .materialize_ticket_projection(&stream_id)
            .await?
            .map(|projection| projection.entitlements)
            .unwrap_or_default())
    }

    pub async fn projected_entitlement_by_id(
        &self,
        entitlement_id: &str,
    ) -> Result<Option<StoredEntitlement>> {
        let stream_ids = self.list_stream_ids("ticket:%").await?;
        for stream_id in stream_ids {
            if let Some(projection) = self.materialize_ticket_projection(&stream_id).await?
                && let Some(entitlement) = projection
                    .entitlements
                    .into_iter()
                    .find(|entitlement| entitlement.entitlement_id == entitlement_id)
            {
                return Ok(Some(entitlement));
            }
        }
        Ok(None)
    }

    /// Consumer peer ids bound to an issued ticket (`ConsumerBound` events).
    pub async fn projected_consumer_bindings(&self, ticket_id: &str) -> Result<BTreeSet<String>> {
        let stream_id = format!("ticket:{ticket_id}");
        Ok(self
            .materialize_ticket_projection(&stream_id)
            .await?
            .map(|projection| projection.consumer_bindings)
            .unwrap_or_default())
    }

    pub async fn projected_consumer_count(&self, ticket_id: &str) -> Result<u64> {
        Ok(self.projected_consumer_bindings(ticket_id).await?.len() as u64)
    }

    pub async fn projected_consumer_binding_exists(
        &self,
        ticket_id: &str,
        consumer_peer_id: &str,
    ) -> Result<bool> {
        let stream_id = format!("ticket:{ticket_id}");
        Ok(self
            .materialize_ticket_projection(&stream_id)
            .await?
            .map(|projection| projection.consumer_bindings.contains(consumer_peer_id))
            .unwrap_or(false))
    }

    pub async fn projected_peer_grants_for_node(
        &self,
        node_id: &str,
    ) -> Result<Vec<StoredPeerGrant>> {
        self.note_grant_projection();
        let stream_id = format!("peer:{node_id}");
        Ok(self
            .materialize_peer_grants_for_stream(&stream_id)
            .await?
            .unwrap_or_default())
    }

    pub async fn projected_peer_grants_for_share(
        &self,
        share_id: &str,
    ) -> Result<Vec<StoredPeerGrant>> {
        let stream_ids = self.list_stream_ids("peer:%").await?;
        let mut grants = Vec::new();
        for stream_id in stream_ids {
            if let Some(node_grants) = self.materialize_peer_grants_for_stream(&stream_id).await? {
                grants.extend(
                    node_grants
                        .into_iter()
                        .filter(|grant| grant.share_id == share_id),
                );
            }
        }
        grants.sort_by(|left, right| {
            left.node_id
                .cmp(&right.node_id)
                .then_with(|| left.share_id.cmp(&right.share_id))
        });
        Ok(grants)
    }

    pub async fn projected_peer_grants_by_entitlement_ids(
        &self,
        entitlement_ids: &[String],
    ) -> Result<Vec<StoredPeerGrant>> {
        if entitlement_ids.is_empty() {
            return Ok(Vec::new());
        }

        let entitlement_ids: BTreeSet<&str> = entitlement_ids.iter().map(String::as_str).collect();
        let stream_ids = self.list_stream_ids("peer:%").await?;
        let mut grants = Vec::new();
        for stream_id in stream_ids {
            if let Some(node_grants) = self.materialize_peer_grants_for_stream(&stream_id).await? {
                grants.extend(node_grants.into_iter().filter(|grant| {
                    grant
                        .granted_via_entitlement_id
                        .as_deref()
                        .is_some_and(|entitlement_id| entitlement_ids.contains(entitlement_id))
                }));
            }
        }
        Ok(grants)
    }

    pub async fn projected_active_peer_grant_for_node_share(
        &self,
        node_id: &str,
        share_id: &str,
    ) -> Result<Option<StoredPeerGrant>> {
        Ok(self
            .projected_peer_grants_for_node(node_id)
            .await?
            .into_iter()
            .find(|grant| grant.share_id == share_id))
    }

    pub async fn projected_share_has_active_peer_grant(
        &self,
        share_id: &str,
        node_id: &str,
    ) -> Result<bool> {
        Ok(self
            .projected_active_peer_grant_for_node_share(node_id, share_id)
            .await?
            .is_some())
    }

    pub async fn load_ticket_state_cache(
        &self,
        stream_id: &str,
    ) -> Result<Option<TicketStateCacheRow>> {
        let conn = self.connection().await;
        let cached: Option<(String, String, i64, String)> = conn
            .query_row(
                "SELECT stream_id, state_json, last_sequence, updated_at FROM ticket_state_cache WHERE stream_id = ?1",
                params![stream_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;

        cached
            .map(|(stream_id, state_json, last_sequence, updated_at)| {
                let state = serde_json::from_str(&state_json)
                    .with_context(|| format!("failed to decode ticket cache for {stream_id}"))?;
                Ok(TicketStateCacheRow {
                    stream_id,
                    state,
                    state_json,
                    last_sequence,
                    updated_at,
                })
            })
            .transpose()
    }

    pub async fn load_peer_state_cache(
        &self,
        stream_id: &str,
    ) -> Result<Option<PeerStateCacheRow>> {
        let conn = self.connection().await;
        let cached: Option<(String, String, i64, String)> = conn
            .query_row(
                "SELECT stream_id, state_json, last_sequence, updated_at FROM peer_state_cache WHERE stream_id = ?1",
                params![stream_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?;

        cached
            .map(|(stream_id, state_json, last_sequence, updated_at)| {
                let state = serde_json::from_str(&state_json)
                    .with_context(|| format!("failed to decode peer cache for {stream_id}"))?;
                Ok(PeerStateCacheRow {
                    stream_id,
                    state,
                    state_json,
                    last_sequence,
                    updated_at,
                })
            })
            .transpose()
    }

    pub async fn load_peer_access_state(&self, node_id: &str) -> Result<Option<PeerAccessState>> {
        let stream_id = format!("peer:{node_id}");
        Ok(self
            .load_peer_state_cache(&stream_id)
            .await?
            .map(|cached| cached.state))
    }

    pub async fn rebuild_auth_whitelist_from_peer_state_cache(
        &self,
        auth: &AuthHook,
    ) -> Result<usize> {
        let peer_states = self.list_peer_state_cache_rows().await?;
        let mut restored = 0;
        for cached in peer_states {
            if !cached.state.whitelisted {
                continue;
            }

            let Some(node_id) = cached.stream_id.strip_prefix("peer:") else {
                continue;
            };
            let endpoint_id = iroh::EndpointId::from_str(node_id).with_context(|| {
                format!("invalid peer stream id in cache: {}", cached.stream_id)
            })?;
            if !auth.is_allowed(&endpoint_id) {
                auth.allow(endpoint_id);
                restored += 1;
            }
        }
        Ok(restored)
    }

    pub async fn list_projected_peers_with_grants(&self) -> Result<Vec<String>> {
        let mut peers = Vec::new();
        for cached in self.list_peer_state_cache_rows().await? {
            if cached.state.active_grants == 0 {
                continue;
            }

            let Some(node_id) = cached.stream_id.strip_prefix("peer:") else {
                continue;
            };
            peers.push(node_id.to_owned());
        }
        Ok(peers)
    }

    /// Load trust state for a specific (granter, grantee) pair from the cache.
    pub async fn load_trust_state_cache(
        &self,
        stream_id: &str,
    ) -> Result<Option<TrustStateCacheRow>> {
        let conn = self.connection().await;
        let row = conn
            .query_row(
                "SELECT stream_id, state_json, last_sequence, updated_at \
                 FROM trust_state_cache WHERE stream_id = ?1",
                params![stream_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;

        match row {
            Some((sid, state_json, last_sequence, updated_at)) => {
                let state = serde_json::from_str(&state_json)
                    .with_context(|| format!("failed to decode trust cache for {sid}"))?;
                Ok(Some(TrustStateCacheRow {
                    stream_id: sid,
                    state,
                    state_json,
                    last_sequence,
                    updated_at,
                }))
            }
            None => Ok(None),
        }
    }

    /// List all trust state cache rows (for discovery queries).
    pub async fn list_all_trust_state_cache_rows(&self) -> Result<Vec<TrustStateCacheRow>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT stream_id, state_json, last_sequence, updated_at FROM trust_state_cache",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut result = Vec::new();
        for (stream_id, state_json, last_sequence, updated_at) in rows {
            let state: crate::domain::trust_reducer::TrustState = serde_json::from_str(&state_json)
                .with_context(|| format!("failed to decode trust cache for {stream_id}"))?;
            result.push(TrustStateCacheRow {
                stream_id,
                state,
                state_json,
                last_sequence,
                updated_at,
            });
        }
        Ok(result)
    }

    /// grant has been issued.
    pub async fn trust_caps_for_space(
        &self,
        granter_node_id: &str,
        grantee_node_id: &str,
        space_id: &str,
    ) -> Result<Option<crate::domain::trust_reducer::TrustCaps>> {
        let stream_id = format!("trust:{granter_node_id}:{grantee_node_id}");
        let cached = self.load_trust_state_cache(&stream_id).await?;
        let state = match cached {
            Some(row) => row.state,
            None => return Ok(None),
        };
        Ok(state
            .grants
            .get(space_id)
            .map(|grant| grant.capabilities.clone()))
    }

    /// Check if `grantee_node_id` can discover `granter_node_id` on a specific space.
    ///
    /// Returns `true` only when the granter has issued a trust grant with
    /// `can_discover: true` for the grantee on the given space.
    pub async fn is_discoverable_by(
        &self,
        granter_node_id: &str,
        grantee_node_id: &str,
        space_id: &str,
    ) -> Result<bool> {
        Ok(self
            .trust_caps_for_space(granter_node_id, grantee_node_id, space_id)
            .await?
            .is_some_and(|caps| caps.can_discover))
    }

    /// List all per-space trust grants where a specific node is the granter.
    ///
    /// Scans `trust_state_cache` for rows whose stream_id matches
    /// `trust:{granter_node_id}:*`. Returns `(grantee_node_id, TrustState)` pairs.
    pub async fn list_trust_grants_from(
        &self,
        granter_node_id: &str,
    ) -> Result<Vec<(String, crate::domain::trust_reducer::TrustState)>> {
        let prefix = format!("trust:{granter_node_id}:");
        let upper = prefix_upper_bound(&prefix);
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT stream_id, state_json FROM trust_state_cache \
             WHERE stream_id >= ?1 AND stream_id < ?2",
        )?;
        let rows = stmt
            .query_map(params![prefix, upper], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut results = Vec::new();
        for (stream_id, state_json) in rows {
            // stream_id = "trust:{granter}:{grantee}" — extract grantee
            let grantee_node_id = stream_id
                .strip_prefix(&prefix)
                .unwrap_or_default()
                .to_owned();
            let state: crate::domain::trust_reducer::TrustState = serde_json::from_str(&state_json)
                .with_context(|| format!("failed to decode trust cache for {stream_id}"))?;
            if !state.grants.is_empty() || state.include_in_new_spaces {
                results.push((grantee_node_id, state));
            }
        }
        Ok(results)
    }

    async fn list_peer_state_cache_rows(&self) -> Result<Vec<PeerStateCacheRow>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT stream_id, state_json, last_sequence, updated_at FROM peer_state_cache ORDER BY stream_id ASC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        rows.into_iter()
            .map(|(stream_id, state_json, last_sequence, updated_at)| {
                let state = serde_json::from_str(&state_json)
                    .with_context(|| format!("failed to decode peer cache for {stream_id}"))?;
                Ok(PeerStateCacheRow {
                    stream_id,
                    state,
                    state_json,
                    last_sequence,
                    updated_at,
                })
            })
            .collect()
    }
}
