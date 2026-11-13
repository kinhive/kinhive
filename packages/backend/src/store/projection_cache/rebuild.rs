//! Full projection rebuild from the event log, and the incremental refresh hook.

use std::collections::BTreeSet;

use anyhow::Result;

use crate::store::event_store::StoredEvent;
use crate::store::ticket_store::SqliteTicketStore;

use super::ProjectionRebuildStats;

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
}
