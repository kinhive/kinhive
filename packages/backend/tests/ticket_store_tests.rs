//! Integration tests for the SQLite ticket store and Cedar policy engine.
//!
//! Each test starts with a fresh temporary directory so there are no side effects
//! between tests.

use rusqlite::Connection;
use tempfile::tempdir;

use backend_rs::event_emitter::{emit, ticket_event};
use backend_rs::ticket_policy::{
    TicketConstraint, TicketPolicyEngine, TicketStatus, constraints_display_label,
    default_constraints,
};
use backend_rs::ticket_reducer::TicketEvent;
use backend_rs::ticket_store::{SqliteTicketStore, StoredIssuedTicket, StoredJoinedTicket};

// ── Helper ────────────────────────────────────────────────────────────────────

async fn fresh_store() -> (SqliteTicketStore, tempfile::TempDir) {
    let dir = tempdir().expect("temp dir");
    let store = SqliteTicketStore::load(dir.path().join("tickets.sqlite3"))
        .await
        .expect("store init");
    (store, dir)
}

fn sample_issued(id: &str, ticket_str: &str) -> StoredIssuedTicket {
    StoredIssuedTicket {
        id: id.to_string(),
        share_id: "share-1".to_string(),
        mode: "Read".to_string(),
        ticket: ticket_str.to_string(),
        status: TicketStatus::Pending,
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at: None,
        use_count: 0,
        constraints: default_constraints(),
        cedar_policy: None,
    }
}

fn issued_event(ticket: &StoredIssuedTicket) -> TicketEvent {
    let max_uses_per_entitlement = ticket
        .constraints
        .iter()
        .find_map(|constraint| match constraint {
            TicketConstraint::MaxUses { max } => Some(*max),
            #[allow(unreachable_patterns)]
            _ => None,
        })
        .unwrap_or(1);

    TicketEvent::Issued {
        ticket_id: ticket.id.clone(),
        share_id: ticket.share_id.clone(),
        mode: ticket.mode.clone(),
        ticket: ticket.ticket.clone(),
        created_at: ticket.created_at.clone(),
        expires_at: ticket.expires_at.clone(),
        constraints: ticket.constraints.clone(),
        cedar_policy: ticket.cedar_policy.clone(),
        entitlement_count: 1,
        max_uses_per_entitlement,
    }
}

async fn seed_projected_ticket(store: &SqliteTicketStore, ticket: &StoredIssuedTicket) {
    emit(store, &[ticket_event(&ticket.id, issued_event(ticket))]).await;
}

async fn append_ticket_events(
    store: &SqliteTicketStore,
    ticket: &StoredIssuedTicket,
    events: Vec<TicketEvent>,
) {
    let domain_events: Vec<_> = events
        .into_iter()
        .map(|event| ticket_event(&ticket.id, event))
        .collect();
    emit(store, &domain_events).await;
}

