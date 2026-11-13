//! In-memory ring of client-side error reports, read only by the diagnostics bundle.
//!
//! Separate from the activity feed on purpose: the feed is a user-facing product
//! surface, while a raw JavaScript stack trace is diagnostic material. The ring
//! dies on restart, like the feed, and drops the oldest entry instead of growing
//! past its cap.
//!
//! Spec: specs/api-surface.md § "Diagnostics Bundle" [DIAG-002]

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::api_types::BuildStampResponse;

/// A client error as the web client reports it.
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientEventInput {
    /// The error message, or the rejection reason rendered as text.
    pub message: String,
    /// The JavaScript stack, when the source carried one.
    pub stack: Option<String>,
    /// The route the client was on when the error fired.
    pub route: String,
}

/// A stored client error, stamped with the build that received it.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientEventRecord {
    pub message: String,
    pub stack: Option<String>,
    pub route: String,
    /// Build identity of the backend that received the report. The web client
    /// ships from the same build, so this names the client's build too.
    pub build: BuildStampResponse,
    /// RFC 3339 UTC timestamp of receipt.
    pub received_at: String,
}

impl ClientEventRecord {
    pub fn new(input: ClientEventInput, build: BuildStampResponse) -> Self {
        Self {
            message: input.message,
            stack: input.stack,
            route: input.route,
            build,
            received_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        }
    }
}

/// Bounded ring of client error reports, newest first.
#[derive(Clone)]
pub struct DiagnosticsClientEvents {
    inner: Arc<tokio::sync::Mutex<Vec<ClientEventRecord>>>,
    max_events: usize,
}

impl DiagnosticsClientEvents {
    pub fn new(max_events: usize) -> Self {
        Self {
            inner: Arc::new(tokio::sync::Mutex::new(Vec::new())),
            max_events: max_events.max(1),
        }
    }

    /// Record one report, dropping the oldest entry once the ring is full.
    pub async fn push(&self, record: ClientEventRecord) {
        let mut events = self.inner.lock().await;
        events.insert(0, record);
        if events.len() > self.max_events {
            events.truncate(self.max_events);
        }
    }

    /// Snapshot of the ring, newest first.
    pub async fn list(&self) -> Vec<ClientEventRecord> {
        self.inner.lock().await.clone()
    }

    /// Whether the ring holds no report yet.
    pub async fn is_empty(&self) -> bool {
        self.inner.lock().await.is_empty()
    }

    pub async fn len(&self) -> usize {
        self.inner.lock().await.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(message: &str) -> ClientEventRecord {
        ClientEventRecord::new(
            ClientEventInput {
                message: message.to_string(),
                stack: None,
                route: "/".to_string(),
            },
            BuildStampResponse {
                version: "0.1.0".to_string(),
                commit: "dev".to_string(),
            },
        )
    }

    #[tokio::test]
    async fn the_ring_drops_the_oldest_entry_instead_of_growing() {
        let ring = DiagnosticsClientEvents::new(2);
        ring.push(record("first")).await;
        ring.push(record("second")).await;
        ring.push(record("third")).await;

        let events = ring.list().await;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].message, "third");
        assert_eq!(events[1].message, "second");
    }

    #[tokio::test]
    async fn a_zero_cap_still_holds_one_entry() {
        let ring = DiagnosticsClientEvents::new(0);
        ring.push(record("only")).await;
        assert_eq!(ring.len().await, 1);
    }
}
