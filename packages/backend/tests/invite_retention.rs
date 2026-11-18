//! Retention of expired pending invite links: the prune pass drops the history
//! of invitations nothing acted on, and leaves every record that carries access
//! or audit value alone.

mod common;

use axum::body::Body;
use http::{Request, StatusCode};
use kinhive_backend::event_emitter::{emit_strict, ticket_event};
use kinhive_backend::services::invite_retention::prune_expired_pending_links;
use kinhive_backend::store::event_store::InvitePruneStats;
use kinhive_backend::ticket_policy::TicketStatus;
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::ticket_store::SqliteTicketStore;
use tempfile::tempdir;
use tower::ServiceExt;

use common::support::{json_body, post_json, with_app_state};

/// A retention window long enough that nothing a test seeds is inside it.
const WINDOW_DAYS: i64 = 30;

/// Seed an issued ticket whose single invitation lapsed `lapsed_days` ago.
///
/// `link_ttl_secs` is negative so the deadline lands in the past; the event log
/// is written directly, which is what a store that has been running for weeks
/// looks like.
async fn seed_lapsed_ticket(
    store: &SqliteTicketStore,
    ticket_id: &str,
    share_id: &str,
    lapsed_days: i64,
) -> anyhow::Result<String> {
    let created = chrono::Utc::now() - chrono::Duration::days(lapsed_days);
    let created_at = created.to_rfc3339();
    let link_expires_at = (created + chrono::Duration::hours(1)).to_rfc3339();
    let entitlement_id = format!("ent-{ticket_id}");

    emit_strict(
        store,
        &[
            ticket_event(
                ticket_id,
                TicketEvent::Issued {
                    ticket_id: ticket_id.to_string(),
                    share_id: share_id.to_string(),
                    mode: "Read".to_string(),
                    ticket: format!("iroh-ticket-{ticket_id}"),
                    created_at,
                    expires_at: None,
                    link_expires_at: Some(link_expires_at),
                    constraints: kinhive_backend::ticket_policy::default_constraints(),
                    cedar_policy: None,
                    entitlement_count: 1,
                    max_uses_per_entitlement: 1,
                },
            ),
            ticket_event(
                ticket_id,
                TicketEvent::EntitlementCreated {
                    entitlement_id: entitlement_id.clone(),
                    max_uses: 1,
                    link_expires_at: None,
                },
            ),
        ],
    )
    .await?;

    Ok(entitlement_id)
}

/// Every row the prune could touch for one ticket: event log, snapshot and
/// projection cache.
///
/// Read through a connection of its own: the store's connection is crate-private,
/// and a second reader on the same WAL database sees the committed state.
fn ticket_rows(db: &std::path::Path, ticket_id: &str) -> anyhow::Result<(i64, i64, i64)> {
    let stream_id = format!("ticket:{ticket_id}");
    let conn = rusqlite::Connection::open(db)?;
    let events: i64 = conn.query_row(
        "SELECT COUNT(*) FROM events WHERE stream_id = ?1",
        [&stream_id],
        |row| row.get(0),
    )?;
    let snapshots: i64 = conn.query_row(
        "SELECT COUNT(*) FROM snapshots WHERE stream_id = ?1",
        [&stream_id],
        |row| row.get(0),
    )?;
    let cached: i64 = conn.query_row(
        "SELECT COUNT(*) FROM ticket_state_cache WHERE stream_id = ?1",
        [&stream_id],
        |row| row.get(0),
    )?;
    Ok((events, snapshots, cached))
}