// ── Store CRUD ────────────────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn insert_and_retrieve_issued_ticket() {
    let (store, _dir) = fresh_store().await;
    let ticket = sample_issued("ticket-1", "iroh-ticket-abc");

    store.insert_issued(&ticket).await.unwrap();

    let fetched = store.get_issued_by_id("ticket-1").await.unwrap().unwrap();
    assert_eq!(fetched.id, "ticket-1");
    assert_eq!(fetched.ticket, "iroh-ticket-abc");
    assert_eq!(fetched.status, TicketStatus::Pending);
    assert_eq!(fetched.use_count, 0);
    assert_eq!(fetched.constraints, default_constraints());
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn get_by_ticket_string() {
    let (store, _dir) = fresh_store().await;
    let ticket = sample_issued("ticket-1", "unique-tok");
    seed_projected_ticket(&store, &ticket).await;

    let found = store
        .find_projected_issued_ticket_by_string("unique-tok")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.id, "ticket-1");

    let none = store
        .find_projected_issued_ticket_by_string("nonexistent")
        .await
        .unwrap();
    assert!(none.is_none());
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
#[tokio::test]
async fn unique_ticket_string_enforced() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("ticket-1", "dup-tok"))
        .await
        .unwrap();

    let result = store
        .insert_issued(&sample_issued("ticket-2", "dup-tok"))
        .await;
    assert!(result.is_err(), "duplicate ticket string should fail");
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Determinism and Conflict Handling"
#[tokio::test]
async fn find_or_create_issued_reuses_existing_ticket_by_token() {
    let (store, _dir) = fresh_store().await;

    let first = sample_issued("ticket-1", "dup-tok");
    let second = sample_issued("ticket-2", "dup-tok");

    let stored_first = store.find_or_create_issued(&first).await.unwrap();
    assert_eq!(stored_first.id, "ticket-1");

    let stored_second = store.find_or_create_issued(&second).await.unwrap();
    assert_eq!(stored_second.id, "ticket-1");
    assert_eq!(stored_second.ticket, "dup-tok");
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint System"
#[tokio::test]
async fn consumer_bound_events_increment_projected_use_count() {
    let (store, _dir) = fresh_store().await;
    let mut ticket = sample_issued("ticket-1", "tok-1");
    ticket.constraints = vec![TicketConstraint::MaxUses { max: 3 }];
    seed_projected_ticket(&store, &ticket).await;
    append_ticket_events(
        &store,
        &ticket,
        vec![
            TicketEvent::ConsumerBound {
                consumer_peer_id: "peer-a".to_string(),
            },
            TicketEvent::ConsumerBound {
                consumer_peer_id: "peer-b".to_string(),
            },
        ],
    )
    .await;

    let fetched = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.use_count, 2);
    assert_eq!(fetched.status, TicketStatus::Pending);
}

/// Spec: specs/authorization.md § "Entitlement Claim Flow"
#[tokio::test]
async fn consumer_bound_events_drive_claimed_status() {
    let (store, _dir) = fresh_store().await;
    let mut ticket = sample_issued("ticket-1", "tok-1");
    ticket.constraints = vec![TicketConstraint::MaxUses { max: 1 }];
    seed_projected_ticket(&store, &ticket).await;
    append_ticket_events(
        &store,
        &ticket,
        vec![TicketEvent::ConsumerBound {
            consumer_peer_id: "peer-a".to_string(),
        }],
    )
    .await;

    let fetched = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.status, TicketStatus::Claimed);
    assert_eq!(fetched.use_count, 1);
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Statuses"
#[tokio::test]
async fn revoked_event_updates_projected_status() {
    let (store, _dir) = fresh_store().await;
    let ticket = sample_issued("ticket-1", "tok-1");
    seed_projected_ticket(&store, &ticket).await;
    append_ticket_events(&store, &ticket, vec![TicketEvent::Revoked]).await;

    let fetched = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.status, TicketStatus::Revoked);
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint System"
#[tokio::test]
async fn update_constraints_regenerates_policy() {
    let (store, _dir) = fresh_store().await;
    let ticket = sample_issued("ticket-1", "tok-1");
    seed_projected_ticket(&store, &ticket).await;

    let new_constraints = vec![TicketConstraint::MaxUses { max: 5 }];
    let updated = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.constraints, default_constraints());

    append_ticket_events(
        &store,
        &ticket,
        vec![TicketEvent::ConstraintsUpdated {
            new_max_uses: Some(5),
        }],
    )
    .await;

    let updated = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.constraints, new_constraints);
    assert_eq!(
        constraints_display_label(&updated.constraints),
        "max 5 uses"
    );
    assert!(updated.cedar_policy.unwrap().contains("useCount < 5"));
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn revoke_all_for_share() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("ticket-1", "tok-1"))
        .await
        .unwrap();
    store
        .insert_issued(&StoredIssuedTicket {
            id: "ticket-2".to_string(),
            ticket: "tok-2".to_string(),
            ..sample_issued("", "")
        })
        .await
        .unwrap();

    store.revoke_all_for_share("share-1").await.unwrap();

    let list = store.list_issued().await.unwrap();
    for t in &list {
        assert_eq!(t.status, TicketStatus::Revoked);
    }
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn next_seq_starts_at_1() {
    let (store, _dir) = fresh_store().await;
    let seq = store.next_seq().await.unwrap();
    assert_eq!(seq, 1);
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn next_seq_after_inserts() {
    let (store, _dir) = fresh_store().await;
    store
        .insert_issued(&sample_issued("ticket-3", "tok-3"))
        .await
        .unwrap();
    let seq = store.next_seq().await.unwrap();
    assert_eq!(seq, 4); // "ticket-3" -> max=3, next=4
}

// ── Joined tickets ────────────────────────────────────────────────────────────

/// Spec: specs/space-identity.md § "Space Creation"
#[tokio::test]
async fn insert_and_list_joined_tickets() {
    let (store, _dir) = fresh_store().await;

    let joined = StoredJoinedTicket {
        id: "join-1".to_string(),
        share_id: "share-1".to_string(),
        ticket: "tok-1".to_string(),
        joined_at: chrono::Utc::now().to_rfc3339(),
        root_path: Some("/tmp/mirror".to_string()),
        issued_ticket_id: Some("ticket-1".to_string()),
    };
    store.insert_joined(&joined).await.unwrap();

    let list = store.list_joined().await.unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "join-1");
    assert_eq!(list[0].root_path.as_deref(), Some("/tmp/mirror"));
}

