//! The grant record and the windows issued under it.
//!
//! A grant is the user-facing object: a stable `grant_id`, an `epoch`, one
//! expiry and one revocation. The wire object is a line, and rung 3b mints one
//! line per grant; the record keeps every issued window of every line so a
//! renewal can answer "already issued" without re-signing, and so the deny
//! snapshot knows when a closed grant's last window expires.
//!
//! The record is event-sourced on a per-grant stream: `grant:{grant_id}`.
//! Nothing here performs I/O.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::reducer::ReducerResult;
use kinhive_protocol::{DeviceCertificate, OwnedWindow};

// ── Events ───────────────────────────────────────────────────────────────────

/// One event on a `grant:{grant_id}` stream.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantEvent {
    /// The grant exists, with its current epoch and its plaintext write scope.
    ///
    /// A grant created before the mount carries no `grant_id`; no rung-3b path
    /// issues a window for such a grant, because a holder could never have
    /// received one.
    Created {
        node_id: String,
        share_id: String,
        capability: String,
        entitlement_id: Option<String>,
        epoch: u64,
        /// The plaintext scope for UI and audit; `None` is the whole Space.
        write_scope: Option<String>,
    },
    /// The device this node signs with, certified by the Space anchor.
    DeviceCertified { certificate: DeviceCertificate },
    /// One signed window of one line.
    WindowIssued { window: OwnedWindow },
    /// The grant is revoked; the entry denies it until `prune_at`.
    Closed { prune_at: u64 },
    /// Unknown event from a newer protocol version.
    #[serde(other)]
    Unknown,
}

/// A failure to apply a grant event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantReducerError {
    pub message: String,
}

impl fmt::Display for GrantReducerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "grant reducer error: {}", self.message)
    }
}

impl std::error::Error for GrantReducerError {}

// ── State ────────────────────────────────────────────────────────────────────

/// The materialized state of one grant stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GrantState {
    pub node_id: String,
    pub share_id: String,
    pub capability: String,
    pub entitlement_id: Option<String>,
    pub epoch: u64,
    pub write_scope: Option<String>,
    pub certificate: Option<DeviceCertificate>,
    pub windows: Vec<OwnedWindow>,
    pub closed_prune_at: Option<u64>,
}

impl GrantState {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether the event stream named a grant this node can issue for.
    pub fn is_known(&self) -> bool {
        !self.share_id.is_empty()
    }

    /// Whether the grant is closed.
    pub fn is_closed(&self) -> bool {
        self.closed_prune_at.is_some()
    }

    /// The window of `line_id` at `cycle`, when one was issued.
    pub fn window_at(&self, line_id: &[u8; 16], cycle: u64) -> Option<&OwnedWindow> {
        self.windows.iter().find(|window| {
            let body = window.body();
            body.line_id == *line_id && body.cycle == cycle
        })
    }

    /// The newest window of a line, by cycle.
    pub fn newest_window(&self, line_id: &[u8; 16]) -> Option<&OwnedWindow> {
        self.windows
            .iter()
            .filter(|window| window.body().line_id == *line_id)
            .max_by_key(|window| window.body().cycle)
    }

    /// The latest expiry over every issued window.
    pub fn last_expiry(&self) -> Option<u64> {
        self.windows.iter().map(|window| window.body().expiry).max()
    }

    /// Every distinct line id this grant issued a window for.
    pub fn line_ids(&self) -> Vec<[u8; 16]> {
        let mut lines: Vec<[u8; 16]> = Vec::new();
        for window in &self.windows {
            if !lines.contains(&window.body().line_id) {
                lines.push(window.body().line_id);
            }
        }
        lines
    }
}

// ── Reducer ──────────────────────────────────────────────────────────────────

/// The pure reducer for a grant stream.
pub struct GrantReducer;

