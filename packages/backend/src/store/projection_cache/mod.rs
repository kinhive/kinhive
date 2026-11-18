//! Event-sourced read models for tickets, peer grants and trust grants.

use anyhow::{Context, Result};
use std::collections::BTreeSet;

use crate::domain::peer_reducer::PeerAccessState;
use crate::domain::peer_reducer::PeerEvent;
use crate::domain::ticket_policy::TicketConstraint;
use crate::domain::ticket_reducer::TicketEvent;
use crate::domain::ticket_reducer::TicketState;
use crate::domain::trust_reducer::TrustEvent;
use crate::domain::trust_reducer::TrustState;
use crate::store::entitlement_store::StoredEntitlement;
use crate::store::event_store::StoredEvent;
use crate::store::peer_grant_store::GrantCapability;
use crate::store::ticket_store::StoredIssuedTicket;
use crate::ticket_policy::TicketStatus;

mod queries;
mod rebuild;
mod replay;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustStateCacheRow {
    pub stream_id: String,
    pub state: TrustState,
    pub state_json: String,
    pub last_sequence: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectionRebuildStats {
    pub ticket_streams: usize,
    pub peer_streams: usize,
    pub trust_streams: usize,
}

/// Exclusive upper bound for a BINARY-collated prefix range scan, so the query can
/// seek an index instead of scanning it: `LIKE` is case-insensitive by default and
/// therefore cannot use `idx_events_stream_seq` (`"ticket:"` -> `"ticket;"`).
///
/// Prefixes here are ASCII and never empty; a caller passing an empty prefix gets an
/// empty bound, which matches no row rather than every row.
fn prefix_upper_bound(prefix: &str) -> String {
    let mut chars: Vec<char> = prefix.chars().collect();
    while let Some(last) = chars.pop() {
        if let Some(next) = char::from_u32(last as u32 + 1) {
            chars.push(next);
            return chars.into_iter().collect();
        }
    }
    String::new()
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

fn expiry_from_constraints(constraints: &[TicketConstraint], created_ts: i64) -> Option<String> {
    constraints
        .iter()
        .filter_map(|constraint| match constraint {
            TicketConstraint::ExpiresAfter { duration_secs } => i64::try_from(*duration_secs)
                .ok()
                .and_then(|secs| created_ts.checked_add(secs))
                .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0)),
            _ => None,
        })
        .min()
        .map(|dt| dt.to_rfc3339())
}

#[derive(Debug)]
struct TicketProjection {
    ticket: StoredIssuedTicket,
    entitlements: Vec<StoredEntitlement>,
    consumer_bindings: BTreeSet<String>,
}

fn grant_capability_from_str(capability: &str) -> GrantCapability {
    match capability {
        "Write" | "write" => GrantCapability::Write,
        _ => GrantCapability::Read,
    }
}

fn is_expired_at(expires_at: Option<&str>) -> bool {
    let Some(expires_at) = expires_at else {
        return false;
    };
    chrono::DateTime::parse_from_rfc3339(expires_at)
        .map(|deadline| deadline <= chrono::Utc::now())
        .unwrap_or(false)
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

fn decode_trust_event(stored: &StoredEvent) -> Result<TrustEvent> {
    serde_json::from_str(&stored.payload).with_context(|| {
        format!(
            "failed to decode trust event {} for {}",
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
        TicketState::Unknown => TicketStatus::Revoked, // treat unknown as terminal
    }
}

fn ticket_use_count_from_state(state: &TicketState) -> Option<u64> {
    match state {
        TicketState::Pending { use_count, .. } | TicketState::Claimed { use_count, .. } => {
            Some(*use_count)
        }
        TicketState::Revoked | TicketState::Expired | TicketState::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATED_TS: i64 = 1_700_000_000;

    #[test]
    fn expiry_from_constraints_handles_normal_and_multiple_durations() {
        assert_eq!(expiry_from_constraints(&[], CREATED_TS), None);
        assert_eq!(
            expiry_from_constraints(&[TicketConstraint::MaxUses { max: 3 }], CREATED_TS),
            None
        );

        let expected_60 = chrono::DateTime::from_timestamp(CREATED_TS + 60, 0)
            .unwrap()
            .to_rfc3339();
        assert_eq!(
            expiry_from_constraints(
                &[
                    TicketConstraint::ExpiresAfter {
                        duration_secs: 3600
                    },
                    TicketConstraint::ExpiresAfter { duration_secs: 60 },
                ],
                CREATED_TS,
            ),
            Some(expected_60)
        );
    }

    #[test]
    fn expiry_from_constraints_returns_none_without_panicking_on_overflow() {
        let max_ts = chrono::DateTime::<chrono::Utc>::MAX_UTC.timestamp();
        let max_valid = u64::try_from(max_ts - CREATED_TS).unwrap();

        for bad in [
            u64::MAX,
            (i64::MAX as u64) + 1,
            i64::MAX as u64,
            max_valid + 1,
        ] {
            assert_eq!(
                expiry_from_constraints(
                    &[TicketConstraint::ExpiresAfter { duration_secs: bad }],
                    CREATED_TS,
                ),
                None,
                "overflowing duration {bad} must return None without panicking or wrapping"
            );
        }

        assert_eq!(
            expiry_from_constraints(
                &[TicketConstraint::ExpiresAfter {
                    duration_secs: max_valid,
                }],
                CREATED_TS,
            ),
            chrono::DateTime::from_timestamp(max_ts, 0).map(|dt| dt.to_rfc3339())
        );
    }
}
