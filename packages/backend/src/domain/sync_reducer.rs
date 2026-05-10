use std::fmt;

use serde::{Deserialize, Serialize};

use super::reducer::{DomainReducer, ReducerResult};

// ── Sync State ───────────────────────────────────────────────────────────────

/// Represents the sync lifecycle state of a share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncState {
    /// No sync activity for this share.
    Idle,
    /// Watcher is active (owner, write-capable share).
    Watching,
    /// Read-sync is active (joiner, downloading content).
    ReadSyncing {
        processed_items: u64,
        total_items: u64,
    },
    /// Both watcher and read-sync active (bidirectional).
    Bidirectional,
    /// Sync stopped (share removed or revoked).
    Stopped,
    /// Unknown state from a newer protocol version.
    #[serde(other)]
    Unknown,
}

// ── Sync Events ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SyncEvent {
    /// Watcher started for a share.
    WatcherStarted { share_id: String, root_path: String },
    /// Watcher stopped for a share.
    WatcherStopped { share_id: String },
    /// Read-sync started for a share.
    ReadSyncStarted { share_id: String, root_path: String },
    /// Read-sync stopped for a share.
    ReadSyncStopped { share_id: String },
    /// Sync progress updated.
    ProgressUpdated {
        share_id: String,
        processed_items: u64,
        total_items: u64,
    },
    /// All sync activity stopped (share removed/revoked).
    AllStopped { share_id: String },
    /// Unknown event from a newer protocol version.
    #[serde(other)]
    Unknown,
}

// ── Sync Effects ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEffect {
    RecordActivity { kind: String, detail: String },
}

// ── Sync Reducer Error ───────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReducerError {
    pub message: String,
}

impl fmt::Display for SyncReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "sync reducer error: {}", self.message)
    }
}

impl std::error::Error for SyncReducerError {}

// ── Reducer Implementation ───────────────────────────────────────────────────

pub struct SyncReducer;

impl DomainReducer for SyncReducer {
    type State = SyncState;
    type Event = SyncEvent;
    type Effect = SyncEffect;
    type Error = SyncReducerError;

    fn reduce(
        state: &SyncState,
        event: &SyncEvent,
    ) -> ReducerResult<SyncState, SyncEffect, SyncReducerError> {
        match (state, event) {
            // ── Start transitions ────────────────────────────────────────
            (SyncState::Idle, SyncEvent::WatcherStarted { .. }) => Ok((
                SyncState::Watching,
                vec![SyncEffect::RecordActivity {
                    kind: "WatcherStarted".into(),
                    detail: String::new(),
                }],
            )),

            (SyncState::Idle, SyncEvent::ReadSyncStarted { .. }) => Ok((
                SyncState::ReadSyncing {
                    processed_items: 0,
                    total_items: 0,
                },
                vec![SyncEffect::RecordActivity {
                    kind: "ReadSyncStarted".into(),
                    detail: String::new(),
                }],
            )),

            (SyncState::Watching, SyncEvent::ReadSyncStarted { .. }) => {
                Ok((SyncState::Bidirectional, vec![]))
            }

            (SyncState::ReadSyncing { .. }, SyncEvent::WatcherStarted { .. }) => {
                Ok((SyncState::Bidirectional, vec![]))
            }

            // ── Progress updates ─────────────────────────────────────────
            (
                SyncState::ReadSyncing { .. },
                SyncEvent::ProgressUpdated {
                    processed_items,
                    total_items,
                    ..
                },
            ) => Ok((
                SyncState::ReadSyncing {
                    processed_items: *processed_items,
                    total_items: *total_items,
                },
                vec![],
            )),

            (SyncState::Bidirectional, SyncEvent::ProgressUpdated { .. }) => {
                // Progress updates in bidirectional mode are tracked but don't
                // change the high-level state.
                Ok((state.clone(), vec![]))
            }

            // ── Stop transitions ─────────────────────────────────────────
            (SyncState::Watching, SyncEvent::WatcherStopped { .. }) => Ok((
                SyncState::Idle,
                vec![SyncEffect::RecordActivity {
                    kind: "WatcherStopped".into(),
                    detail: String::new(),
                }],
            )),

            (SyncState::ReadSyncing { .. }, SyncEvent::ReadSyncStopped { .. }) => Ok((
                SyncState::Idle,
                vec![SyncEffect::RecordActivity {
                    kind: "ReadSyncStopped".into(),
                    detail: String::new(),
                }],
            )),

            (SyncState::Bidirectional, SyncEvent::WatcherStopped { .. }) => Ok((
                SyncState::ReadSyncing {
                    processed_items: 0,
                    total_items: 0,
                },
                vec![],
            )),

            (SyncState::Bidirectional, SyncEvent::ReadSyncStopped { .. }) => {
                Ok((SyncState::Watching, vec![]))
            }

            // ── All-stop (from any active state) ─────────────────────────
            (
                SyncState::Watching | SyncState::ReadSyncing { .. } | SyncState::Bidirectional,
                SyncEvent::AllStopped { .. },
            ) => Ok((
                SyncState::Stopped,
                vec![SyncEffect::RecordActivity {
                    kind: "AllSyncStopped".into(),
                    detail: String::new(),
                }],
            )),

            // ── Stopped is terminal ──────────────────────────────────────
            (SyncState::Stopped, _) => Err(SyncReducerError {
                message: "sync already stopped".into(),
            }),

            (SyncState::Idle, SyncEvent::AllStopped { .. }) => Ok((
                SyncState::Stopped,
                vec![SyncEffect::RecordActivity {
                    kind: "AllSyncStopped".into(),
                    detail: String::new(),
                }],
            )),

            // ── Idle ignores partial stop events ─────────────────────────
            (
                SyncState::Idle,
                SyncEvent::WatcherStopped { .. } | SyncEvent::ReadSyncStopped { .. },
            ) => Ok((SyncState::Idle, vec![])),

            // ── Unknown variants (forward-compat) ────────────────────────
            (_, SyncEvent::Unknown) => {
                tracing::warn!("skipping unknown SyncEvent variant");
                Ok((state.clone(), vec![]))
            }
            (SyncState::Unknown, _) => {
                tracing::warn!("reducer invoked on Unknown SyncState, no-op");
                Ok((state.clone(), vec![]))
            }

            // ── Catch-all for invalid transitions ────────────────────────
            _ => Err(SyncReducerError {
                message: format!("invalid sync transition: {event:?} in state {state:?}"),
            }),
        }
    }
}
