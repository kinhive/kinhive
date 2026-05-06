//! Peer service: business logic for peer listing, revocation, and grant management.
//!
//! Extracted from `peer_api.rs` handlers. No HTTP types — accepts `&AppState`
//! and returns domain `Result<T, AppError>`.

use std::str::FromStr;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::error::AppError;
use crate::peer_grant_store::GrantCapability;

// ── Domain result types ──────────────────────────────────────────────────────

/// Result of a full peer revocation (all grants + whitelist + trust).
pub struct PeerRevocationResult {
    pub revoked: bool,
    pub grants_removed: usize,
    pub whitelist_removed: bool,
    pub trust_removed: bool,
}

// ── Service functions ────────────────────────────────────────────────────────

/// Fully revoke a peer: remove from trusted peers, revoke all grants, stop
/// affected sync tasks, and remove from the auth whitelist.
pub async fn revoke_peer(
    state: &AppState,
    peer_id_str: &str,
) -> Result<PeerRevocationResult, AppError> {
    let peer_id = iroh::EndpointId::from_str(peer_id_str)
        .map_err(|_| AppError::bad_request("invalid peer id"))?;

    // Collect the shares this peer has grants on before removing them,
    // so we can stop their sync tasks.
    let affected_shares: Vec<String> = state
        .ticket_store
        .list_grants_for_node(peer_id_str)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|g| g.share_id)
        .collect();

    let trust_removed = state
        .trusted_peers
        .remove(peer_id)
        .await
        .map_err(|e| AppError::internal(format!("failed to revoke trusted peer: {e}")))?;

    let grants_removed = state
        .ticket_store
        .revoke_peer_grants(peer_id_str)
        .await
        .unwrap_or(0);

    let whitelist_removed = state.auth.revoke(peer_id);
    let revoked = trust_removed || grants_removed > 0 || whitelist_removed;

    // Stop read-sync tasks for all affected shares.
    for share_id in &affected_shares {
        if let Ok(doc_id) = iroh_docs::NamespaceId::from_str(share_id)
            && state.read_sync.stop_doc(&doc_id).await
        {
            println!(
                "[revoke] Stopped read-sync task for share {} after revoking peer {}",
                share_id, peer_id_str
            );
        }
    }

    if revoked {
        state
            .record_activity(
                ActivityEventKind::PeerRevoked,
                format!("Revoked peer {peer_id_str}"),
                None,
                Some(peer_id_str.to_owned()),
                None,
            )
            .await;

        // ── Dual-write: emit peer revocation events ──────────────────────
        {
            use crate::domain::event_emitter::{emit, peer_event};
            use crate::domain::peer_reducer::PeerEvent;

            let mut events: Vec<_> = affected_shares
                .iter()
                .map(|share_id| {
                    peer_event(
                        peer_id_str,
                        PeerEvent::GrantRevoked {
                            node_id: peer_id_str.to_owned(),
                            share_id: share_id.clone(),
                        },
                    )
                })
                .collect();

            // Emit sync stop events for affected shares
            for share_id in &affected_shares {
                events.push(crate::domain::event_emitter::sync_event(
                    share_id,
                    crate::domain::sync_reducer::SyncEvent::ReadSyncStopped {
                        share_id: share_id.clone(),
                    },
                ));
            }

            events.push(peer_event(
                peer_id_str,
                PeerEvent::AllGrantsRevoked {
                    node_id: peer_id_str.to_owned(),
                },
            ));

            if whitelist_removed {
                events.push(peer_event(
                    peer_id_str,
                    PeerEvent::WhitelistRevoked {
                        node_id: peer_id_str.to_owned(),
                    },
                ));
            }

            if trust_removed {
                events.push(peer_event(
                    peer_id_str,
                    PeerEvent::TrustRemoved {
                        node_id: peer_id_str.to_owned(),
                    },
                ));
            }

            emit(&state.ticket_store, &events).await;
        }
    }

    Ok(PeerRevocationResult {
        revoked,
        grants_removed,
        whitelist_removed,
        trust_removed,
    })
}

