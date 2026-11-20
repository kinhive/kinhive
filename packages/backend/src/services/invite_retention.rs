//! Retention for expired pending invite links.
//!
//! An unredeemed invite link keeps its own clock (`link_expires_at`). Once that
//! clock has passed and a retention window on top of it has elapsed, the ticket
//! is history nothing reads: the claim gate already denies it, the list
//! endpoints derive `expired` from the deadline, and no grant hangs off it. This
//! module drops those tickets — their event log, their snapshot and their
//! projection cache row — and leaves every claimed, revoked or otherwise
//! terminal record alone.
//!
//! Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention"

use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::AppState;
use crate::activity::ActivityEventKind;
use crate::store::entitlement_store::StoredEntitlement;
use crate::store::event_store::InvitePruneStats;
use crate::store::ticket_store::SqliteTicketStore;
use crate::ticket_policy::TicketStatus;

/// The clock a pending invitation is retained from: its own redeem deadline,
/// falling back to the access deadline it was issued with.
///
/// `None` means the record carries no clock at all (an `Issued` event written
/// before invites had a lifetime of their own), and such a record is never
/// prunable — there is no window to measure.
pub fn retention_clock(
    link_expires_at: Option<&str>,
    expires_at: Option<&str>,
) -> Option<DateTime<Utc>> {
    [link_expires_at, expires_at]
        .into_iter()
        .flatten()
        .find_map(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|deadline| deadline.with_timezone(&Utc))
}

/// Whether an entitlement is an invitation nobody acted on.
///
/// Nobody is bound to it, nobody claimed it, the owner never revoked it, and the
/// enforcement sweep never recorded a terminal expiry for it. The projected
/// `Expired` status is deliberately not consulted: for an unbound row it is
/// *derived* from the link clock, so it says nothing about whether the record
/// carries history worth keeping — `expiry_cascade_done` is what marks a row the
/// sweep already processed.
fn is_unredeemed(entitlement: &StoredEntitlement) -> bool {
    entitlement.grantee_node_id.is_none()
        && !matches!(
            entitlement.status,
            TicketStatus::Claimed | TicketStatus::Revoked
        )
        && !entitlement.expiry_cascade_done
}

/// Whether a ticket's history is past the retention window at `now`.
///
/// Every entitlement has to be an untouched invitation whose own clock lapsed
/// more than `retention_days` ago: one `Pending` ticket can carry several links
/// with different deadlines, so a single live link keeps the whole ticket. A
/// ticket with no entitlements carries no clock and is never prunable.
pub fn is_prunable(
    status: &TicketStatus,
    entitlements: &[StoredEntitlement],
    retention_days: i64,
    now: DateTime<Utc>,
) -> bool {
    if *status != TicketStatus::Pending || entitlements.is_empty() {
        return false;
    }
    // A retention window beyond chrono's day range (an operator-set
    // `INVITE_LINK_RETENTION_DAYS`) means "keep forever": saturating keeps the
    // sweep alive instead of killing it with a `TimeDelta::days` panic.
    let cutoff = chrono::Duration::try_days(retention_days.max(0))
        .and_then(|retention| now.checked_sub_signed(retention))
        .unwrap_or(DateTime::<Utc>::MIN_UTC);
    entitlements.iter().all(|entitlement| {
        is_unredeemed(entitlement)
            && retention_clock(
                entitlement.link_expires_at.as_deref(),
                entitlement.expires_at.as_deref(),
            )
            .is_some_and(|clock| clock <= cutoff)
    })
}

/// Run one prune pass against the ticket store.
///
/// Removes every ticket whose pending invitations all lapsed more than
/// `retention_days` ago, together with its event log, snapshot and projection
/// cache row, in a single SQLite transaction. Returns the number of tickets and
/// event rows removed; a second pass over the same store removes nothing.
pub async fn prune_expired_pending_links(
    store: &SqliteTicketStore,
    retention_days: i64,
) -> anyhow::Result<InvitePruneStats> {
    let now = Utc::now();
    let mut prunable = Vec::new();

    for ticket in store.list_projected_issued_tickets().await? {
        let entitlements = store.projected_entitlements_for_ticket(&ticket.id).await?;
        if is_prunable(&ticket.status, &entitlements, retention_days, now) {
            prunable.push(ticket.id);
        }
    }

    if prunable.is_empty() {
        return Ok(InvitePruneStats::default());
    }

    // A ticket a local join record still points at is the issuer side of a Space
    // this node joined; its history stays so the join keeps its provenance.
    let joined: BTreeSet<String> = store
        .list_joined()
        .await?
        .into_iter()
        .filter_map(|record| record.issued_ticket_id)
        .collect();
    prunable.retain(|ticket_id| !joined.contains(ticket_id));

    let stats = store.delete_ticket_streams(&prunable).await?;
    if stats.tickets_pruned > 0 {
        tracing::info!(
            tickets_pruned = stats.tickets_pruned,
            events_deleted = stats.events_deleted,
            retention_days,
            "pruned expired pending invite links"
        );
    }
    Ok(stats)
}

