//! Event-to-cache materializers: stream replay, projection folds and row upserts.

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::{Context, Result, anyhow};
use rusqlite::params;
use serde::de::DeserializeOwned;

use crate::domain::peer_reducer::PeerAccessReducer;
use crate::domain::peer_reducer::PeerAccessState;
use crate::domain::peer_reducer::PeerEvent;
use crate::domain::reducer::DomainReducer;
use crate::domain::ticket_reducer::TicketEvent;
use crate::domain::ticket_reducer::TicketReducer;
use crate::domain::ticket_reducer::TicketState;
use crate::domain::trust_reducer::TrustReducer;
use crate::domain::trust_reducer::TrustState;
use crate::domain::trust_reducer::is_wildcard_space;
use crate::store::entitlement_store::StoredEntitlement;
use crate::store::event_store::Snapshot;
use crate::store::peer_grant_store::StoredPeerGrant;
use crate::store::ticket_store::SqliteTicketStore;
use crate::store::ticket_store::StoredIssuedTicket;
use crate::ticket_policy::TicketPolicyEngine;
use crate::ticket_policy::TicketStatus;
use crate::ticket_policy::set_max_uses;

use super::{
    TicketProjection, bootstrap_ticket_state, decode_peer_event, decode_ticket_event,
    decode_trust_event, expiry_from_constraints, grant_capability_from_str, is_expired_at,
    prefix_upper_bound, ticket_status_from_state, ticket_use_count_from_state,
};

impl SqliteTicketStore {
    pub(super) async fn project_ticket_stream(&self, stream_id: &str) -> Result<bool> {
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

    pub(super) async fn project_peer_stream(&self, stream_id: &str) -> Result<bool> {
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

    pub(super) async fn project_trust_stream(&self, stream_id: &str) -> Result<bool> {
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

    async fn replay_trust_stream(&self, stream_id: &str) -> Result<Option<(TrustState, i64)>> {
        let snapshot = self.load_typed_snapshot::<TrustState>(stream_id).await?;
        let (mut state, mut last_sequence) = snapshot.unwrap_or_else(|| (TrustState::empty(), 0));
        state
            .grants
            .retain(|space_id, _| !is_wildcard_space(space_id));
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

    pub(super) async fn materialize_ticket_projection(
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
                    link_expires_at,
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
                        link_expires_at,
                        use_count: 0,
                        constraints,
                        cedar_policy,
                    });
                }
                TicketEvent::EntitlementCreated {
                    entitlement_id,
                    max_uses,
                    link_expires_at,
                } => {
                    let Some(ticket_ref) = ticket.as_ref() else {
                        continue;
                    };
                    // `expires_after` anchors at the ticket window's start, not at
                    // this invite: minting another link into a live window must not
                    // extend it.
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
                            link_expires_at: link_expires_at
                                .or_else(|| ticket_ref.link_expires_at.clone()),
                            created_at: stored.created_at.clone(),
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
                                    set_max_uses(&mut ticket.constraints, max_uses);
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
                && (is_expired_at(entitlement.expires_at.as_deref())
                    || (entitlement.grantee_node_id.is_none()
                        && is_expired_at(entitlement.link_expires_at.as_deref())))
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

    pub(super) async fn materialize_issued_ticket_stream(
        &self,
        stream_id: &str,
    ) -> Result<Option<StoredIssuedTicket>> {
        Ok(self
            .materialize_ticket_projection(stream_id)
            .await?
            .map(|projection| projection.ticket))
    }

    pub(super) async fn materialize_peer_grants_for_stream(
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
                    grant_id,
                    epoch,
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
                            grant_id,
                            epoch,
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
                | PeerEvent::Labelled { .. }
                | PeerEvent::Unknown => {}
            }
        }

        Ok(Some(grants.into_values().collect()))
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

    pub(crate) async fn list_stream_ids(&self, pattern: &str) -> Result<Vec<String>> {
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
}
