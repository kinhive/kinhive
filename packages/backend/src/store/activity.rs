use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::{Json, extract::State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::AppState;

static ACTIVITY_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum ActivityEventKind {
    ShareCreated,
    TicketIssued,
    TicketRevoked,
    ShareJoined,
    ShareRemoved,
    PeerRevoked,
    EntitlementExpired,
    ConflictResolved,
    /// A wire path materialized under a local alias (name map row).
    MaterializedWithAlias,
    /// A wire path could not be materialized on this filesystem.
    NameNotMaterialized,
    /// Expired pending invite links were pruned past their retention window.
    InviteLinksPruned,
    /// A mirrored path was removed from disk while staying in the selection.
    PathFreed,
    /// A freed path was materialized on disk again.
    PathRestored,
    /// A staged blob reclamation outlived its stall threshold without a sweep.
    BlobReclaimStalled,
}

#[derive(Serialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    id: String,
    kind: ActivityEventKind,
    message: String,
    created_at: String,
    share_id: Option<String>,
    peer_id: Option<String>,
    ticket_id: Option<String>,
}

pub struct ActivityStore {
    events: Vec<ActivityEvent>,
    max_events: usize,
}

impl ActivityStore {
    pub fn new(max_events: usize) -> Self {
        Self {
            events: Vec::new(),
            max_events,
        }
    }

    pub fn push(&mut self, event: ActivityEvent) {
        self.events.insert(0, event);
        if self.events.len() > self.max_events {
            self.events.truncate(self.max_events);
        }
    }

    pub fn list(&self) -> Vec<ActivityEvent> {
        self.events.clone()
    }
}

fn next_activity_id() -> String {
    let seq = ACTIVITY_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("activity-{}", seq)
}

pub fn build_activity_event(
    kind: ActivityEventKind,
    message: String,
    share_id: Option<String>,
    peer_id: Option<String>,
    ticket_id: Option<String>,
) -> ActivityEvent {
    ActivityEvent {
        id: next_activity_id(),
        kind,
        message,
        created_at: chrono::Utc::now().to_rfc3339(),
        share_id,
        peer_id,
        ticket_id,
    }
}

#[utoipa::path(
    get,
    path = "/api/activity",
    responses((status = 200, description = "Recent lifecycle activity", body = [ActivityEvent]))
)]
pub async fn activity_list(State(state): State<Arc<AppState>>) -> Json<Vec<ActivityEvent>> {
    Json(state.activity_events().await)
}
