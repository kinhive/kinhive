//! Revocation service: the event set a grant removal produces, in one place.
//!
//! Every revocation path states which grants it removes and what the projections
//! say survives them; the events and the post-emit side effects are derived from
//! that, so a new path cannot be written by copy-paste with one event missing.
//!
//! Spec: specs/authorization.md § "Peer Revocation" [AUTH-041]
//! Spec: specs/authorization.md § "Per-Share Peer Revocation"
//! Spec: specs/authorization.md § "Ticket Revocation Cascade"
//! Spec: specs/authorization.md § "Periodic Authorization Enforcement"
//! Spec: specs/authorization.md § "Transitive Re-Share Write Forward" [AUTH-043]

use std::collections::BTreeSet;
use std::str::FromStr;

use crate::AppState;
use crate::domain::edge_reducer::EdgeEvent;
use crate::domain::events::DomainEvent;
use crate::domain::peer_reducer::PeerEvent;
use crate::domain::space::SpaceId;
use crate::domain::sync_reducer::SyncEvent;
use crate::domain::trust_reducer::TrustEvent;
use crate::error::AppError;
use crate::store::event_emitter::{edge_event, emit_strict, peer_event, sync_event, trust_event};
use crate::store::projection_cache::TrustStateCacheRow;

// ── Removal description ──────────────────────────────────────────────────────

/// One grant a revocation path removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokedGrant {
    pub node_id: String,
    pub share_id: String,
}

/// The grants a removal takes away, with what the projections say survives it.
///
/// Callers fill in only the facts they read from projections; which events those
/// facts produce is [`events_for_grant_removal`]'s decision.
#[derive(Debug, Clone, Default)]
pub struct GrantRemoval {
    /// Removed grants — one `GrantRevoked` each, in this order.
    pub grants: Vec<RevokedGrant>,
    /// Shares whose read-sync task stops on this node.
    pub stopped_shares: BTreeSet<String>,
    /// Peers this removal leaves with no grant at all; each closes its per-grant
    /// events with one `AllGrantsRevoked`.
    pub fully_revoked_peers: BTreeSet<String>,
    /// Peers whose whitelist entry this removal removes.
    pub whitelist_lost_peers: BTreeSet<String>,
}

// ── Held trust ───────────────────────────────────────────────────────────────

/// The incoming trust rows this node holds, keyed the way `RegistryDiscovery`
/// reads them: `trust:{granter}:{us}`.
///
/// A trust revocation is meaningful only on such a row, and only for a Space the
/// row names. Anywhere else `SpaceTrustRevoked` deletes an entry that is not
/// there, so the removal of it changes nothing on this node.
#[derive(Debug, Clone)]
pub struct HeldTrustGrants {
    our_node_id: String,
    grants: BTreeSet<(String, String)>,
}

impl HeldTrustGrants {
    /// No incoming trust rows — what an owner holds for a peer it granted access
    /// to: the owner never joins its own Space, so it never records the peer's
    /// grant back.
    pub fn none(our_node_id: impl Into<String>) -> Self {
        Self {
            our_node_id: our_node_id.into(),
            grants: BTreeSet::new(),
        }
    }

    pub fn from_rows(
        our_node_id: impl Into<String>,
        rows: impl IntoIterator<Item = TrustStateCacheRow>,
    ) -> Self {
        let our_node_id = our_node_id.into();
        let suffix = format!(":{our_node_id}");
        let mut grants = BTreeSet::new();
        for row in rows {
            let Some(granter) = row.stream_id.strip_prefix("trust:") else {
                continue;
            };
            let Some(granter) = granter.strip_suffix(&suffix) else {
                continue;
            };
            for space_id in row.state.grants.keys() {
                grants.insert((granter.to_owned(), space_id.clone()));
            }
        }
        Self {
            our_node_id,
            grants,
        }
    }

    /// Read every trust row this node holds.
    pub async fn load(state: &AppState) -> Result<Self, AppError> {
        let rows = state
            .ticket_store
            .list_all_trust_state_cache_rows()
            .await
            .map_err(|e| AppError::internal(format!("trust projection failed: {e}")))?;
        Ok(Self::from_rows(state.our_node_id.clone(), rows))
    }

    /// Whether this node holds `granter`'s trust grant for `space_id`.
    pub fn holds(&self, granter: &str, space_id: &str) -> bool {
        self.grants
            .contains(&(granter.to_owned(), space_id.to_owned()))
    }
}

