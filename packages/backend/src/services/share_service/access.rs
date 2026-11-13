//! Per-cycle authorization gate for the mirror sync loop.

use std::str::FromStr;
use std::time::Duration;

use crate::AppState;
use crate::ticket_policy::TicketStatus;

/// Check if this node still has valid authorization for a joined share.
///
/// Returns `true` if:
/// - This node owns the share (always authorized), OR
/// - There is at least one non-expired, Cedar-permitted entitlement granting
///   access to this share.
///
/// This is a lightweight defence-in-depth check run before each sync cycle to
/// catch denials between enforcement sweeps.  Results are cached for
/// `AUTH_CACHE_TTL` to avoid re-evaluating Cedar policies on every cycle.
pub(super) async fn is_share_still_authorized(
    state: &AppState,
    share_id: &str,
    cache: &mut Option<(tokio::time::Instant, bool)>,
) -> bool {
    const AUTH_CACHE_TTL: Duration = Duration::from_secs(30);

    if let Some((cached_at, result)) = cache
        && cached_at.elapsed() < AUTH_CACHE_TTL
    {
        return *result;
    }

    let result = evaluate_share_authorization(state, share_id).await;
    *cache = Some((tokio::time::Instant::now(), result));
    result
}

async fn evaluate_share_authorization(state: &AppState, share_id: &str) -> bool {
    // Owner's own shares always pass: if a watcher is running, this node owns the doc.
    if let Ok(doc_id) = crate::domain::space::SpaceId::from_str(share_id)
        && state.watchers.has_watcher(&doc_id).await
    {
        return true;
    }

    // Joiner side: if this node has actively joined this share, authorization is
    // delegated to the owner's enforcement loop (which denies sync at the protocol
    // level when entitlements expire). Local sync should continue.
    if let Ok(joined) = state.ticket_store.list_joined().await
        && joined.iter().any(|j| j.share_id == share_id)
    {
        return true;
    }

    // Owner side: check that at least one issued ticket for this share has a
    // non-expired, Cedar-allowed entitlement.
    let tickets = match state.ticket_store.list_projected_issued_tickets().await {
        Ok(t) => t,
        Err(_) => return true, // fail-open on query error
    };

    let now_ts = chrono::Utc::now().timestamp();
    for ticket in tickets.iter().filter(|t| t.share_id == share_id) {
        let entitlements = match state
            .ticket_store
            .projected_entitlements_for_ticket(&ticket.id)
            .await
        {
            Ok(e) => e,
            Err(_) => continue,
        };
        for ent in &entitlements {
            if ent.status != TicketStatus::Claimed {
                continue;
            }
            if let Some(ref cedar_policy) = ent.cedar_policy {
                let decision = state.policy_engine.evaluate_entitlement_validity(
                    &ent.entitlement_id,
                    share_id,
                    cedar_policy,
                    now_ts,
                );
                if decision.allowed {
                    return true;
                }
            } else {
                // No Cedar policy means unconditionally allowed.
                return true;
            }
        }
    }

    false
}