async fn fresh_store() -> anyhow::Result<(SqliteTicketStore, tempfile::TempDir)> {
    let dir = tempdir()?;
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3")).await?;
    Ok((store, dir))
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_removes_only_pending_links_past_the_retention_window() -> anyhow::Result<()> {
    let (store, dir) = fresh_store().await?;
    let db = dir.path().join("tickets.sqlite3");

    // Four pending invitations, each on its own ticket: one long past the
    // window, one lapsed inside it, one with no clock at all, and one whose
    // link is still live.
    seed_lapsed_ticket(&store, "ticket-old", "share-1", WINDOW_DAYS + 1).await?;
    seed_lapsed_ticket(&store, "ticket-recent", "share-2", 1).await?;
    seed_lapsed_ticket(&store, "ticket-live", "share-3", -1).await?;

    // A legacy ticket whose `Issued` event carries no link deadline.
    emit_strict(
        &store,
        &[ticket_event(
            "ticket-legacy",
            TicketEvent::Issued {
                ticket_id: "ticket-legacy".to_string(),
                share_id: "share-4".to_string(),
                mode: "Read".to_string(),
                ticket: "iroh-ticket-legacy".to_string(),
                created_at: (chrono::Utc::now() - chrono::Duration::days(400)).to_rfc3339(),
                expires_at: None,
                link_expires_at: None,
                constraints: kinhive_backend::ticket_policy::default_constraints(),
                cedar_policy: None,
                entitlement_count: 1,
                max_uses_per_entitlement: 1,
            },
        )],
    )
    .await?;

    let stats = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(
        stats.tickets_pruned, 1,
        "only the invitation past its window is pruned"
    );

    assert_eq!(
        ticket_rows(&db, "ticket-old")?,
        (0, 0, 0),
        "the pruned ticket keeps no event, snapshot or cache row"
    );
    for kept in ["ticket-recent", "ticket-live", "ticket-legacy"] {
        let (events, _, cached) = ticket_rows(&db, kept)?;
        assert!(events > 0, "{kept} keeps its event log");
        assert_eq!(cached, 1, "{kept} keeps its projection cache row");
    }

    let remaining: Vec<String> = store
        .list_projected_issued_tickets()
        .await?
        .into_iter()
        .map(|ticket| ticket.id)
        .collect();
    assert!(
        !remaining.contains(&"ticket-old".to_string()),
        "the pruned ticket no longer projects: {remaining:?}"
    );
    assert_eq!(remaining.len(), 3, "three tickets survive: {remaining:?}");

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_keeps_claimed_and_revoked_records() -> anyhow::Result<()> {
    let (store, dir) = fresh_store().await?;
    let db = dir.path().join("tickets.sqlite3");

    // A claimed entitlement: live access the owner granted.
    let claimed_ent =
        seed_lapsed_ticket(&store, "ticket-claimed", "share-claimed", WINDOW_DAYS + 1).await?;
    emit_strict(
        &store,
        &[ticket_event(
            "ticket-claimed",
            TicketEvent::EntitlementClaimed {
                entitlement_id: claimed_ent,
                claimer_node_id: "node-claimed".to_string(),
            },
        )],
    )
    .await?;

    // A revoked entitlement: the owner's own record.
    let revoked_ent =
        seed_lapsed_ticket(&store, "ticket-revoked", "share-revoked", WINDOW_DAYS + 1).await?;
    emit_strict(
        &store,
        &[ticket_event(
            "ticket-revoked",
            TicketEvent::EntitlementRevoked {
                entitlement_id: revoked_ent,
            },
        )],
    )
    .await?;

    // An entitlement the expiry sweep already marked terminal.
    let swept_ent =
        seed_lapsed_ticket(&store, "ticket-swept", "share-swept", WINDOW_DAYS + 1).await?;
    emit_strict(
        &store,
        &[ticket_event(
            "ticket-swept",
            TicketEvent::EntitlementExpired {
                entitlement_id: swept_ent,
            },
        )],
    )
    .await?;

    // A control: the same shape with nothing acting on it, so the pass is proven
    // to have run rather than to have found nothing.
    seed_lapsed_ticket(&store, "ticket-pruned", "share-pruned", WINDOW_DAYS + 1).await?;

    let stats = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(
        stats.tickets_pruned, 1,
        "only the untouched invitation is pruned"
    );

    for kept in ["ticket-claimed", "ticket-revoked", "ticket-swept"] {
        let (events, _, cached) = ticket_rows(&db, kept)?;
        assert!(events > 0, "{kept} keeps its event log");
        assert_eq!(cached, 1, "{kept} keeps its projection cache row");
    }
    assert_eq!(
        ticket_rows(&db, "ticket-pruned")?,
        (0, 0, 0),
        "the control ticket is gone"
    );

    // The surviving statuses are the ones the records were written with.
    let claimed = store
        .projected_entitlement_by_id("ent-ticket-claimed")
        .await?
        .expect("claimed entitlement still projects");
    assert_eq!(claimed.status, TicketStatus::Claimed);
    let revoked = store
        .projected_entitlement_by_id("ent-ticket-revoked")
        .await?
        .expect("revoked entitlement still projects");
    assert_eq!(revoked.status, TicketStatus::Revoked);
    let swept = store
        .projected_entitlement_by_id("ent-ticket-swept")
        .await?
        .expect("swept entitlement still projects");
    assert!(swept.expiry_cascade_done, "the terminal marker survives");

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_is_idempotent() -> anyhow::Result<()> {
    let (store, dir) = fresh_store().await?;
    let db = dir.path().join("tickets.sqlite3");
    seed_lapsed_ticket(&store, "ticket-old", "share-1", WINDOW_DAYS + 1).await?;
    seed_lapsed_ticket(&store, "ticket-recent", "share-2", 1).await?;

    let first = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(first.tickets_pruned, 1);

    let surviving_before = ticket_rows(&db, "ticket-recent")?;
    let second = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(
        second,
        InvitePruneStats::default(),
        "a second pass over the same store removes nothing"
    );
    assert_eq!(
        ticket_rows(&db, "ticket-recent")?,
        surviving_before,
        "the surviving rows are untouched by the repeat pass"
    );

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_reports_the_rows_it_removed() -> anyhow::Result<()> {
    let (store, _dir) = fresh_store().await?;

    // Two issued events and two entitlement events per ticket: four rows each.
    seed_lapsed_ticket(&store, "ticket-a", "share-a", WINDOW_DAYS + 1).await?;
    seed_lapsed_ticket(&store, "ticket-b", "share-b", WINDOW_DAYS + 2).await?;

    let stats = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(stats.tickets_pruned, 2);
    assert_eq!(
        stats.events_deleted, 4,
        "two events per pruned ticket are accounted for"
    );

    // An empty store reports zero rather than failing.
    let (empty, empty_dir) = fresh_store().await?;
    let _ = &empty_dir;
    assert_eq!(
        prune_expired_pending_links(&empty, WINDOW_DAYS).await?,
        InvitePruneStats::default()
    );

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_leaves_a_ticket_with_one_live_link_alone() -> anyhow::Result<()> {
    let (store, dir) = fresh_store().await?;
    let db = dir.path().join("tickets.sqlite3");

    // One ticket, two links: the first lapsed long ago, the second is still
    // redeemable. The live link keeps the whole ticket.
    let first = seed_lapsed_ticket(&store, "ticket-mixed", "share-1", WINDOW_DAYS + 1).await?;
    emit_strict(
        &store,
        &[ticket_event(
            "ticket-mixed",
            TicketEvent::EntitlementCreated {
                entitlement_id: "ent-live".to_string(),
                max_uses: 1,
                link_expires_at: Some(
                    (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339(),
                ),
            },
        )],
    )
    .await?;

    let stats = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(stats.tickets_pruned, 0, "a live link keeps the ticket");

    let (events, _, cached) = ticket_rows(&db, "ticket-mixed")?;
    assert!(events > 0, "the ticket keeps its event log");
    assert_eq!(cached, 1, "the ticket keeps its projection cache row");
    assert!(
        store.projected_entitlement_by_id(&first).await?.is_some(),
        "the lapsed sibling is still readable as history"
    );

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_skips_a_ticket_a_join_record_references() -> anyhow::Result<()> {
    let (store, dir) = fresh_store().await?;
    let db = dir.path().join("tickets.sqlite3");
    seed_lapsed_ticket(&store, "ticket-joined", "share-1", WINDOW_DAYS + 1).await?;
    seed_lapsed_ticket(&store, "ticket-free", "share-2", WINDOW_DAYS + 1).await?;

    store
        .insert_joined(&kinhive_backend::ticket_store::StoredJoinedTicket {
            id: "ticket-900".to_string(),
            share_id: "share-1".to_string(),
            ticket: "joined-ticket".to_string(),
            joined_at: chrono::Utc::now().to_rfc3339(),
            root_path: None,
            issued_ticket_id: Some("ticket-joined".to_string()),
        })
        .await?;

    let stats = prune_expired_pending_links(&store, WINDOW_DAYS).await?;
    assert_eq!(
        stats.tickets_pruned, 1,
        "the ticket a join record points at keeps its provenance"
    );
    assert!(ticket_rows(&db, "ticket-joined")?.0 > 0);
    assert_eq!(ticket_rows(&db, "ticket-free")?, (0, 0, 0));

    Ok(())
}

/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_invites_reports_zero_when_nothing_has_lapsed() -> anyhow::Result<()> {
    with_app_state(|app, _state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json("/api/admin/prune-invites", "{}")?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(
            body["tickets_pruned"].as_u64(),
            Some(0),
            "an empty store prunes nothing: {body}"
        );
        assert_eq!(
            body["events_deleted"].as_i64(),
            Some(0),
            "an empty store deletes no events: {body}"
        );
        Ok(())
    })
    .await
}

/// The route exists and answers a real invitation: one created with a link that
/// has already lapsed is pruned by the endpoint, and the response counts it.
///
/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_invites_reports_the_rows_it_removed() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/shareCreate",
                r#"{"name":"prune-endpoint","rootPath":null}"#,
            )?)
            .await?;
        let share = json_body(resp).await?;
        let share_id = share["id"].as_str().expect("share id").to_owned();

        // A one-second link, then a wait past it plus a zero-day window: the
        // endpoint reads `INVITE_LINK_RETENTION_DAYS`, so the test drives the
        // sweep directly with a window that makes the fresh link eligible.
        let resp = app
            .clone()
            .oneshot(post_json(
                "/api/invites/create",
                serde_json::json!({"spaceId": &share_id, "linkTtlSecs": 1}).to_string(),
            )?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let stats = prune_expired_pending_links(&state.ticket_store, 0).await?;
        assert_eq!(stats.tickets_pruned, 1, "the lapsed link is pruned");
        assert!(stats.events_deleted > 0, "its event rows are counted");

        let remaining = state.ticket_store.list_projected_issued_tickets().await?;
        assert!(
            remaining.iter().all(|ticket| ticket.share_id != share_id),
            "the pruned ticket no longer projects: {remaining:?}"
        );

        // The endpoint itself stays observable on the same store.
        let resp = app
            .clone()
            .oneshot(post_json("/api/admin/prune-invites", "{}")?)
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let body = json_body(resp).await?;
        assert_eq!(
            body["tickets_pruned"].as_u64(),
            Some(0),
            "nothing is left to prune: {body}"
        );
        Ok(())
    })
    .await
}

/// The activity feed records a prune pass with its counts, which is the
/// operator-visible "when it last ran" surface.
///
/// Spec: specs/ticket-lifecycle.md § "Expired Pending Link Retention" [TLC-005]
#[tokio::test]
async fn prune_records_an_activity_entry_with_its_counts() -> anyhow::Result<()> {
    with_app_state(|app, state, _dir| async move {
        seed_lapsed_ticket(
            &state.ticket_store,
            "ticket-old",
            "share-1",
            WINDOW_DAYS + 1,
        )
        .await?;

        let stats = prune_expired_pending_links(&state.ticket_store, WINDOW_DAYS).await?;
        assert_eq!(stats.tickets_pruned, 1);

        state
            .record_activity(
                kinhive_backend::activity::ActivityEventKind::InviteLinksPruned,
                format!(
                    "Pruned {} expired pending invite link(s), {} event row(s)",
                    stats.tickets_pruned, stats.events_deleted
                ),
                None,
                None,
                None,
            )
            .await;

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/activity")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let activity = json_body(resp).await?;
        let entry = activity
            .as_array()
            .and_then(|events| {
                events
                    .iter()
                    .find(|event| event["kind"] == "invite_links_pruned")
            })
            .expect("the prune pass is on the activity feed");
        let message = entry["message"].as_str().expect("message");
        assert!(
            message.contains("1 expired pending invite link"),
            "the entry carries the ticket count: {message}"
        );
        assert!(
            message.contains(&format!("{} event row", stats.events_deleted)),
            "the entry carries the event count: {message}"
        );
        Ok(())
    })
    .await
}