// ── Event set ────────────────────────────────────────────────────────────────

/// The events a removal produces, in emission order.
///
/// `GrantRevoked` per grant, then one `SpaceTrustRevoked` per grant whose
/// provider trust row this node holds, then one `ReadSyncStopped` per stopped
/// share, then `AllGrantsRevoked` and `WhitelistRevoked` per affected peer.
pub fn events_for_grant_removal(
    removal: &GrantRemoval,
    held_trust: &HeldTrustGrants,
) -> Vec<DomainEvent> {
    let mut events = Vec::with_capacity(
        removal.grants.len() * 2
            + removal.stopped_shares.len()
            + removal.fully_revoked_peers.len()
            + removal.whitelist_lost_peers.len(),
    );

    for grant in &removal.grants {
        events.push(peer_event(
            &grant.node_id,
            PeerEvent::GrantRevoked {
                node_id: grant.node_id.clone(),
                share_id: grant.share_id.clone(),
            },
        ));
    }

    // A grant removal revokes trust only where this node holds the provider's
    // row: on a Space this node owns there is no such row, and the peer keeps
    // dialling us either way (AUTH-041).
    for grant in &removal.grants {
        if !held_trust.holds(&grant.node_id, &grant.share_id) {
            continue;
        }
        events.push(trust_event(
            format!("{}:{}", grant.node_id, held_trust.our_node_id),
            TrustEvent::SpaceTrustRevoked {
                granter_node_id: grant.node_id.clone(),
                grantee_node_id: held_trust.our_node_id.clone(),
                space_id: grant.share_id.clone(),
            },
        ));
    }

    for share_id in &removal.stopped_shares {
        events.push(sync_event(
            share_id,
            SyncEvent::ReadSyncStopped {
                share_id: share_id.clone(),
            },
        ));
    }

    for node_id in &removal.fully_revoked_peers {
        events.push(peer_event(
            node_id,
            PeerEvent::AllGrantsRevoked {
                node_id: node_id.clone(),
            },
        ));
    }

    for node_id in &removal.whitelist_lost_peers {
        events.push(peer_event(
            node_id,
            PeerEvent::WhitelistRevoked {
                node_id: node_id.clone(),
            },
        ));
    }

    events
}

// ── Issued edges ─────────────────────────────────────────────────────────────

/// One `EdgeRevoked` per live re-share edge this node issued toward a removed
/// grantee for the grant's Space.
///
/// A re-share edge is the only admission gate on write forwarding (AUTH-034),
/// so a grant removal that left it live would keep admitting the revoked peer's
/// operations into this node's mirror domain and, where this node holds write
/// access upstream, into the shared namespace (AUTH-036). The edges are
/// resolved before the batch is written, so `EdgeRevoked` lands in the same
/// append as the `GrantRevoked` that caused it (AUTH-043).
///
/// An unreadable edge projection yields no edge events instead of failing the
/// revocation: admission reads the same projection and fails closed on it
/// (AUTH-034), so the peer cannot write either way, while a failed grant
/// removal would leave its access in place.
async fn edge_revocations(state: &AppState, removal: &GrantRemoval) -> Vec<DomainEvent> {
    if removal.grants.is_empty() {
        return Vec::new();
    }
    let edges = match state.ticket_store.edge_state().await {
        Ok(edges) => edges,
        Err(err) => {
            tracing::warn!(error = %err, "edge projection failed; no edge revocations derived");
            return Vec::new();
        }
    };

    let mut revoked = BTreeSet::new();
    let mut events = Vec::new();
    for grant in &removal.grants {
        for edge in edges.edges_toward(&grant.share_id, &grant.node_id) {
            if !revoked.insert(edge.edge_id.clone()) {
                continue;
            }
            events.push(edge_event(
                &edge.edge_id,
                EdgeEvent::EdgeRevoked {
                    edge_id: edge.edge_id.clone(),
                },
            ));
        }
    }
    events
}

// ── Side effects ─────────────────────────────────────────────────────────────