/// Revoke a peer's grant for a single share. If the peer has no remaining
/// grants on any share, also remove them from the auth whitelist.
///
/// Additionally stops any active read-sync background task for the affected
/// share so that no further entries are applied from the revoked peer.
pub async fn revoke_peer_share(
    state: &AppState,
    peer_id_str: &str,
    share_id: &str,
) -> Result<bool, AppError> {
    let removed = state
        .ticket_store
        .revoke_peer_share_grant(peer_id_str, share_id)
        .await
        .map_err(|e| AppError::internal(format!("revoke failed: {e}")))?;

    if removed {
        // Abort the read-sync background task for this share so no further
        // entries are applied from the revoked peer.
        let mut sync_stopped = false;
        if let Ok(doc_id) = iroh_docs::NamespaceId::from_str(share_id)
            && state.read_sync.stop_doc(&doc_id).await
        {
            sync_stopped = true;
            println!(
                "[revoke] Stopped read-sync task for share {} after revoking peer {}",
                share_id, peer_id_str
            );
        }

        // If the peer has no remaining grants on any share, also drop them from
        // the QUIC whitelist so the transport layer rejects future connections in
        // Strict mode.
        let remaining = state
            .ticket_store
            .list_grants_for_node(peer_id_str)
            .await
            .unwrap_or_default();
        let whitelist_revoked = if remaining.is_empty()
            && let Ok(id) = iroh::EndpointId::from_str(peer_id_str)
        {
            state.auth.revoke(id);
            true
        } else {
            false
        };

        // ── Dual-write: emit grant revoked event ─────────────────────────
        {
            use crate::domain::event_emitter::{emit, peer_event};
            use crate::domain::peer_reducer::PeerEvent;

            let mut events = vec![peer_event(
                peer_id_str,
                PeerEvent::GrantRevoked {
                    node_id: peer_id_str.to_owned(),
                    share_id: share_id.to_owned(),
                },
            )];

            if sync_stopped {
                events.push(crate::domain::event_emitter::sync_event(
                    share_id,
                    crate::domain::sync_reducer::SyncEvent::ReadSyncStopped {
                        share_id: share_id.to_owned(),
                    },
                ));
            }

            if whitelist_revoked {
                events.push(peer_event(
                    peer_id_str,
                    PeerEvent::WhitelistRevoked {
                        node_id: peer_id_str.to_owned(),
                    },
                ));
            }

            emit(&state.ticket_store, &events).await;
        }
    }

    Ok(removed)
}

/// Update the capability of an existing peer grant.
pub async fn update_peer_grant(
    state: &AppState,
    peer_id: &str,
    share_id: &str,
    capability: GrantCapability,
) -> Result<crate::peer_grant_store::StoredPeerGrant, AppError> {
    state
        .ticket_store
        .update_grant_capability(peer_id, share_id, capability)
        .await
        .map_err(|e| AppError::internal(format!("grant update failed: {e}")))?
        .ok_or_else(|| AppError::not_found("no grant found for this peer and share"))
}

