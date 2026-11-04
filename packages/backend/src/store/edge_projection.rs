//! Re-share edge projection.
//!
//! Edges are event-sourced on `edge:{edge_id}` streams. The projection is a
//! fold over those streams performed on demand, so no schema migration is
//! needed and a revoked edge is never lost: revocation is recorded as an event,
//! not as a row deletion.
//!
//! Spec: specs/authorization.md § "Transitive Re-Share Write Forward"

use anyhow::{Context, Result};
use rusqlite::params;
use tracing::warn;

use crate::domain::edge_reducer::{EdgeEvent, EdgeReducer, EdgeState, ReshareEdge};
use crate::domain::reducer::DomainReducer;
use crate::store::ticket_store::SqliteTicketStore;

impl SqliteTicketStore {
    /// Stream ids of every re-share edge this node has recorded.
    pub async fn edge_stream_ids(&self) -> Result<Vec<String>> {
        let conn = self.connection().await;
        let mut stmt = conn.prepare(
            "SELECT DISTINCT stream_id FROM events \
             WHERE stream_id LIKE 'edge:%' ORDER BY stream_id",
        )?;
        let rows = stmt.query_map(params![], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Fold the whole `edge:*` log into the current edge state.
    pub async fn edge_state(&self) -> Result<EdgeState> {
        let mut state = EdgeState::empty();
        for stream_id in self.edge_stream_ids().await? {
            let events = self
                .load_stream(&stream_id, None)
                .await
                .with_context(|| format!("failed to load edge stream {stream_id}"))?;
            for stored in events {
                let event: EdgeEvent = match serde_json::from_str(&stored.payload) {
                    Ok(event) => event,
                    Err(err) => {
                        warn!(
                            stream = %stream_id,
                            event_type = %stored.event_type,
                            error = %err,
                            "skipping unreadable edge event"
                        );
                        continue;
                    }
                };
                state = EdgeReducer::reduce(&state, &event)
                    .map_err(|err| anyhow::anyhow!("{err}"))?
                    .0;
            }
        }
        Ok(state)
    }

    /// The live write edge toward `grantee` for `space_id`, if any.
    pub async fn write_edge_toward(
        &self,
        space_id: &str,
        grantee_node_id: &str,
    ) -> Result<Option<ReshareEdge>> {
        Ok(self
            .edge_state()
            .await?
            .write_edge_toward(space_id, grantee_node_id)
            .cloned())
    }

    /// The edge an invite offer was recorded under, in whatever state it is.
    pub async fn edge_for_entitlement(&self, entitlement_id: &str) -> Result<Option<ReshareEdge>> {
        Ok(self
            .edge_state()
            .await?
            .edge_for_entitlement(entitlement_id)
            .cloned())
    }
}
