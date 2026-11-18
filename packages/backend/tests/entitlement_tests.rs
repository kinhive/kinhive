//! Event/projection tests for entitlement state rebuilt from ticket events.
//!
//! Spec: specs/authorization.md § "Entitlement Model"

use tempfile::tempdir;

use kinhive_backend::event_emitter::{emit_strict, ticket_event};
use kinhive_backend::ticket_policy::{TicketConstraint, TicketStatus};
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::ticket_store::SqliteTicketStore;

async fn fresh_store() -> (SqliteTicketStore, tempfile::TempDir) {
    let dir = tempdir().expect("temp dir");
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
        .await
        .expect("store init");
    (store, dir)
}

async fn seed_ticket(store: &SqliteTicketStore, ticket_id: &str) {
    emit_strict(
        store,
        &[ticket_event(
            ticket_id,
            TicketEvent::Issued {
                ticket_id: ticket_id.to_string(),
                share_id: "share-1".to_string(),
                mode: "Read".to_string(),
                ticket: format!("ticket-string-{ticket_id}"),
                created_at: "2026-01-01T00:00:00Z".to_string(),
                expires_at: None,
                constraints: vec![TicketConstraint::MaxUses { max: 2 }],
                cedar_policy: Some("permit(principal, action, resource);".to_string()),
                entitlement_count: 1,
                max_uses_per_entitlement: 2,
                link_expires_at: None,
            },
        )],
    )
    .await
    .expect("seed ticket");
}

async fn seed_entitlement(store: &SqliteTicketStore, ticket_id: &str, entitlement_id: &str) {
    seed_ticket(store, ticket_id).await;
    emit_strict(
        store,
        &[ticket_event(
            ticket_id,
            TicketEvent::EntitlementCreated {
                entitlement_id: entitlement_id.to_string(),
                max_uses: 2,
                link_expires_at: None,
            },
        )],
    )
    .await
    .expect("seed entitlement");
}

#[tokio::test]
async fn projected_entitlement_is_listed_for_ticket() {
    let (store, _dir) = fresh_store().await;
    seed_entitlement(&store, "ticket-1", "ent-1").await;

    let fetched = store
        .projected_entitlement_by_id("ent-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.entitlement_id, "ent-1");
    assert_eq!(fetched.issued_ticket_id, "ticket-1");
    assert_eq!(fetched.status, TicketStatus::Pending);

    let listed = store
        .projected_entitlements_for_ticket("ticket-1")
        .await
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].entitlement_id, "ent-1");
}

#[tokio::test]
async fn entitlement_claim_event_binds_grantee_and_increments_use_count() {
    let (store, _dir) = fresh_store().await;
    seed_entitlement(&store, "ticket-1", "ent-1").await;

    emit_strict(
        &store,
        &[ticket_event(
            "ticket-1",
            TicketEvent::EntitlementClaimed {
                entitlement_id: "ent-1".to_string(),
                claimer_node_id: "node-A".to_string(),
            },
        )],
    )
    .await
    .expect("emit entitlement claim");

    let claimed = store
        .projected_entitlement_by_id("ent-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.grantee_node_id.as_deref(), Some("node-A"));
    assert_eq!(claimed.use_count, 1);
    assert_eq!(claimed.status, TicketStatus::Pending);
}

#[tokio::test]
async fn entitlement_revoke_and_expire_events_update_projection() {
    let (store, _dir) = fresh_store().await;
    seed_entitlement(&store, "ticket-1", "ent-1").await;
    seed_entitlement(&store, "ticket-2", "ent-2").await;

    emit_strict(
        &store,
        &[
            ticket_event(
                "ticket-1",
                TicketEvent::EntitlementRevoked {
                    entitlement_id: "ent-1".to_string(),
                },
            ),
            ticket_event("ticket-2", TicketEvent::Expired),
        ],
    )
    .await
    .expect("emit revoke and expire events");

    let revoked = store
        .projected_entitlement_by_id("ent-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(revoked.status, TicketStatus::Revoked);

    let expired = store
        .projected_entitlement_by_id("ent-2")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(expired.status, TicketStatus::Expired);
}