/// Run one cycle of periodic authorization enforcement.
///
/// 1. Expires entitlements past their `expires_at` deadline.
/// 2. Finds peer grants linked to newly-expired entitlements.
/// 3. Cascades: remove grants, stop sync tasks, remove from whitelist.
/// 4. Records `EntitlementExpired` activity events.
///
/// Returns the number of grants that were cascade-removed.
pub async fn enforce_authorization_once(state: &AppState) -> usize {
    // Step 1: expire due entitlements, getting back which ones were expired.
    let expired_ent_ids = match state
        .ticket_store
        .expire_due_entitlements_returning_ids()
        .await
    {
        Ok(ids) => ids,
        Err(e) => {
            eprintln!("[auth-enforce] Failed to expire entitlements: {e}");
            return 0;
        }
    };

    if expired_ent_ids.is_empty() {
        return 0;
    }

    println!(
        "[auth-enforce] Expired {} entitlements, cascading to grants",
        expired_ent_ids.len()
    );

    // Step 2: find grants linked to those expired entitlements.
    let affected_grants = match state
        .ticket_store
        .list_grants_by_entitlement_ids(&expired_ent_ids)
        .await
    {
        Ok(grants) => grants,
        Err(e) => {
            eprintln!("[auth-enforce] Failed to list grants for expired entitlements: {e}");
            return 0;
        }
    };

    let mut removed_count = 0;
    let mut whitelist_revoked_peers: Vec<String> = Vec::new();
    let mut sync_stopped_shares: Vec<String> = Vec::new();

    // Step 3: cascade — remove each grant, stop sync, clean whitelist.
    for grant in &affected_grants {
        if let Err(e) = state
            .ticket_store
            .revoke_peer_share_grant(&grant.node_id, &grant.share_id)
            .await
        {
            eprintln!(
                "[auth-enforce] Failed to revoke grant for peer={} share={}: {e}",
                grant.node_id, grant.share_id
            );
            continue;
        }
        removed_count += 1;

        // Stop sync task for this share.
        if let Ok(doc_id) = iroh_docs::NamespaceId::from_str(&grant.share_id)
            && state.read_sync.stop_doc(&doc_id).await
        {
            sync_stopped_shares.push(grant.share_id.clone());
        }

        // If no remaining grants for this peer, remove from whitelist.
        let remaining = state
            .ticket_store
            .list_grants_for_node(&grant.node_id)
            .await
            .unwrap_or_default();
        if remaining.is_empty()
            && let Ok(id) = iroh::EndpointId::from_str(&grant.node_id)
        {
            state.auth.revoke(id);
            whitelist_revoked_peers.push(grant.node_id.clone());
        }
    }

    // Step 4: record activity events.
    for ent_id in &expired_ent_ids {
        state
            .record_activity(
                ActivityEventKind::EntitlementExpired,
                format!("Entitlement {ent_id} expired; grants cascade-revoked"),
                None,
                None,
                None,
            )
            .await;
    }

    // Step 5: Determine which tickets had their last entitlement expire.
    let expired_ticket_ids: Vec<String> = {
        let mut ticket_ids = std::collections::HashSet::new();
        for ent_id in &expired_ent_ids {
            if let Ok(Some(ent)) = state.ticket_store.get_entitlement_by_id(ent_id).await {
                ticket_ids.insert(ent.issued_ticket_id.clone());
            }
        }
        ticket_ids.into_iter().collect()
    };
    sync_stopped_shares.sort_unstable();
    sync_stopped_shares.dedup();

    // ── Dual-write: emit expiration and grant revocation events ──────────
    {
        use crate::domain::event_emitter::{emit, peer_event, sync_event, ticket_event};
        use crate::domain::peer_reducer::PeerEvent;
        use crate::domain::sync_reducer::SyncEvent;
        use crate::domain::ticket_reducer::TicketEvent;

        let mut events: Vec<_> = affected_grants
            .iter()
            .map(|grant| {
                peer_event(
                    &grant.node_id,
                    PeerEvent::GrantRevoked {
                        node_id: grant.node_id.clone(),
                        share_id: grant.share_id.clone(),
                    },
                )
            })
            .collect();

        for share_id in &sync_stopped_shares {
            events.push(sync_event(
                share_id,
                SyncEvent::ReadSyncStopped {
                    share_id: share_id.clone(),
                },
            ));
        }

        for peer_id in &whitelist_revoked_peers {
            events.push(peer_event(
                peer_id,
                PeerEvent::WhitelistRevoked {
                    node_id: peer_id.clone(),
                },
            ));
        }

        for tid in &expired_ticket_ids {
            events.push(ticket_event(tid, TicketEvent::Expired));
        }

        if !events.is_empty() {
            emit(&state.ticket_store, &events).await;
        }
    }

    removed_count
}

/// Spawn a background task that periodically runs authorization enforcement.
///
/// Checks every `interval` for expired entitlements and cascades revocation.
pub async fn start_authorization_enforcement_loop(
    state: std::sync::Arc<AppState>,
    interval: std::time::Duration,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let removed = enforce_authorization_once(&state).await;
            if removed > 0 {
                println!("[auth-enforce] Cascade-removed {removed} grants in this cycle");
            }
        }
    })
}