// ── Migration idempotence ─────────────────────────────────────────────────────

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn re_open_store_preserves_data() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("tickets.sqlite3");

    {
        let store = SqliteTicketStore::load(db_path.clone()).await.unwrap();
        store
            .insert_issued(&sample_issued("ticket-1", "tok-persist"))
            .await
            .unwrap();
    }

    // Re-open the same database
    let store = SqliteTicketStore::load(db_path).await.unwrap();
    let fetched = store.get_issued_by_id("ticket-1").await.unwrap().unwrap();
    assert_eq!(fetched.ticket, "tok-persist");
}

#[tokio::test]
async fn migrations_are_tracked_in_schema_migrations_table() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("tickets.sqlite3");

    let _store = SqliteTicketStore::load(db_path.clone()).await.unwrap();

    // Count how many .sql files exist in the migrations directory.
    let migrations_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sql/migrations");
    let expected: i64 = std::fs::read_dir(&migrations_dir)
        .expect("read migrations dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.ends_with(".sql")))
        .count() as i64;

    let conn = Connection::open(db_path).unwrap();
    let applied: i64 = conn
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(
        applied, expected,
        "applied migration count should match the number of .sql files on disk"
    );
}

// ── Migration file integrity ──────────────────────────────────────────────────

#[test]
fn migration_version_prefixes_are_unique() {
    let migrations_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sql/migrations");

    let mut seen: std::collections::HashMap<u32, String> = std::collections::HashMap::new();
    for entry in std::fs::read_dir(&migrations_dir).expect("read migrations dir") {
        let entry = entry.expect("dir entry");
        let filename = entry.file_name().into_string().unwrap();
        if !filename.ends_with(".sql") {
            continue;
        }
        let stem = filename.strip_suffix(".sql").unwrap().to_owned();
        let version_str: String = stem.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(version) = version_str.parse::<u32>()
            && let Some(prev) = seen.insert(version, stem.clone())
        {
            panic!(
                "duplicate migration version {}: '{}' and '{}'",
                version, prev, stem
            );
        }
    }
    assert!(
        !seen.is_empty(),
        "no migration SQL files found in {}",
        migrations_dir.display()
    );
}

// ── Cedar policy integration ──────────────────────────────────────────────────

