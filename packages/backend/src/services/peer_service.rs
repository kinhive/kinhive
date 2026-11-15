//! Peer service: business logic for peer listing, revocation, and grant management.
//!
//! Extracted from `peer_api.rs` handlers. No HTTP types — accepts `&AppState`
//! and returns domain `Result<T, AppError>`.

use std::str::FromStr;

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::error::AppError;
use crate::peer_grant_store::GrantCapability;
use crate::ticket_policy::TicketStatus;

// ── Domain result types ──────────────────────────────────────────────────────

/// Result of a full peer revocation (all grants + whitelist).
pub struct PeerRevocationResult {
    pub revoked: bool,
    pub grants_removed: usize,
    pub whitelist_removed: bool,
}

// ── Service functions ────────────────────────────────────────────────────────

/// List all peers that have at least one active grant.
pub async fn list_peers_with_grants(state: &AppState) -> Result<Vec<String>, AppError> {
    state
        .ticket_store
        .list_projected_peers_with_grants()
        .await
        .map_err(|e| AppError::internal(e.to_string()))
}

/// Longest accepted label, counted in characters rather than bytes so a name
/// with diacritics is not cut short.
const MAX_LABEL_CHARS: usize = 64;

/// The name this node gives a device, read from the device's peer stream.
pub async fn peer_label(state: &AppState, peer_id: &str) -> Result<Option<String>, AppError> {
    Ok(state
        .ticket_store
        .load_peer_access_state(peer_id)
        .await
        .map_err(|e| AppError::internal(format!("peer state lookup failed: {e}")))?
        .and_then(|state| state.label))
}

/// Set or clear the local display label for a device.
///
/// The label is local to this node: it is appended to the device's own peer
/// stream and never travels on the wire.
pub async fn set_peer_label(
    state: &AppState,
    peer_id_str: &str,
    label: Option<String>,
) -> Result<Option<String>, AppError> {
    iroh::EndpointId::from_str(peer_id_str)
        .map_err(|_| AppError::bad_request("invalid peer id"))?;

    let label = label
        .as_deref()
        .map(normalize_label)
        .transpose()?
        .map(str::to_owned);

    crate::store::event_emitter::emit_one_strict(
        &state.ticket_store,
        crate::store::event_emitter::peer_event(
            peer_id_str,
            crate::domain::peer_reducer::PeerEvent::Labelled {
                label: label.clone(),
            },
        ),
    )
    .await
    .map_err(|e| AppError::internal(format!("peer label update failed: {e}")))?;

    Ok(label)
}

