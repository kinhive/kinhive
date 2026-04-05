use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::{Json, extract::State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::AppState;

static ACTIVITY_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_ACTIVITY_EVENTS: usize = 200;

#[derive(Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum ActivityEventKind {
    ShareCreated,
    TicketIssued,
    TicketRevoked,
    ShareJoined,
    ShareRemoved,
    PeerRevoked,
}

#[derive(Serialize, ToSchema, Clone)]
pub struct ActivityEvent {
    id: String,
    kind: ActivityEventKind,
    message: String,
    #[serde(rename = "createdAt")]
    created_at: String,
    #[serde(rename = "shareId")]
    share_id: Option<String>,
    #[serde(rename = "peerId")]
    peer_id: Option<String>,
    #[serde(rename = "ticketId")]
    ticket_id: Option<String>,
}

#[derive(Default)]
pub struct ActivityStore {
    events: Vec<ActivityEvent>,
}

impl ActivityStore {
    pub fn push(&mut self, event: ActivityEvent) {
        self.events.insert(0, event);
        if self.events.len() > MAX_ACTIVITY_EVENTS {
            self.events.truncate(MAX_ACTIVITY_EVENTS);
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
