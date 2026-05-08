//! Integration tests for the SQLite ticket store and migration surface.
//!
//! Spec: specs/ticket-lifecycle.md § "Ticket Issuance"

use rusqlite::{Connection, OptionalExtension};
use tempfile::tempdir;

use backend_rs::event_emitter::{emit, ticket_event};
use backend_rs::ticket_policy::{
    TicketConstraint, TicketPolicyEngine, TicketStatus, constraints_display_label,
    default_constraints,
};
use backend_rs::ticket_reducer::TicketEvent;
use backend_rs::ticket_store::{SqliteTicketStore, StoredIssuedTicket, StoredJoinedTicket};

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

fn table_exists(db: &Connection, table: &str) -> anyhow::Result<bool> {
    let found: Option<i64> = db
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

#[tokio::test]
async fn projected_ticket_can_be_loaded_by_id() {
    let (store, _dir) = fresh_store().await;
    let ticket = sample_issued("ticket-1", "iroh-ticket-abc");

    seed_projected_ticket(&store, &ticket).await;

    let fetched = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched.id, "ticket-1");
    assert_eq!(fetched.ticket, "iroh-ticket-abc");
    assert_eq!(fetched.status, TicketStatus::Pending);
}

#[tokio::test]
async fn next_seq_starts_at_1() {
    let (store, _dir) = fresh_store().await;
    assert_eq!(store.next_seq().await.unwrap(), 1);
}

#[tokio::test]
async fn next_seq_accounts_for_event_stream_and_joined_tickets() {
    let (store, _dir) = fresh_store().await;

    seed_projected_ticket(&store, &sample_issued("ticket-3", "tok-3")).await;
    assert_eq!(store.next_seq().await.unwrap(), 4);

    store
        .insert_joined(&StoredJoinedTicket {
            id: "ticket-8".to_string(),
            share_id: "share-joined".to_string(),
            ticket: "joined-ticket".to_string(),
            joined_at: chrono::Utc::now().to_rfc3339(),
            root_path: Some("/tmp/mirror".to_string()),
            issued_ticket_id: Some("ticket-3".to_string()),
        })
        .await
        .unwrap();

    assert_eq!(store.next_seq().await.unwrap(), 9);
}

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

    let listed = store.list_joined().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, joined.id);
    assert_eq!(listed[0].share_id, joined.share_id);
}

#[tokio::test]
async fn migrations_are_tracked_in_schema_migrations_table() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("tickets.sqlite3");

    let _store = SqliteTicketStore::load(db_path.clone()).await.unwrap();

    let migrations_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sql/migrations");
    let expected: i64 = std::fs::read_dir(&migrations_dir)
        .expect("read migrations dir")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.ends_with(".sql"))
        })
        .count() as i64;

    let conn = Connection::open(db_path).unwrap();
    let applied: i64 = conn
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(applied, expected);
}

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

#[tokio::test]
async fn phase_d_migration_drops_legacy_tables_and_keeps_joined_tickets() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("tickets.sqlite3");

    let _store = SqliteTicketStore::load(db_path.clone()).await.unwrap();
    let conn = Connection::open(db_path).unwrap();

    assert!(!table_exists(&conn, "issued_tickets").unwrap());
    assert!(!table_exists(&conn, "entitlements").unwrap());
    assert!(!table_exists(&conn, "peer_grants").unwrap());
    assert!(!table_exists(&conn, "issued_ticket_consumers").unwrap());
    assert!(table_exists(&conn, "joined_tickets").unwrap());
    assert!(table_exists(&conn, "events").unwrap());
    assert!(table_exists(&conn, "snapshots").unwrap());
    assert!(table_exists(&conn, "ticket_state_cache").unwrap());
    assert!(table_exists(&conn, "peer_state_cache").unwrap());
}

#[tokio::test]
async fn phase_d_migration_upgrades_existing_phase_c_database_without_dropping_joined_tickets() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("tickets.sqlite3");
    let migrations_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sql/migrations");

    {
        let conn = Connection::open(&db_path).unwrap();
        for version in 0..=3 {
            let migration = std::fs::read_to_string(
                std::fs::read_dir(&migrations_dir)
                    .expect("read migrations dir")
                    .filter_map(|entry| entry.ok())
                    .map(|entry| entry.path())
                    .find(|path| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(|name| name.starts_with(&format!("{version:04}")))
                    })
                    .expect("migration file"),
            )
            .expect("read migration");
            conn.execute_batch(&migration).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations(version, name, applied_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![
                    version,
                    format!("{version:04}_seeded"),
                    chrono::Utc::now().to_rfc3339()
                ],
            )
            .unwrap();
        }

        conn.execute(
            "INSERT INTO issued_tickets \
             (id, share_id, mode, ticket, status, created_at, constraints) \
             VALUES ('ticket-1', 'share-1', 'Read', 'tok-1', 'pending', '2026-01-01T00:00:00Z', '[]')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entitlements \
             (entitlement_id, issued_ticket_id, status, max_uses, use_count, created_at) \
             VALUES ('ent-1', 'ticket-1', 'pending', 1, 0, '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO peer_grants \
             (node_id, share_id, capability, granted_at, updated_at) \
             VALUES ('peer-1', 'share-1', 'read', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO issued_ticket_consumers \
             (ticket_id, consumer_peer_id, joined_at) \
             VALUES ('ticket-1', 'peer-1', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO joined_tickets \
             (id, share_id, ticket, joined_at, root_path, issued_ticket_id) \
             VALUES ('joined-1', 'share-joined', 'joined-ticket', '2026-01-02T00:00:00Z', '/tmp/joined', 'ticket-1')",
            [],
        )
        .unwrap();
    }

    let store = SqliteTicketStore::load(db_path.clone()).await.unwrap();
    let joined = store.list_joined().await.unwrap();
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].id, "joined-1");
    drop(store);

    let conn = Connection::open(db_path).unwrap();
    assert!(!table_exists(&conn, "issued_tickets").unwrap());
    assert!(!table_exists(&conn, "entitlements").unwrap());
    assert!(!table_exists(&conn, "peer_grants").unwrap());
    assert!(!table_exists(&conn, "issued_ticket_consumers").unwrap());
    assert!(table_exists(&conn, "joined_tickets").unwrap());
    assert!(table_exists(&conn, "events").unwrap());
    assert!(table_exists(&conn, "snapshots").unwrap());
    assert!(table_exists(&conn, "ticket_state_cache").unwrap());
    assert!(table_exists(&conn, "peer_state_cache").unwrap());
}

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

    let record = store
        .get_projected_issued_ticket("ticket-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(constraints_display_label(&record.constraints), "max 2 uses");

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
    assert!(decision.allowed);
}