/// Spec: specs/authorization.md § "Entitlement Security Properties"
#[tokio::test]
async fn store_and_evaluate_cedar_policy() {
    let engine = TicketPolicyEngine::new().unwrap();
    let (store, _dir) = fresh_store().await;

    let constraints = vec![TicketConstraint::MaxUses { max: 2 }];
    let policy = TicketPolicyEngine::generate_permit_policy("ticket-1", "share-1", &constraints, 0);

    let ticket = StoredIssuedTicket {
        cedar_policy: Some(policy.clone()),
        constraints: constraints.clone(),
        ..sample_issued("ticket-1", "tok-cedar")
    };
    seed_projected_ticket(&store, &ticket).await;

    // First join: allowed
    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: record.use_count,
    };
    let decision = engine.evaluate_join(
        "ticket-1",
        "share-1",
        record.cedar_policy.as_ref().unwrap(),
        &ctx,
    );
    assert!(
        decision.allowed,
        "first join should be allowed: {}",
        decision.reason
    );

    // Increment use count
    append_ticket_events(
        &store,
        &ticket,
        vec![TicketEvent::ConsumerBound {
            consumer_peer_id: "peer-a".to_string(),
        }],
    )
    .await;

    // Second join: still allowed (max: 2)
    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: record.use_count,
    };
    let decision = engine.evaluate_join(
        "ticket-1",
        "share-1",
        record.cedar_policy.as_ref().unwrap(),
        &ctx,
    );
    assert!(
        decision.allowed,
        "second join should be allowed: {}",
        decision.reason
    );

    // Increment again
    append_ticket_events(
        &store,
        &ticket,
        vec![TicketEvent::ConsumerBound {
            consumer_peer_id: "peer-b".to_string(),
        }],
    )
    .await;

    // Third join: denied (use_count=2, max=2)
    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: record.use_count,
    };
    let decision = engine.evaluate_join(
        "ticket-1",
        "share-1",
        record.cedar_policy.as_ref().unwrap(),
        &ctx,
    );
    assert!(!decision.allowed, "third join should be denied");
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Revocation"
#[tokio::test]
async fn revoked_projection_marks_ticket_unavailable() {
    let (store, _dir) = fresh_store().await;

    let constraints: Vec<TicketConstraint> = vec![];

    let ticket = StoredIssuedTicket {
        constraints,
        ..sample_issued("ticket-1", "tok-revoke")
    };
    seed_projected_ticket(&store, &ticket).await;
    append_ticket_events(&store, &ticket, vec![TicketEvent::Revoked]).await;

    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(record.status, TicketStatus::Revoked);
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Constraint System"
#[tokio::test]
async fn live_policy_mutation() {
    let engine = TicketPolicyEngine::new().unwrap();
    let (store, _dir) = fresh_store().await;

    // Start with single-use
    let constraints = vec![TicketConstraint::single_use()];
    let policy = TicketPolicyEngine::generate_permit_policy("ticket-1", "share-1", &constraints, 0);

    let ticket = StoredIssuedTicket {
        cedar_policy: Some(policy),
        constraints: constraints.clone(),
        ..sample_issued("ticket-1", "tok-mutate")
    };
    seed_projected_ticket(&store, &ticket).await;

    // Use once
    append_ticket_events(
        &store,
        &ticket,
        vec![TicketEvent::ConsumerBound {
            consumer_peer_id: "peer-a".to_string(),
        }],
    )
    .await;
    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: record.use_count,
    };
    let decision = engine.evaluate_join(
        "ticket-1",
        "share-1",
        record.cedar_policy.as_ref().unwrap(),
        &ctx,
    );
    assert!(
        !decision.allowed,
        "single-use second attempt should be denied"
    );

    // Upgrade to unlimited
    append_ticket_events(
        &store,
        &ticket,
        vec![TicketEvent::ConstraintsUpdated {
            new_max_uses: Some(100),
        }],
    )
    .await;

    // Now join should be allowed
    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    let ctx = backend_rs::ticket_policy::JoinContext {
        current_timestamp: 100,
        use_count: record.use_count,
    };
    let decision = engine.evaluate_join(
        "ticket-1",
        "share-1",
        record.cedar_policy.as_ref().unwrap(),
        &ctx,
    );
    assert!(
        decision.allowed,
        "after upgrade should be allowed: {}",
        decision.reason
    );
}
