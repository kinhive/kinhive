use anyhow::{Context, Result, anyhow};
use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use crate::auth::AuthHook;
use crate::domain::peer_reducer::{PeerAccessReducer, PeerAccessState, PeerEvent};
use crate::domain::reducer::DomainReducer;
use crate::domain::ticket_policy::TicketConstraint;
use crate::domain::ticket_reducer::{TicketEvent, TicketReducer, TicketState};
use crate::domain::trust_reducer::{TrustEvent, TrustReducer, TrustState};
use crate::store::entitlement_store::StoredEntitlement;
use crate::store::event_store::{Snapshot, StoredEvent};
use crate::store::peer_grant_store::{GrantCapability, StoredPeerGrant};
use crate::store::ticket_store::{SqliteTicketStore, StoredIssuedTicket};
use crate::ticket_policy::{TicketPolicyEngine, TicketStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketStateCacheRow {
    pub stream_id: String,
    pub state: TicketState,
    pub state_json: String,
    pub last_sequence: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerStateCacheRow {
    pub stream_id: String,
    pub state: PeerAccessState,
    pub state_json: String,
    pub last_sequence: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustStateCacheRow {
    pub stream_id: String,
    pub state: TrustState,
    pub state_json: String,
    pub last_sequence: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectionRebuildStats {
    pub ticket_streams: usize,
    pub peer_streams: usize,
    pub trust_streams: usize,
}

impl SqliteTicketStore {
    pub async fn rebuild_projection_caches(&self) -> Result<ProjectionRebuildStats> {
        let ticket_streams = self.rebuild_ticket_state_cache().await?;
        let peer_streams = self.rebuild_peer_state_cache().await?;
        let trust_streams = self.rebuild_trust_state_cache().await?;
        Ok(ProjectionRebuildStats {
            ticket_streams,
            peer_streams,
            trust_streams,
        })
    }

    pub async fn rebuild_ticket_state_cache(&self) -> Result<usize> {
        let stream_ids = self.list_stream_ids("ticket:%").await?;
        let mut rebuilt = 0;
        for stream_id in stream_ids {
            if self.project_ticket_stream(&stream_id).await? {
                rebuilt += 1;
            }
        }
        Ok(rebuilt)
    }

    pub async fn rebuild_peer_state_cache(&self) -> Result<usize> {
        let stream_ids = self.list_stream_ids("peer:%").await?;
        let mut rebuilt = 0;
        for stream_id in stream_ids {
            if self.project_peer_stream(&stream_id).await? {
                rebuilt += 1;
            }
        }
        Ok(rebuilt)
    }

    pub async fn rebuild_trust_state_cache(&self) -> Result<usize> {
        let stream_ids = self.list_stream_ids("trust:%").await?;
        let mut rebuilt = 0;
        for stream_id in stream_ids {
            if self.project_trust_stream(&stream_id).await? {
                rebuilt += 1;
            }
        }
        Ok(rebuilt)
    }

    pub async fn refresh_projection_caches_for_events(&self, events: &[StoredEvent]) -> Result<()> {
        let stream_ids: BTreeSet<String> =
            events.iter().map(|event| event.stream_id.clone()).collect();
        for stream_id in stream_ids {
            if stream_id.starts_with("ticket:") {
                self.project_ticket_stream(&stream_id).await?;
            } else if stream_id.starts_with("peer:") {
                self.project_peer_stream(&stream_id).await?;
            } else if stream_id.starts_with("trust:") {
                self.project_trust_stream(&stream_id).await?;
            }
        }
        Ok(())
    }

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

    async fn project_ticket_stream(&self, stream_id: &str) -> Result<bool> {
        let Some((state, last_sequence)) = self.replay_ticket_stream(stream_id).await? else {
            return Ok(false);
        };

        let state_json = serde_json::to_string(&state)
            .with_context(|| format!("failed to encode ticket state for {stream_id}"))?;
        self.upsert_ticket_state_cache(stream_id, &state_json, last_sequence)
            .await?;

        if last_sequence > self.snapshot_threshold {
            self.save_snapshot(&Snapshot {
                stream_id: stream_id.to_owned(),
                state: state_json,
                last_sequence,
                created_at: String::new(),
            })
            .await?;
        }

        Ok(true)
    }

    async fn project_peer_stream(&self, stream_id: &str) -> Result<bool> {
        let Some((state, last_sequence)) = self.replay_peer_stream(stream_id).await? else {
            return Ok(false);
        };

        let state_json = serde_json::to_string(&state)
            .with_context(|| format!("failed to encode peer state for {stream_id}"))?;
        self.upsert_peer_state_cache(stream_id, &state_json, last_sequence)
            .await?;

        if last_sequence > self.snapshot_threshold {
            self.save_snapshot(&Snapshot {
                stream_id: stream_id.to_owned(),
                state: state_json,
                last_sequence,
                created_at: String::new(),
            })
            .await?;
        }

        Ok(true)
    }

    async fn replay_ticket_stream(&self, stream_id: &str) -> Result<Option<(TicketState, i64)>> {
        let snapshot = self.load_typed_snapshot::<TicketState>(stream_id).await?;
        let after_sequence = snapshot.as_ref().map(|(_, last_sequence)| *last_sequence);
        let events = self.load_stream(stream_id, after_sequence).await?;

        match snapshot {
            Some((mut state, mut last_sequence)) => {
                for stored in events {
                    let event = decode_ticket_event(&stored)?;
                    let (new_state, _) =
                        TicketReducer::reduce(&state, &event).map_err(|err| anyhow!(err))?;
                    state = new_state;
                    last_sequence = stored.sequence;
                }
                Ok(Some((state, last_sequence)))
            }
            None => {
                let (first, rest) = match events.split_first() {
                    Some(parts) => parts,
                    None => return Ok(None),
                };

                let first_event = decode_ticket_event(first)?;
                let mut state = bootstrap_ticket_state(&first_event).ok_or_else(|| {
                    anyhow!("ticket stream {stream_id} does not start with TicketIssued")
                })?;
                let mut last_sequence = first.sequence;

                for stored in rest {
                    let event = decode_ticket_event(stored)?;
                    let (new_state, _) =
                        TicketReducer::reduce(&state, &event).map_err(|err| anyhow!(err))?;
                    state = new_state;
                    last_sequence = stored.sequence;
                }

                Ok(Some((state, last_sequence)))
            }
        }
    }

    async fn materialize_ticket_projection(
        &self,
        stream_id: &str,
    ) -> Result<Option<TicketProjection>> {
        let events = self.load_stream(stream_id, None).await?;
        if events.is_empty() {
            return Ok(None);
        }

        let mut ticket: Option<StoredIssuedTicket> = None;
        let mut issued_constraints = Vec::new();
        let mut entitlements: BTreeMap<String, StoredEntitlement> = BTreeMap::new();
        let mut consumer_bindings = BTreeSet::new();

        for stored in &events {
            let event = decode_ticket_event(stored)?;
            match event {
                TicketEvent::Issued {
                    ticket_id,
                    share_id,
                    mode,
                    ticket: ticket_string,
                    created_at,
                    expires_at,
                    constraints,
                    cedar_policy,
                    ..
                } => {
                    issued_constraints = constraints.clone();
                    ticket = Some(StoredIssuedTicket {
                        id: ticket_id,
                        share_id,
                        mode,
                        ticket: ticket_string,
                        status: TicketStatus::Pending,
                        created_at,
                        expires_at,
                        use_count: 0,
                        constraints,
                        cedar_policy,
                    });
                }
                TicketEvent::EntitlementCreated {
                    entitlement_id,
                    max_uses,
                } => {
                    let Some(ticket_ref) = ticket.as_ref() else {
                        continue;
                    };
                    let created_ts = chrono::DateTime::parse_from_rfc3339(&ticket_ref.created_at)
                        .map(|dt| dt.timestamp())
                        .unwrap_or(0);
                    let cedar_policy =
                        Some(TicketPolicyEngine::generate_entitlement_permit_policy(
                            &entitlement_id,
                            &ticket_ref.share_id,
                            &issued_constraints,
                            created_ts,
                        ));
                    entitlements.insert(
                        entitlement_id.clone(),
                        StoredEntitlement {
                            entitlement_id,
                            issued_ticket_id: ticket_ref.id.clone(),
                            grantee_node_id: None,
                            status: TicketStatus::Pending,
                            max_uses,
                            use_count: 0,
                            expires_at: ticket_ref.expires_at.clone(),
                            created_at: ticket_ref.created_at.clone(),
                            cedar_policy,
                            expiry_cascade_done: false,
                        },
                    );
                }
                TicketEvent::EntitlementClaimed {
                    entitlement_id,
                    claimer_node_id,
                } => {
                    if let Some(entitlement) = entitlements.get_mut(&entitlement_id)
                        && entitlement.grantee_node_id.is_none()
                    {
                        entitlement.grantee_node_id = Some(claimer_node_id);
                        entitlement.use_count = 1;
                        entitlement.status = if entitlement.use_count >= entitlement.max_uses {
                            TicketStatus::Claimed
                        } else {
                            TicketStatus::Pending
                        };
                    }
                }
                TicketEvent::EntitlementRevoked { entitlement_id } => {
                    if let Some(entitlement) = entitlements.get_mut(&entitlement_id) {
                        entitlement.status = TicketStatus::Revoked;
                    }
                }
                TicketEvent::EntitlementExpired { entitlement_id } => {
                    if let Some(entitlement) = entitlements.get_mut(&entitlement_id) {
                        entitlement.status = TicketStatus::Expired;
                        entitlement.expiry_cascade_done = true;
                    }
                }
                TicketEvent::ConsumerBound { consumer_peer_id } => {
                    consumer_bindings.insert(consumer_peer_id);
                }
                TicketEvent::ConstraintsUpdated {
                    new_max_uses,
                    constraints,
                } => {
                    if let Some(ticket) = ticket.as_mut() {
                        let created_ts = chrono::DateTime::parse_from_rfc3339(&ticket.created_at)
                            .map(|dt| dt.timestamp())
                            .unwrap_or(0);
                        match constraints {
                            Some(new_set) => {
                                ticket.expires_at = expiry_from_constraints(&new_set, created_ts);
                                ticket.constraints = new_set.clone();
                                issued_constraints = new_set.clone();
                                ticket.cedar_policy =
                                    Some(TicketPolicyEngine::generate_permit_policy(
                                        &ticket.id,
                                        &ticket.share_id,
                                        &ticket.constraints,
                                        created_ts,
                                    ));
                                for entitlement in entitlements.values_mut() {
                                    if matches!(
                                        entitlement.status,
                                        TicketStatus::Revoked | TicketStatus::Expired
                                    ) {
                                        continue;
                                    }
                                    entitlement.expires_at = ticket.expires_at.clone();
                                    entitlement.cedar_policy = Some(
                                        TicketPolicyEngine::generate_entitlement_permit_policy(
                                            &entitlement.entitlement_id,
                                            &ticket.share_id,
                                            &ticket.constraints,
                                            created_ts,
                                        ),
                                    );
                                }
                            }
                            None => {
                                if let Some(max_uses) = new_max_uses {
                                    upsert_max_uses_constraint(&mut ticket.constraints, max_uses);
                                    ticket.cedar_policy =
                                        Some(TicketPolicyEngine::generate_permit_policy(
                                            &ticket.id,
                                            &ticket.share_id,
                                            &ticket.constraints,
                                            created_ts,
                                        ));
                                }
                            }
                        }
                    }
                }
                TicketEvent::ReIssued { window, .. } => {
                    if let (Some(window), Some(ticket)) = (window, ticket.as_mut()) {
                        issued_constraints = window.constraints.clone();
                        ticket.created_at = window.created_at.clone();
                        ticket.expires_at = window.expires_at.clone();
                        ticket.constraints = window.constraints.clone();
                        let created_ts = chrono::DateTime::parse_from_rfc3339(&window.created_at)
                            .map(|dt| dt.timestamp())
                            .unwrap_or(0);
                        ticket.cedar_policy = Some(TicketPolicyEngine::generate_permit_policy(
                            &ticket.id,
                            &ticket.share_id,
                            &ticket.constraints,
                            created_ts,
                        ));
                    }
                }
                TicketEvent::Revoked | TicketEvent::Expired | TicketEvent::Unknown => {}
            }
        }

        let Some(mut ticket) = ticket else {
            return Ok(None);
        };

        let final_state = match self.load_ticket_state_cache(stream_id).await? {
            Some(cached) => Some(cached.state),
            None => self
                .replay_ticket_stream(stream_id)
                .await?
                .map(|(state, _)| state),
        };

        if let Some(state) = final_state {
            ticket.status = ticket_status_from_state(&state);
            if let Some(use_count) = ticket_use_count_from_state(&state) {
                ticket.use_count = use_count;
            }
        }

        if ticket.status == TicketStatus::Pending && is_expired_at(ticket.expires_at.as_deref()) {
            ticket.status = TicketStatus::Expired;
        }

        for entitlement in entitlements.values_mut() {
            if entitlement.status == TicketStatus::Pending
                && is_expired_at(entitlement.expires_at.as_deref())
            {
                entitlement.status = TicketStatus::Expired;
            }
        }

        if matches!(ticket.status, TicketStatus::Revoked | TicketStatus::Expired) {
            for entitlement in entitlements.values_mut() {
                if entitlement.status == TicketStatus::Pending {
                    entitlement.status = ticket.status.clone();
                }
            }
        }

        Ok(Some(TicketProjection {
            ticket,
            entitlements: entitlements.into_values().collect(),
            consumer_bindings,
        }))
    }

    async fn materialize_issued_ticket_stream(
        &self,
        stream_id: &str,
    ) -> Result<Option<StoredIssuedTicket>> {
        Ok(self
            .materialize_ticket_projection(stream_id)
            .await?
            .map(|projection| projection.ticket))
    }

    async fn replay_peer_stream(&self, stream_id: &str) -> Result<Option<(PeerAccessState, i64)>> {
        let snapshot = self
            .load_typed_snapshot::<PeerAccessState>(stream_id)
            .await?;
        let (mut state, mut last_sequence) =
            snapshot.unwrap_or_else(|| (PeerAccessState::empty(), 0));
        let events = self.load_stream(stream_id, Some(last_sequence)).await?;

        if events.is_empty() && last_sequence == 0 {
            return Ok(None);
        }

        for stored in events {
            let event = decode_peer_event(&stored)?;
            let (new_state, _) =
                PeerAccessReducer::reduce(&state, &event).map_err(|err| anyhow!(err))?;
            state = new_state;
            last_sequence = stored.sequence;
        }

        Ok(Some((state, last_sequence)))
    }

    async fn project_trust_stream(&self, stream_id: &str) -> Result<bool> {
        let Some((state, last_sequence)) = self.replay_trust_stream(stream_id).await? else {
            return Ok(false);
        };

        let state_json = serde_json::to_string(&state)
            .with_context(|| format!("failed to encode trust state for {stream_id}"))?;
        self.upsert_trust_state_cache(stream_id, &state_json, last_sequence)
            .await?;

        if last_sequence > self.snapshot_threshold {
            self.save_snapshot(&Snapshot {
                stream_id: stream_id.to_owned(),
                state: state_json,
                last_sequence,
                created_at: String::new(),
            })
            .await?;
        }

        Ok(true)
    }

    async fn replay_trust_stream(&self, stream_id: &str) -> Result<Option<(TrustState, i64)>> {
        let snapshot = self.load_typed_snapshot::<TrustState>(stream_id).await?;
        let (mut state, mut last_sequence) = snapshot.unwrap_or_else(|| (TrustState::empty(), 0));
        let events = self.load_stream(stream_id, Some(last_sequence)).await?;

        if events.is_empty() && last_sequence == 0 {
            return Ok(None);
        }

        for stored in events {
            let event = decode_trust_event(&stored)?;
            let (new_state, _) =
                TrustReducer::reduce(&state, &event).map_err(|err| anyhow!(err))?;
            state = new_state;
            last_sequence = stored.sequence;
        }

        Ok(Some((state, last_sequence)))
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
        Ok(state.grants.get(space_id).cloned())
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
            if !state.grants.is_empty() {
                results.push((grantee_node_id, state));
            }
        }
        Ok(results)
    }

    /// List all per-space trust grants where a specific node is the grantee.
    ///
    /// Scans `trust_state_cache` for rows whose stream_id ends in
    /// `:{grantee_node_id}` — the inbound direction. Returns
    /// `(granter_node_id, TrustState)` pairs.
    pub async fn list_trust_grants_to(
        &self,
        grantee_node_id: &str,
    ) -> Result<Vec<(String, crate::domain::trust_reducer::TrustState)>> {
        let suffix = format!(":{grantee_node_id}");
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT stream_id, state_json FROM trust_state_cache \
             WHERE substr(stream_id, -?1) = ?2",
        )?;
        let rows = stmt
            .query_map(params![suffix.len() as i64, suffix], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut results = Vec::new();
        for (stream_id, state_json) in rows {
            // stream_id = "trust:{granter}:{grantee}" — extract granter
            let Some(granter_node_id) = stream_id
                .strip_prefix("trust:")
                .and_then(|rest| rest.strip_suffix(&suffix))
            else {
                continue;
            };
            let state: crate::domain::trust_reducer::TrustState = serde_json::from_str(&state_json)
                .with_context(|| format!("failed to decode trust cache for {stream_id}"))?;
            if !state.grants.is_empty() {
                results.push((granter_node_id.to_owned(), state));
            }
        }
        Ok(results)
    }

    async fn materialize_peer_grants_for_stream(
        &self,
        stream_id: &str,
    ) -> Result<Option<Vec<StoredPeerGrant>>> {
        let events = self.load_stream(stream_id, None).await?;
        if events.is_empty() {
            return Ok(None);
        }

        let mut grants: BTreeMap<String, StoredPeerGrant> = BTreeMap::new();

        for stored in events {
            let event = decode_peer_event(&stored)?;
            match event {
                PeerEvent::GrantCreated {
                    node_id,
                    share_id,
                    capability,
                    entitlement_id,
                } => {
                    let capability = grant_capability_from_str(&capability);
                    let granted_at = grants
                        .get(&share_id)
                        .map(|grant| grant.granted_at.clone())
                        .unwrap_or_else(|| stored.created_at.clone());
                    grants.insert(
                        share_id.clone(),
                        StoredPeerGrant {
                            node_id,
                            share_id,
                            capability,
                            granted_via_entitlement_id: entitlement_id,
                            granted_at,
                            updated_at: stored.created_at.clone(),
                        },
                    );
                }
                PeerEvent::GrantRevoked { share_id, .. } => {
                    grants.remove(&share_id);
                }
                PeerEvent::AllGrantsRevoked { .. } => {
                    grants.clear();
                }
                PeerEvent::Whitelisted { .. }
                | PeerEvent::WhitelistRevoked { .. }
                | PeerEvent::Unknown => {}
            }
        }

        Ok(Some(grants.into_values().collect()))
    }

    async fn load_typed_snapshot<T>(&self, stream_id: &str) -> Result<Option<(T, i64)>>
    where
        T: DeserializeOwned,
    {
        let Some(snapshot) = self.load_snapshot(stream_id).await? else {
            return Ok(None);
        };

        match serde_json::from_str::<T>(&snapshot.state) {
            Ok(state) => Ok(Some((state, snapshot.last_sequence))),
            Err(_) => Ok(None),
        }
    }

    async fn upsert_ticket_state_cache(
        &self,
        stream_id: &str,
        state_json: &str,
        last_sequence: i64,
    ) -> Result<()> {
        let conn = self.connection().await;
        conn.execute(
            "INSERT INTO ticket_state_cache (stream_id, state_json, last_sequence, updated_at) \
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
             ON CONFLICT(stream_id) DO UPDATE SET \
               state_json = excluded.state_json, \
               last_sequence = excluded.last_sequence, \
               updated_at = excluded.updated_at",
            params![stream_id, state_json, last_sequence],
        )?;
        Ok(())
    }

    async fn upsert_peer_state_cache(
        &self,
        stream_id: &str,
        state_json: &str,
        last_sequence: i64,
    ) -> Result<()> {
        let conn = self.connection().await;
        conn.execute(
            "INSERT INTO peer_state_cache (stream_id, state_json, last_sequence, updated_at) \
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
             ON CONFLICT(stream_id) DO UPDATE SET \
               state_json = excluded.state_json, \
               last_sequence = excluded.last_sequence, \
               updated_at = excluded.updated_at",
            params![stream_id, state_json, last_sequence],
        )?;
        Ok(())
    }

    async fn upsert_trust_state_cache(
        &self,
        stream_id: &str,
        state_json: &str,
        last_sequence: i64,
    ) -> Result<()> {
        let conn = self.connection().await;
        conn.execute(
            "INSERT INTO trust_state_cache (stream_id, state_json, last_sequence, updated_at) \
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')) \
             ON CONFLICT(stream_id) DO UPDATE SET \
               state_json = excluded.state_json, \
               last_sequence = excluded.last_sequence, \
               updated_at = excluded.updated_at",
            params![stream_id, state_json, last_sequence],
        )?;
        Ok(())
    }

    async fn list_stream_ids(&self, pattern: &str) -> Result<Vec<String>> {
        let prefix = pattern.strip_suffix('%').unwrap_or(pattern);
        let upper = prefix_upper_bound(prefix);
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT stream_id FROM events \
             WHERE stream_id >= ?1 AND stream_id < ?2 ORDER BY stream_id ASC",
        )?;
        let rows = stmt
            .query_map(params![prefix, upper], |row| row.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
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

/// Exclusive upper bound for a BINARY-collated prefix range scan, so the query can
/// seek an index instead of scanning it: `LIKE` is case-insensitive by default and
/// therefore cannot use `idx_events_stream_seq` (`"ticket:"` -> `"ticket;"`).
///
/// Prefixes here are ASCII and never empty; a caller passing an empty prefix gets an
/// empty bound, which matches no row rather than every row.
fn prefix_upper_bound(prefix: &str) -> String {
    let mut chars: Vec<char> = prefix.chars().collect();
    while let Some(last) = chars.pop() {
        if let Some(next) = char::from_u32(last as u32 + 1) {
            chars.push(next);
            return chars.into_iter().collect();
        }
    }
    String::new()
}

fn bootstrap_ticket_state(event: &TicketEvent) -> Option<TicketState> {
    match event {
        TicketEvent::Issued {
            entitlement_count,
            max_uses_per_entitlement,
            ..
        } => Some(TicketState::Pending {
            use_count: 0,
            max_uses: *max_uses_per_entitlement,
            entitlement_count: *entitlement_count,
        }),
        _ => None,
    }
}

fn expiry_from_constraints(constraints: &[TicketConstraint], created_ts: i64) -> Option<String> {
    constraints.iter().find_map(|constraint| match constraint {
        TicketConstraint::ExpiresAfter { duration_secs } => {
            chrono::DateTime::from_timestamp(created_ts + *duration_secs as i64, 0)
                .map(|dt| dt.to_rfc3339())
        }
        _ => None,
    })
}

fn upsert_max_uses_constraint(constraints: &mut Vec<TicketConstraint>, max_uses: u64) {
    if let Some(existing) = constraints
        .iter_mut()
        .find_map(|constraint| match constraint {
            TicketConstraint::MaxUses { max } => Some(max),
            _ => None,
        })
    {
        *existing = max_uses;
        return;
    }

    constraints.push(TicketConstraint::MaxUses { max: max_uses });
}

#[derive(Debug)]
struct TicketProjection {
    ticket: StoredIssuedTicket,
    entitlements: Vec<StoredEntitlement>,
    consumer_bindings: BTreeSet<String>,
}

fn grant_capability_from_str(capability: &str) -> GrantCapability {
    match capability {
        "Write" | "write" => GrantCapability::Write,
        _ => GrantCapability::Read,
    }
}

fn is_expired_at(expires_at: Option<&str>) -> bool {
    let Some(expires_at) = expires_at else {
        return false;
    };
    chrono::DateTime::parse_from_rfc3339(expires_at)
        .map(|deadline| deadline <= chrono::Utc::now())
        .unwrap_or(false)
}

fn decode_ticket_event(stored: &StoredEvent) -> Result<TicketEvent> {
    serde_json::from_str(&stored.payload).with_context(|| {
        format!(
            "failed to decode ticket event {} for {}",
            stored.event_type, stored.stream_id
        )
    })
}

fn decode_peer_event(stored: &StoredEvent) -> Result<PeerEvent> {
    serde_json::from_str(&stored.payload).with_context(|| {
        format!(
            "failed to decode peer event {} for {}",
            stored.event_type, stored.stream_id
        )
    })
}

fn decode_trust_event(stored: &StoredEvent) -> Result<TrustEvent> {
    serde_json::from_str(&stored.payload).with_context(|| {
        format!(
            "failed to decode trust event {} for {}",
            stored.event_type, stored.stream_id
        )
    })
}

fn ticket_status_from_state(state: &TicketState) -> TicketStatus {
    match state {
        TicketState::Pending { .. } => TicketStatus::Pending,
        TicketState::Claimed { .. } => TicketStatus::Claimed,
        TicketState::Revoked => TicketStatus::Revoked,
        TicketState::Expired => TicketStatus::Expired,
        TicketState::Unknown => TicketStatus::Revoked, // treat unknown as terminal
    }
}

fn ticket_use_count_from_state(state: &TicketState) -> Option<u64> {
    match state {
        TicketState::Pending { use_count, .. } | TicketState::Claimed { use_count, .. } => {
            Some(*use_count)
        }
        TicketState::Revoked | TicketState::Expired | TicketState::Unknown => None,
    }
}