impl GrantReducer {
    /// Applies one event to `state`.
    pub fn apply(
        state: &GrantState,
        event: &GrantEvent,
    ) -> ReducerResult<GrantState, (), GrantReducerError> {
        match event {
            GrantEvent::Created {
                node_id,
                share_id,
                capability,
                entitlement_id,
                epoch,
                write_scope,
            } => {
                let mut next = GrantState {
                    node_id: node_id.clone(),
                    share_id: share_id.clone(),
                    capability: capability.clone(),
                    entitlement_id: entitlement_id.clone(),
                    epoch: *epoch,
                    write_scope: write_scope.clone(),
                    ..state.clone()
                };
                // A re-created grant keeps the windows the stream already
                // recorded; only the record's own fields are replaced.
                next.closed_prune_at = None;
                Ok((next, Vec::new()))
            }
            GrantEvent::DeviceCertified { certificate } => {
                let mut next = state.clone();
                next.certificate = Some(certificate.clone());
                Ok((next, Vec::new()))
            }
            GrantEvent::WindowIssued { window } => {
                let mut next = state.clone();
                let body = window.body();
                let duplicate = next
                    .windows
                    .iter()
                    .any(|existing| existing.body().capability_id == body.capability_id);
                if !duplicate {
                    next.windows.push(window.clone());
                }
                Ok((next, Vec::new()))
            }
            GrantEvent::Closed { prune_at } => {
                let mut next = state.clone();
                next.closed_prune_at = Some(*prune_at);
                Ok((next, Vec::new()))
            }
            GrantEvent::Unknown => Ok((state.clone(), Vec::new())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GrantEvent, GrantReducer, GrantState};
    use iroh::SecretKey;
    use kinhive_protocol::{
        DeviceCertificate, OwnedWindowBody, WINDOW_VERSION, WindowRights, WriteScope, sign_window,
    };

    fn certificate() -> DeviceCertificate {
        let anchor = SecretKey::generate();
        let device = SecretKey::generate();
        DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("certificate")
    }

    fn window(
        capability_id: [u8; 16],
        line_id: [u8; 16],
        cycle: u64,
    ) -> kinhive_protocol::OwnedWindow {
        let anchor = SecretKey::generate();
        let device = SecretKey::generate();
        let certificate =
            DeviceCertificate::issue(&anchor, &device, vec![1u8; 8]).expect("certificate");
        let body = OwnedWindowBody {
            version: WINDOW_VERSION,
            anchor: kinhive_protocol::SpaceId::from_bytes(*anchor.public().as_bytes()),
            certificate,
            holder: SecretKey::generate().public(),
            rights: WindowRights::fetch(),
            write_scope: None::<WriteScope>,
            not_before: 1_800_000_000,
            expiry: 1_800_002_400,
            capability_id,
            line_id,
            grant_id: [3u8; 16],
            cycle,
            epoch: 0,
            predecessor: None,
            extension: None,
        };
        sign_window(body, &device).expect("window")
    }

    #[test]
    fn created_event_materializes_the_grant_record() {
        let (state, _) = GrantReducer::apply(
            &GrantState::empty(),
            &GrantEvent::Created {
                node_id: "peer-a".into(),
                share_id: "space-1".into(),
                capability: "Read".into(),
                entitlement_id: Some("ent-1".into()),
                epoch: 0,
                write_scope: None,
            },
        )
        .expect("reduce");
        assert_eq!(state.node_id, "peer-a");
        assert_eq!(state.share_id, "space-1");
        assert_eq!(state.epoch, 0);
        assert!(state.write_scope.is_none(), "None is the whole Space");
        assert!(state.is_known());
        assert!(!state.is_closed());
    }

    #[test]
    fn issued_windows_dedupe_by_capability_id() {
        let window = window([1u8; 16], [2u8; 16], 0);
        let (state, _) = GrantReducer::apply(
            &GrantState::empty(),
            &GrantEvent::WindowIssued {
                window: window.clone(),
            },
        )
        .expect("reduce");
        let (state, _) = GrantReducer::apply(
            &state,
            &GrantEvent::WindowIssued {
                window: window.clone(),
            },
        )
        .expect("reduce");
        assert_eq!(state.windows.len(), 1, "a replay must not duplicate a row");
        assert_eq!(state.newest_window(&[2u8; 16]), Some(&window));
        assert_eq!(state.window_at(&[2u8; 16], 0), Some(&window));
        assert_eq!(state.last_expiry(), Some(window.body().expiry));
        assert_eq!(state.line_ids(), vec![[2u8; 16]]);
    }

    #[test]
    fn a_certificate_is_recorded_once_per_stream() {
        let certificate = certificate();
        let (state, _) = GrantReducer::apply(
            &GrantState::empty(),
            &GrantEvent::DeviceCertified {
                certificate: certificate.clone(),
            },
        )
        .expect("reduce");
        assert_eq!(state.certificate.as_ref(), Some(&certificate));
    }
}