/// Spawn the background retention loop.
///
/// The sweep runs on a fixed interval rather than a computed deadline: a link
/// that lapses is retained for days afterwards, so waking exactly on the
/// deadline would buy nothing. Each pass that removes anything records one
/// activity event carrying the counts, which is the operator-visible "when it
/// last ran" surface.
pub fn start_invite_retention_loop(state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    let interval_secs = state.config.invite_retention_sweep_interval_secs.max(1);
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
        // The first tick fires immediately; skip it so startup is not delayed by
        // a sweep whose work the previous process already did.
        ticker.tick().await;
        loop {
            ticker.tick().await;
            match prune_expired_pending_links(
                &state.ticket_store,
                state.config.invite_link_retention_days,
            )
            .await
            {
                Ok(stats) if stats.tickets_pruned > 0 => {
                    state
                        .record_activity(
                            ActivityEventKind::InviteLinksPruned,
                            format!(
                                "Pruned {} expired pending invite link(s), {} event row(s)",
                                stats.tickets_pruned, stats.events_deleted
                            ),
                            None,
                            None,
                            None,
                        )
                        .await;
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::error!(error = %err, "invite link retention sweep failed");
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(raw: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(raw)
            .expect("timestamp")
            .with_timezone(&Utc)
    }

    fn invitation(link_expires_at: Option<&str>, expires_at: Option<&str>) -> StoredEntitlement {
        StoredEntitlement {
            entitlement_id: "ent-1".into(),
            issued_ticket_id: "ticket-1".into(),
            grantee_node_id: None,
            status: TicketStatus::Pending,
            max_uses: 1,
            use_count: 0,
            expires_at: expires_at.map(str::to_string),
            link_expires_at: link_expires_at.map(str::to_string),
            created_at: "2026-01-01T00:00:00+00:00".into(),
            cedar_policy: None,
            expiry_cascade_done: false,
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
    #[test]
    fn the_link_clock_is_the_retention_clock() {
        // The entitlement's own redeem deadline wins over the access deadline.
        assert_eq!(
            retention_clock(
                Some("2026-01-02T00:00:00+00:00"),
                Some("2027-01-01T00:00:00+00:00")
            ),
            Some(ts("2026-01-02T00:00:00Z"))
        );
        // A link issued with no separate deadline falls back to the access one.
        assert_eq!(
            retention_clock(None, Some("2027-01-01T00:00:00+00:00")),
            Some(ts("2027-01-01T00:00:00Z"))
        );
        // No clock at all means no window to measure.
        assert_eq!(retention_clock(None, None), None);
        // An unparseable deadline is not a window either.
        assert_eq!(retention_clock(Some("not-a-date"), None), None);
    }

    /// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
    #[test]
    fn a_row_without_a_clock_is_never_prunable() {
        let now = ts("2026-06-01T00:00:00Z");
        let no_clock = [invitation(None, None)];
        assert!(!is_prunable(&TicketStatus::Pending, &no_clock, 30, now));

        // A lapsed link inside the window is still retained.
        let recent = [invitation(Some("2026-05-20T00:00:00+00:00"), None)];
        assert!(!is_prunable(&TicketStatus::Pending, &recent, 30, now));

        // Past the window it is eligible.
        let lapsed = [invitation(Some("2026-04-01T00:00:00+00:00"), None)];
        assert!(is_prunable(&TicketStatus::Pending, &lapsed, 30, now));

        // One live link keeps the whole ticket, whatever its siblings say.
        let mixed = [
            invitation(Some("2026-04-01T00:00:00+00:00"), None),
            invitation(Some("2026-05-25T00:00:00+00:00"), None),
        ];
        assert!(!is_prunable(&TicketStatus::Pending, &mixed, 30, now));

        // A ticket with no entitlements carries no clock.
        assert!(!is_prunable(&TicketStatus::Pending, &[], 30, now));

        // Terminal ticket states are history the audit story keeps.
        for status in [
            TicketStatus::Claimed,
            TicketStatus::Revoked,
            TicketStatus::Expired,
        ] {
            assert!(!is_prunable(&status, &lapsed, 30, now));
        }
    }

    /// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
    #[test]
    fn a_bound_claimed_or_revoked_entitlement_keeps_its_ticket() {
        let now = ts("2026-06-01T00:00:00Z");
        let clock = Some("2026-04-01T00:00:00+00:00");

        let mut bound = invitation(clock, None);
        bound.grantee_node_id = Some("node-a".into());
        assert!(!is_prunable(&TicketStatus::Pending, &[bound], 30, now));

        let mut claimed = invitation(clock, None);
        claimed.status = TicketStatus::Claimed;
        assert!(!is_prunable(&TicketStatus::Pending, &[claimed], 30, now));

        let mut revoked = invitation(clock, None);
        revoked.status = TicketStatus::Revoked;
        assert!(!is_prunable(&TicketStatus::Pending, &[revoked], 30, now));

        // A row the enforcement sweep already marked terminal is recorded
        // history, even though nothing is bound to it.
        let mut swept = invitation(clock, None);
        swept.status = TicketStatus::Expired;
        swept.expiry_cascade_done = true;
        assert!(!is_prunable(&TicketStatus::Pending, &[swept], 30, now));
    }

    /// `INVITE_LINK_RETENTION_DAYS` beyond chrono's day range means "keep
    /// forever": the cutoff saturates to the earliest representable time
    /// instead of panicking (which would kill the sweep task on its first
    /// pass).
    ///
    /// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
    #[test]
    fn an_extreme_retention_window_retains_rather_than_panicking() {
        let now = ts("2026-06-01T00:00:00Z");
        let lapsed = [invitation(Some("2026-04-01T00:00:00+00:00"), None)];
        assert!(!is_prunable(&TicketStatus::Pending, &lapsed, i64::MAX, now));
        // Ordinary values still prune.
        assert!(is_prunable(&TicketStatus::Pending, &lapsed, 30, now));
    }
}