/// Run a removal's post-emit side effects in the order they must run: the
/// read-sync tasks stop first, then the whitelist and transport state follow.
///
/// `AuthHook::disconnect_peer` is a no-op in Open mode (AUTH-022), so the call
/// is unconditional here and only acts on a Strict-mode node.
pub async fn apply_side_effects(state: &AppState, removal: &GrantRemoval) {
    for share_id in &removal.stopped_shares {
        if let Ok(doc_id) = SpaceId::from_str(share_id) {
            let _ = state.read_sync.stop_doc(&doc_id).await;
        }
    }

    for node_id in &removal.whitelist_lost_peers {
        if let Ok(peer_id) = iroh::EndpointId::from_str(node_id) {
            state.auth.revoke(peer_id);
            state.auth.disconnect_peer(&peer_id);
        }
    }
}

/// One revoked grant whose record this node holds, with the second its deny
/// entry may be pruned at.
struct GrantClosure {
    grant_id: String,
    key: [u8; 16],
    node_id: String,
    share_id: String,
    prune_at: u64,
}

/// The grant closures a removal produces on this node.
///
/// A grant with no record (created before the mount) has no window and no deny
/// entry to write. The prune time is the last issued window's expiry plus the
/// clock-skew allowance, because the verifier accepts a window until then.
async fn grant_closures(state: &AppState, removal: &GrantRemoval) -> Vec<GrantClosure> {
    let now = crate::services::window_service::now_secs();
    let skew = state.config.space_skew_secs;
    let mut closures = Vec::new();
    for grant in &removal.grants {
        let Ok(Some(projected)) = state
            .ticket_store
            .projected_active_peer_grant_for_node_share(&grant.node_id, &grant.share_id)
            .await
        else {
            continue;
        };
        let Some(key) = crate::store::window_store::grant_key(&projected.grant_id) else {
            continue;
        };
        let record = state
            .ticket_store
            .materialize_grant(&projected.grant_id)
            .await
            .ok()
            .flatten();
        if record
            .as_ref()
            .is_some_and(|record| record.state.is_closed())
        {
            continue;
        }
        let prune_at = record
            .as_ref()
            .and_then(|record| record.state.last_expiry())
            .map(|expiry| expiry.saturating_add(skew))
            .unwrap_or_else(|| now.saturating_add(skew));
        closures.push(GrantClosure {
            grant_id: projected.grant_id,
            key,
            node_id: grant.node_id.clone(),
            share_id: grant.share_id.clone(),
            prune_at,
        });
    }
    closures
}

