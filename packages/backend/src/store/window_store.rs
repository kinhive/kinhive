//! Materialized grant records and issued windows.
//!
//! A `grant:{grant_id}` stream is folded on demand with [`GrantReducer`], the
//! same way the ticket and peer projections are: the event log is the source of
//! truth and the fold is cheap because a grant stream holds one record, one
//! certificate and one window per cycle.
//!
//! The holder's view is the same stream without a `Created` event: a joiner
//! stores the windows it received and reads its newest window per line.

use anyhow::{Context, Result};

use crate::domain::grant_reducer::{GrantEvent, GrantReducer, GrantState};
use crate::store::ticket_store::SqliteTicketStore;
use kinhive_protocol::OwnedWindow;

/// A grant record with every window issued under it.
#[derive(Debug, Clone)]
pub struct GrantRecord {
    pub grant_id: String,
    pub state: GrantState,
}

impl GrantRecord {
    /// The grant id as the window format carries it, when it is well formed.
    pub fn grant_key(&self) -> Option<[u8; 16]> {
        grant_key(&self.grant_id)
    }
}

/// Decodes a 32-character hex grant id into the window's 16-byte key.
pub fn grant_key(grant_id: &str) -> Option<[u8; 16]> {
    if grant_id.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    for (index, chunk) in grant_id.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let hi = (chunk[0] as char).to_digit(16)?;
        let lo = (chunk[1] as char).to_digit(16)?;
        bytes[index] = ((hi << 4) | lo) as u8;
    }
    Some(bytes)
}

/// Encodes a 16-byte grant key as the record's hex id.
pub fn grant_id_hex(key: &[u8; 16]) -> String {
    use data_encoding::HEXLOWER;
    HEXLOWER.encode(key)
}

fn decode_grant_event(payload: &str, stream_id: &str, event_type: &str) -> Result<GrantEvent> {
    serde_json::from_str(payload)
        .with_context(|| format!("decode {event_type} on {stream_id} as a grant event"))
}

impl SqliteTicketStore {
    /// Folds one grant stream into its record.
    pub async fn materialize_grant(&self, grant_id: &str) -> Result<Option<GrantRecord>> {
        let stream_id = format!("grant:{grant_id}");
        let events = self.load_stream(&stream_id, None).await?;
        if events.is_empty() {
            return Ok(None);
        }
        let mut state = GrantState::empty();
        for stored in &events {
            let event = decode_grant_event(&stored.payload, &stream_id, &stored.event_type)?;
            let (next, _) = GrantReducer::apply(&state, &event)?;
            state = next;
        }
        Ok(Some(GrantRecord {
            grant_id: grant_id.to_owned(),
            state,
        }))
    }

    /// Every grant stream this node holds a record for.
    pub async fn list_grant_records(&self) -> Result<Vec<GrantRecord>> {
        let mut records = Vec::new();
        for stream_id in self.list_stream_ids("grant:%").await? {
            let Some(grant_id) = stream_id.strip_prefix("grant:") else {
                continue;
            };
            if let Some(record) = self.materialize_grant(grant_id).await? {
                records.push(record);
            }
        }
        Ok(records)
    }

    /// The newest window of every line this node holds, across all grants.
    ///
    /// This is the holder's view: on a joiner the stream carries only
    /// `WindowIssued` events, so the fold yields windows and no record.
    pub async fn newest_held_windows(&self) -> Result<Vec<OwnedWindow>> {
        let mut newest: Vec<OwnedWindow> = Vec::new();
        for record in self.list_grant_records().await? {
            for line_id in record.state.line_ids() {
                let Some(window) = record.state.newest_window(&line_id) else {
                    continue;
                };
                newest.push(window.clone());
            }
        }
        newest.sort_by_key(|window| window.body().cycle);
        Ok(newest)
    }
}
