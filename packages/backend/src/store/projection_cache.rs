use anyhow::{Context, Result, anyhow};
use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use std::str::FromStr;

use crate::auth::AuthHook;
use crate::domain::peer_reducer::{PeerAccessReducer, PeerAccessState, PeerEvent};
use crate::domain::reducer::DomainReducer;
use crate::domain::ticket_policy::TicketConstraint;
use crate::domain::ticket_reducer::{TicketEvent, TicketReducer, TicketState};
use crate::store::event_store::{Snapshot, StoredEvent};
use crate::store::ticket_store::{SqliteTicketStore, StoredIssuedTicket};
use crate::ticket_policy::{TicketPolicyEngine, TicketStatus};

const SNAPSHOT_THRESHOLD: i64 = 100;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectionRebuildStats {
    pub ticket_streams: usize,
    pub peer_streams: usize,
}

impl SqliteTicketStore {
    pub async fn rebuild_projection_caches(&self) -> Result<ProjectionRebuildStats> {
        let ticket_streams = self.rebuild_ticket_state_cache().await?;
        let peer_streams = self.rebuild_peer_state_cache().await?;
        Ok(ProjectionRebuildStats {
            ticket_streams,
            peer_streams,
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

    pub async fn refresh_projection_caches_for_events(&self, events: &[StoredEvent]) -> Result<()> {
        let stream_ids: BTreeSet<String> =
            events.iter().map(|event| event.stream_id.clone()).collect();
        for stream_id in stream_ids {
            if stream_id.starts_with("ticket:") {
                self.project_ticket_stream(&stream_id).await?;
            } else if stream_id.starts_with("peer:") {
                self.project_peer_stream(&stream_id).await?;
            }
        }
        Ok(())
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

    async fn project_ticket_stream(&self, stream_id: &str) -> Result<bool> {
        let Some((state, last_sequence)) = self.replay_ticket_stream(stream_id).await? else {
            return Ok(false);
        };

        let state_json = serde_json::to_string(&state)
            .with_context(|| format!("failed to encode ticket state for {stream_id}"))?;
        self.upsert_ticket_state_cache(stream_id, &state_json, last_sequence)
            .await?;

        if last_sequence > SNAPSHOT_THRESHOLD {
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

        if last_sequence > SNAPSHOT_THRESHOLD {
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

    async fn materialize_issued_ticket_stream(
        &self,
        stream_id: &str,
    ) -> Result<Option<StoredIssuedTicket>> {
        let events = self.load_stream(stream_id, None).await?;
        if events.is_empty() {
            return Ok(None);
        }

        let mut projected: Option<StoredIssuedTicket> = None;

        for stored in &events {
            let event = decode_ticket_event(stored)?;
            match event {
                TicketEvent::Issued {
                    ticket_id,
                    share_id,
                    mode,
                    ticket,
                    created_at,
                    expires_at,
                    constraints,
                    cedar_policy,
                    ..
                } => {
                    projected = Some(StoredIssuedTicket {
                        id: ticket_id,
                        share_id,
                        mode,
                        ticket,
                        status: TicketStatus::Pending,
                        created_at,
                        expires_at,
                        use_count: 0,
                        constraints,
                        cedar_policy,
                    });
                }
                TicketEvent::ConsumerBound { .. } => {
                    if let Some(ticket) = projected.as_mut() {
                        ticket.use_count += 1;
                    }
                }
                TicketEvent::ConstraintsUpdated { new_max_uses } => {
                    if let (Some(ticket), Some(max_uses)) = (projected.as_mut(), new_max_uses) {
                        upsert_max_uses_constraint(&mut ticket.constraints, max_uses);
                        let created_ts = chrono::DateTime::parse_from_rfc3339(&ticket.created_at)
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
                _ => {}
            }
        }

        let Some(mut ticket) = projected else {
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

        Ok(Some(ticket))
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

    async fn list_stream_ids(&self, pattern: &str) -> Result<Vec<String>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT stream_id FROM events WHERE stream_id LIKE ?1 ORDER BY stream_id ASC",
        )?;
        let rows = stmt
            .query_map(params![pattern], |row| row.get::<_, String>(0))?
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

fn ticket_status_from_state(state: &TicketState) -> TicketStatus {
    match state {
        TicketState::Pending { .. } => TicketStatus::Pending,
        TicketState::Claimed { .. } => TicketStatus::Claimed,
        TicketState::Revoked => TicketStatus::Revoked,
        TicketState::Expired => TicketStatus::Expired,
    }
}

fn ticket_use_count_from_state(state: &TicketState) -> Option<u64> {
    match state {
        TicketState::Pending { use_count, .. } | TicketState::Claimed { use_count, .. } => {
            Some(*use_count)
        }
        TicketState::Revoked | TicketState::Expired => None,
    }
}