/// Emit a removal's events and run its side effects.
///
/// `caller_events` are the path's own domain events — a ticket revoked, an
/// entitlement expired, a Space's watcher stopped. They precede the derived
/// revocation events in the same append, so one path's whole cascade is one
/// atomic write.
///
/// The derived set covers the re-share edges this node issued toward a removed
/// grantee (AUTH-043) as well as the grant, trust, sync and whitelist events, so
/// every revocation path closes the write channel by construction rather than
/// by remembering to.
pub async fn revoke_grants(
    state: &AppState,
    removal: &GrantRemoval,
    caller_events: Vec<DomainEvent>,
) -> Result<(), AppError> {
    let held_trust = HeldTrustGrants::load(state).await?;
    let mut events = caller_events;
    events.extend(events_for_grant_removal(removal, &held_trust));
    events.extend(edge_revocations(state, removal).await);

    // Serialize v2 sequencing for every Space this removal touches, in a
    // deterministic order, for the whole append and cache update.
    let mut v2_space_ids: Vec<String> = removal
        .grants
        .iter()
        .map(|grant| grant.share_id.clone())
        .filter(|share_id| state.space_v2.is_v2(share_id))
        .collect();
    v2_space_ids.sort();
    v2_space_ids.dedup();
    let mut v2_guards = Vec::with_capacity(v2_space_ids.len());
    for space_id in &v2_space_ids {
        v2_guards.push(state.space_v2.lock_sequencer(space_id).await);
    }
    let _ = &v2_guards;

    // Owned v2 Spaces: a Read-revocation rotates the key epoch and its head
    // lands in this same append as the grant's deny entry (AUTH-050).
    let (v2_events, v2_updates, _v2_tags) =
        crate::services::space_v2::SpaceV2Service::revocation_events(state, removal)
            .await
            .map_err(|e| {
                AppError::internal(format!("failed to prepare v2 revocation events: {e}"))
            })?;
    events.extend(v2_events);

    // The grant record closes in the same batch as the `GrantRevoked` that
    // caused it, so the deny entry can never trail the event.
    let closures = grant_closures(state, removal).await;
    for closure in &closures {
        events.push(crate::services::window_service::grant_event(
            &closure.grant_id,
            crate::domain::grant_reducer::GrantEvent::Closed {
                prune_at: closure.prune_at,
            },
        ));
    }

    if let Err(err) = emit_strict(&state.ticket_store, &events).await {
        for (space_id, _updates, rotation) in &v2_updates {
            if let Some(apply) = rotation {
                let _ = state
                    .space_v2
                    .keys
                    .remove_epoch_key(space_id, apply.page_set.key_epoch);
            }
        }
        return Err(AppError::internal(format!(
            "failed to persist revocation events: {err}"
        )));
    }

    for (space_id, updates, rotation) in v2_updates {
        state.space_v2.apply_projected_events(&space_id, &updates);
        if let Some(apply) = rotation {
            state.space_v2.apply_rotation(&space_id, apply);
        }
    }

    let now = crate::services::window_service::now_secs();
    for closure in &closures {
        state.deny_snapshot.close_grant(
            closure.key,
            &closure.node_id,
            &closure.share_id,
            closure.prune_at,
        );
    }
    state.deny_snapshot.prune_expired(now);

    apply_side_effects(state, removal).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::trust_reducer::{TrustCaps, TrustState};
    use std::collections::HashMap;

    const US: &str = "our-node";
    const PEER: &str = "peer-node";
    const SPACE: &str = "space-1";

    fn trust_row(granter: &str, grantee: &str, spaces: &[&str]) -> TrustStateCacheRow {
        let grants = spaces
            .iter()
            .map(|space_id| {
                (
                    (*space_id).to_owned(),
                    crate::domain::trust_reducer::TrustGrant {
                        capabilities: TrustCaps {
                            can_discover: true,
                            can_sync_from: true,
                        },
                        bundle_id: None,
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        TrustStateCacheRow {
            stream_id: format!("trust:{granter}:{grantee}"),
            state: TrustState {
                grants,
                include_in_new_spaces: false,
            },
            state_json: String::new(),
            last_sequence: 0,
            updated_at: String::new(),
        }
    }

    fn event_types(events: &[DomainEvent]) -> Vec<&'static str> {
        events.iter().map(DomainEvent::event_type).collect()
    }

    /// The joiner side: this node holds the provider's trust row for the Space,
    /// so removing the grant also revokes that trust grant — otherwise the
    /// provider stays in the fetch's provider set and keeps being dialled.
    #[test]
    fn events_for_grant_removal_joiner_side_emits_space_trust_revoked() {
        let held = HeldTrustGrants::from_rows(US, [trust_row(PEER, US, &[SPACE])]);
        let removal = GrantRemoval {
            grants: vec![RevokedGrant {
                node_id: PEER.to_owned(),
                share_id: SPACE.to_owned(),
            }],
            stopped_shares: [SPACE.to_owned()].into(),
            fully_revoked_peers: BTreeSet::new(),
            whitelist_lost_peers: [PEER.to_owned()].into(),
        };

        let events = events_for_grant_removal(&removal, &held);

        assert_eq!(
            event_types(&events),
            vec![
                "GrantRevoked",
                "SpaceTrustRevoked",
                "ReadSyncStopped",
                "PeerWhitelistRevoked",
            ],
            "a removal on a held trust row must revoke that row"
        );
        assert_eq!(
            events[1].stream_id(),
            format!("trust:{PEER}:{US}"),
            "the trust event names the row this node holds"
        );
    }

    /// The owner side: this node owns the Space and never joined it, so it holds
    /// no trust row for the peer and the same removal produces no trust event.
    #[test]
    fn events_for_grant_removal_owner_side_emits_no_space_trust_revoked() {
        let held = HeldTrustGrants::none(US);
        let removal = GrantRemoval {
            grants: vec![RevokedGrant {
                node_id: PEER.to_owned(),
                share_id: SPACE.to_owned(),
            }],
            stopped_shares: [SPACE.to_owned()].into(),
            fully_revoked_peers: BTreeSet::new(),
            whitelist_lost_peers: [PEER.to_owned()].into(),
        };

        let events = events_for_grant_removal(&removal, &held);

        assert_eq!(
            event_types(&events),
            vec!["GrantRevoked", "ReadSyncStopped", "PeerWhitelistRevoked"],
            "an owner holds no trust row for a peer, so no trust event exists to emit"
        );
    }
}