/// Trim a label and refuse one that is empty, over-long or carries a control
/// character. The stored value is the trimmed one.
fn normalize_label(raw: &str) -> Result<&str, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_LABEL_CHARS {
        return Err(AppError::bad_request("label must be 1-64 characters"));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(AppError::bad_request(
            "label must not contain control characters",
        ));
    }
    Ok(trimmed)
}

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
    let affected_grants = state
        .ticket_store
        .projected_peer_grants_for_node(peer_id_str)
        .await
        .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;
    let affected_shares: Vec<String> = affected_grants
        .into_iter()
        .map(|grant| grant.share_id)
        .collect();

    let peer_state = state
        .ticket_store
        .load_peer_access_state(peer_id_str)
        .await
        .ok()
        .flatten();
    let grants_removed = affected_shares.len();
    let whitelist_removed = peer_state.is_some_and(|peer_state| peer_state.whitelisted);
    let revoked = grants_removed > 0 || whitelist_removed;

    if revoked {
        use crate::domain::peer_reducer::PeerEvent;
        use crate::domain::sync_reducer::SyncEvent;
        use crate::domain::trust_reducer::TrustEvent;
        use crate::store::event_emitter::{emit_strict, peer_event, sync_event, trust_event};

        let our_node_id = state.our_node_id.clone();

        let mut events: Vec<_> = affected_shares
            .iter()
            .flat_map(|share_id| {
                vec![
                    peer_event(
                        peer_id_str,
                        PeerEvent::GrantRevoked {
                            node_id: peer_id_str.to_owned(),
                            share_id: share_id.clone(),
                        },
                    ),
                    // Per-space directional trust: revoke the provider's trust
                    // grant for this space.
                    trust_event(
                        format!("{peer_id_str}:{our_node_id}"),
                        TrustEvent::SpaceTrustRevoked {
                            granter_node_id: peer_id_str.to_owned(),
                            grantee_node_id: our_node_id.clone(),
                            space_id: share_id.clone(),
                        },
                    ),
                ]
            })
            .collect();
        for share_id in &affected_shares {
            events.push(sync_event(
                share_id,
                SyncEvent::ReadSyncStopped {
                    share_id: share_id.clone(),
                },
            ));
        }
        if grants_removed > 0 {
            events.push(peer_event(
                peer_id_str,
                PeerEvent::AllGrantsRevoked {
                    node_id: peer_id_str.to_owned(),
                },
            ));
        }
        if whitelist_removed {
            events.push(peer_event(
                peer_id_str,
                PeerEvent::WhitelistRevoked {
                    node_id: peer_id_str.to_owned(),
                },
            ));
        }
        emit_strict(&state.ticket_store, &events)
            .await
            .map_err(|e| AppError::internal(format!("failed to revoke peer events: {e}")))?;

        for share_id in &affected_shares {
            if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id) {
                let _ = state.read_sync.stop_doc(&doc_id).await;
            }
        }
        if whitelist_removed {
            state.auth.revoke(peer_id);
            // Actively disconnect the revoked peer's QUIC connections.
            state.auth.disconnect_peer(&peer_id);
        }

        state
            .record_activity(
                ActivityEventKind::PeerRevoked,
                format!("Revoked peer {peer_id_str}"),
                None,
                Some(peer_id_str.to_owned()),
                None,
            )
            .await;
    }

    Ok(PeerRevocationResult {
        revoked,
        grants_removed,
        whitelist_removed,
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
        .projected_active_peer_grant_for_node_share(peer_id_str, share_id)
        .await
        .map_err(|e| AppError::internal(format!("grant lookup failed: {e}")))?
        .is_some();

    if removed {
        let remaining = state
            .ticket_store
            .projected_peer_grants_for_node(peer_id_str)
            .await
            .map_err(|e| AppError::internal(format!("peer grant projection failed: {e}")))?;
        let whitelist_revoked = remaining.iter().all(|grant| grant.share_id == share_id)
            && state
                .ticket_store
                .load_peer_access_state(peer_id_str)
                .await
                .ok()
                .flatten()
                .is_some_and(|peer_state| peer_state.whitelisted);

        use crate::domain::peer_reducer::PeerEvent;
        use crate::domain::sync_reducer::SyncEvent;
        use crate::domain::trust_reducer::TrustEvent;
        use crate::store::event_emitter::{emit_strict, peer_event, sync_event, trust_event};

        let our_node_id = state.our_node_id.clone();
        let mut events = vec![
            peer_event(
                peer_id_str,
                PeerEvent::GrantRevoked {
                    node_id: peer_id_str.to_owned(),
                    share_id: share_id.to_owned(),
                },
            ),
            // Per-space directional trust: the trust row is keyed by Space, so
            // removing this Space's grant revokes the provider's trust for it
            // even when the peer keeps grants on other Spaces.
            trust_event(
                format!("{peer_id_str}:{our_node_id}"),
                TrustEvent::SpaceTrustRevoked {
                    granter_node_id: peer_id_str.to_owned(),
                    grantee_node_id: our_node_id,
                    space_id: share_id.to_owned(),
                },
            ),
        ];
        events.push(sync_event(
            share_id,
            SyncEvent::ReadSyncStopped {
                share_id: share_id.to_owned(),
            },
        ));
        if whitelist_revoked {
            events.push(peer_event(
                peer_id_str,
                PeerEvent::WhitelistRevoked {
                    node_id: peer_id_str.to_owned(),
                },
            ));
        }
        emit_strict(&state.ticket_store, &events)
            .await
            .map_err(|e| AppError::internal(format!("failed to revoke peer-share events: {e}")))?;

        if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id) {
            let _ = state.read_sync.stop_doc(&doc_id).await;
        }
        if whitelist_revoked && let Ok(id) = iroh::EndpointId::from_str(peer_id_str) {
            state.auth.revoke(id);
            // Actively disconnect the revoked peer's QUIC connections.
            state.auth.disconnect_peer(&id);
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
    let existing = state
        .ticket_store
        .projected_active_peer_grant_for_node_share(peer_id, share_id)
        .await
        .map_err(|e| AppError::internal(format!("grant lookup failed: {e}")))?
        .ok_or_else(|| AppError::not_found("no grant found for this peer and share"))?;

    crate::store::event_emitter::emit_one_strict(
        &state.ticket_store,
        crate::store::event_emitter::peer_event(
            peer_id,
            crate::domain::peer_reducer::PeerEvent::GrantCreated {
                node_id: peer_id.to_owned(),
                share_id: share_id.to_owned(),
                capability: match capability {
                    GrantCapability::Read => "Read".to_string(),
                    GrantCapability::Write => "Write".to_string(),
                },
                entitlement_id: existing.granted_via_entitlement_id.clone(),
            },
        ),
    )
    .await
    .map_err(|e| AppError::internal(format!("grant update failed: {e}")))?;

    state
        .ticket_store
        .projected_active_peer_grant_for_node_share(peer_id, share_id)
        .await
        .map_err(|e| AppError::internal(format!("grant refresh failed: {e}")))?
        .ok_or_else(|| AppError::not_found("no grant found for this peer and share"))
}

/// Whether an entitlement's access window has elapsed.
///
/// The entitlement's own deadline and the ticket's deadline are the same clock
/// for invites; either one having passed means the access is over. A lapsed
/// link deadline is deliberately not part of this check: an unredeemed link
/// expiring revokes nothing.
fn access_deadline_lapsed(
    ticket: &crate::store::ticket_store::StoredIssuedTicket,
    entitlement: &crate::entitlement_store::StoredEntitlement,
) -> bool {
    let lapsed = |deadline: Option<&str>| {
        deadline
            .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
            .is_some_and(|deadline| chrono::Utc::now() >= deadline)
    };
    lapsed(entitlement.expires_at.as_deref()) || lapsed(ticket.expires_at.as_deref())
}

/// Whether an entitlement's Cedar policy still allows access at `now_ts`.
///
/// `None` means the entitlement carries no policy text at all; the sweep reads
/// that as "nothing to expire" rather than as a denial.
fn cedar_access_valid(
    state: &AppState,
    share_id: &str,
    entitlement: &crate::entitlement_store::StoredEntitlement,
    now_ts: i64,
) -> Option<bool> {
    entitlement.cedar_policy.as_ref().map(|cedar_policy| {
        state
            .policy_engine
            .evaluate_entitlement_validity(
                &entitlement.entitlement_id,
                share_id,
                cedar_policy,
                now_ts,
            )
            .allowed
    })
}

/// Run one cycle of periodic authorization enforcement.
///
/// 1. Expires entitlements past their `expires_at` deadline.
/// 2. Re-evaluates Cedar policies for entitlements that still serve a grantee
///    (`claimed`, or `pending` but node-bound) with `currentTimestamp`.
/// 3. Finds peer grants linked to newly-expired/denied entitlements.
/// 4. Cascades: remove grants, stop sync tasks, remove from whitelist.
/// 5. Records `EntitlementExpired` activity events and marks each swept
///    entitlement terminal (`EntitlementExpired` ticket event), so later
///    cycles skip it entirely.
///
/// Entitlements whose expiry a previous sweep already processed produce no
/// log line, no activity event, and no cascade work.
///
/// Returns the number of grants that were cascade-removed.
pub async fn enforce_authorization_once(state: &AppState) -> usize {
    let tickets = match state.ticket_store.list_projected_issued_tickets().await {
        Ok(tickets) => tickets,
        Err(e) => {
            tracing::error!(error = %e, "failed to list projected tickets");
            return 0;
        }
    };

    let now_ts = chrono::Utc::now().timestamp();
    let mut expired_entitlements: Vec<(String, String)> = Vec::new();
    let mut expired_ticket_ids = Vec::new();
    for ticket in &tickets {
        let entitlements = match state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket.id)
            .await
        {
            Ok(entitlements) => entitlements,
            Err(e) => {
                tracing::error!(error = %e, ticket_id = %ticket.id, "failed to project entitlements for ticket");
                continue;
            }
        };
        let mut has_expired = false;
        let mut all_expired = !entitlements.is_empty();
        for entitlement in &entitlements {
            if entitlement.status == TicketStatus::Expired {
                // A lapsed link deadline is derived state: it is read as expired
                // but writes nothing and cascades to nothing. Only an elapsed
                // access window expires the entitlement and its grants.
                if !access_deadline_lapsed(ticket, entitlement) {
                    all_expired = false;
                } else {
                    has_expired = true;
                    if !entitlement.expiry_cascade_done {
                        expired_entitlements
                            .push((ticket.id.clone(), entitlement.entitlement_id.clone()));
                    }
                }
                continue;
            }

            // Every entitlement that still serves a grantee is re-judged against
            // its Cedar window: an `expires_after` window lives only in the
            // policy text and never lands in `expires_at`, so the projection
            // cannot expire a bound row on its own. Grant lifetime follows
            // temporal validity only — use-count exhaustion gates new joins at
            // claim time and must not be misread as expiry (it would kill an
            // active sync), which is why a bound but not yet exhausted
            // (`pending`) entitlement is judged exactly like a claimed one.
            let serves_grantee = entitlement.status == TicketStatus::Claimed
                || (entitlement.status == TicketStatus::Pending
                    && entitlement.grantee_node_id.is_some());
            if serves_grantee
                && cedar_access_valid(state, &ticket.share_id, entitlement, now_ts) == Some(false)
            {
                has_expired = true;
                if !entitlement.expiry_cascade_done {
                    expired_entitlements
                        .push((ticket.id.clone(), entitlement.entitlement_id.clone()));
                }
            } else {
                all_expired = false;
            }
        }
        if has_expired && all_expired && ticket.status == TicketStatus::Pending {
            expired_ticket_ids.push(ticket.id.clone());
        }
    }

    expired_entitlements.sort();
    expired_entitlements.dedup();
    expired_ticket_ids.sort();
    expired_ticket_ids.dedup();

    if expired_entitlements.is_empty() {
        return 0;
    }

    tracing::info!(
        expired_count = expired_entitlements.len(),
        "expired entitlements, cascading to grants"
    );

    let expired_ent_ids: Vec<String> = expired_entitlements
        .iter()
        .map(|(_, entitlement_id)| entitlement_id.clone())
        .collect();

    // Step 2: find grants linked to those expired entitlements.
    let affected_grants = match state
        .ticket_store
        .projected_peer_grants_by_entitlement_ids(&expired_ent_ids)
        .await
    {
        Ok(grants) => grants,
        Err(e) => {
            tracing::error!(error = %e, "failed to list grants for expired entitlements");
            return 0;
        }
    };

    let removed_count = affected_grants.len();
    let mut whitelist_revoked_peers = std::collections::BTreeSet::new();
    let mut sync_stopped_shares = std::collections::BTreeSet::new();

    for grant in &affected_grants {
        let remaining = state
            .ticket_store
            .projected_peer_grants_for_node(&grant.node_id)
            .await
            .unwrap_or_default();
        sync_stopped_shares.insert(grant.share_id.clone());
        let has_other_grants = remaining.iter().any(|existing| {
            !(existing.node_id == grant.node_id && existing.share_id == grant.share_id)
        });
        if !has_other_grants {
            whitelist_revoked_peers.insert(grant.node_id.clone());
        }
    }

    use crate::domain::peer_reducer::PeerEvent;
    use crate::domain::sync_reducer::SyncEvent;
    use crate::domain::ticket_reducer::TicketEvent;
    use crate::store::event_emitter::{emit_strict, peer_event, sync_event, ticket_event};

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
    for (ticket_id, entitlement_id) in &expired_entitlements {
        events.push(ticket_event(
            ticket_id,
            TicketEvent::EntitlementExpired {
                entitlement_id: entitlement_id.clone(),
            },
        ));
    }
    for ticket_id in &expired_ticket_ids {
        events.push(ticket_event(ticket_id, TicketEvent::Expired));
    }
    if !events.is_empty()
        && let Err(e) = emit_strict(&state.ticket_store, &events).await
    {
        tracing::error!(error = %e, "failed to persist expiration events");
        return 0;
    }

    // Step 4: record activity events (after the events above are persisted, so
    // a retried sweep cannot duplicate an activity entry).
    for (_, ent_id) in &expired_entitlements {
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

    for share_id in &sync_stopped_shares {
        if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id) {
            let _ = state.read_sync.stop_doc(&doc_id).await;
        }
    }
    for peer_id in &whitelist_revoked_peers {
        if let Ok(id) = iroh::EndpointId::from_str(peer_id) {
            state.auth.revoke(id);
            // Actively disconnect expired peer's QUIC connections.
            state.auth.disconnect_peer(&id);
        }
    }

    removed_count
}

/// Spawn a background task that enforces authorization based on entitlement deadlines.
///
/// Instead of polling at a fixed interval, this task sleeps until the next entitlement
/// expiry deadline. A fallback sweep ensures correctness despite clock drift or missed
/// notifications. The task is woken immediately via `expiry_notify` when new entitlements
/// with deadlines are created.
pub async fn start_authorization_enforcement_loop(
    state: std::sync::Arc<AppState>,
    fallback_interval: std::time::Duration,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            // Determine sleep duration: min(next_expiry - now, fallback_interval)
            let sleep_dur = match state.ticket_store.next_entitlement_expiry().await {
                Ok(Some(deadline)) => {
                    let now = chrono::Utc::now();
                    if deadline <= now {
                        // Already past deadline — enforce immediately.
                        std::time::Duration::ZERO
                    } else {
                        let until = (deadline - now).to_std().unwrap_or(fallback_interval);
                        until.min(fallback_interval)
                    }
                }
                _ => fallback_interval,
            };

            // Wait for either the deadline or a notification of new entitlements.
            if sleep_dur > std::time::Duration::ZERO {
                tokio::select! {
                    _ = tokio::time::sleep(sleep_dur) => {}
                    _ = state.expiry_notify.notified() => {}
                }
            }

            let removed = enforce_authorization_once(&state).await;
            if removed > 0 {
                tracing::info!(removed, "cascade-removed grants in enforcement cycle");
            }
        }
    })
}
