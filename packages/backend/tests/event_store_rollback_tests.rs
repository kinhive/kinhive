//! Integration tests verifying SQLite transaction rollback on mid-batch event failures.

use std::path::{Path, PathBuf};

use anyhow::Result;
use kinhive_backend::event_emitter::{emit_strict, peer_event, ticket_event, trust_event};
use kinhive_backend::event_store::EventRecord;
use kinhive_backend::events::DomainEvent;
use kinhive_backend::peer_reducer::PeerEvent;
use kinhive_backend::ticket_policy::TicketConstraint;
use kinhive_backend::ticket_reducer::TicketEvent;
use kinhive_backend::ticket_store::SqliteTicketStore;
use kinhive_backend::trust_reducer::{TrustCaps, TrustEvent};
use tempfile::{TempDir, tempdir};

async fn fresh_store() -> Result<(SqliteTicketStore, TempDir, PathBuf)> {
    let dir = tempdir()?;
    let db_path = dir.path().join("tickets.sqlite3");
    let store = SqliteTicketStore::load(db_path.clone()).await?;
    Ok((store, dir, db_path))
}

fn exec_sql(db_path: &Path, sql: &str) -> Result<()> {
    let conn = rusqlite::Connection::open(db_path)?;
    conn.execute_batch(sql)?;
    Ok(())
}

fn count_all_events(db_path: &Path) -> Result<i64> {
    let conn = rusqlite::Connection::open(db_path)?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
    Ok(count)
}

fn max_event_id_in_db(db_path: &Path) -> Result<Option<i64>> {
    let conn = rusqlite::Connection::open(db_path)?;
    let max_id: Option<i64> = conn.query_row("SELECT MAX(id) FROM events", [], |row| row.get(0))?;
    Ok(max_id)
}

fn sample_ticket_issued_event(ticket_id: &str) -> DomainEvent {
    ticket_event(
        ticket_id,
        TicketEvent::Issued {
            ticket_id: ticket_id.to_string(),
            share_id: "share-rollback".to_string(),
            mode: "Read".to_string(),
            ticket: format!("ticket://{ticket_id}"),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            expires_at: None,
            constraints: vec![TicketConstraint::MaxUses { max: 2 }],
            cedar_policy: Some("permit(principal, action, resource);".to_string()),
            entitlement_count: 1,
            max_uses_per_entitlement: 2,
            link_expires_at: None,
        },
    )
}

fn sample_entitlement_created_event(ticket_id: &str, entitlement_id: &str) -> DomainEvent {
    ticket_event(
        ticket_id,
        TicketEvent::EntitlementCreated {
            entitlement_id: entitlement_id.to_string(),
            max_uses: 2,
            link_expires_at: None,
        },
    )
}

fn sample_consumer_bound_event(ticket_id: &str, consumer_peer_id: &str) -> DomainEvent {
    ticket_event(
        ticket_id,
        TicketEvent::ConsumerBound {
            consumer_peer_id: consumer_peer_id.to_string(),
        },
    )
}

/// Spec: specs/ticket-lifecycle.md § "Ticket Issuance"
#[tokio::test]
async fn append_events_rolls_back_same_stream_batch_on_mid_batch_failure() -> Result<()> {
    let (store, _dir, db_path) = fresh_store().await?;
    let stream_id = "ticket:t-rollback-same";

    exec_sql(
        &db_path,
        "CREATE TRIGGER fail_on_second_seq \
         BEFORE INSERT ON events \
         WHEN NEW.sequence = 2 \
         BEGIN \
             SELECT RAISE(ABORT, 'injected mid-batch failure'); \
         END;",
    )?;

    let batch = vec![
        EventRecord {
            stream_id: stream_id.to_string(),
            event_type: "TicketIssued".to_string(),
            payload: r#"{"ticket_id":"t-rollback-same"}"#.to_string(),
            metadata: None,
        },
        EventRecord {
            stream_id: stream_id.to_string(),
            event_type: "EntitlementCreated".to_string(),
            payload: r#"{"entitlement_id":"ent-1"}"#.to_string(),
            metadata: None,
        },
        EventRecord {
            stream_id: stream_id.to_string(),
            event_type: "ConsumerBound".to_string(),
            payload: r#"{"consumer_peer_id":"peer-1"}"#.to_string(),
            metadata: None,
        },
    ];

    let err = store
        .append_events(&batch)
        .await
        .expect_err("mid-batch trigger abort must fail append_events");
    assert!(
        err.to_string().contains("injected mid-batch failure"),
        "unexpected error: {err:#}"
    );

    assert!(store.load_stream(stream_id, None).await?.is_empty());
    assert_eq!(max_event_id_in_db(&db_path)?, None);
    assert_eq!(count_all_events(&db_path)?, 0);

    exec_sql(&db_path, "DROP TRIGGER fail_on_second_seq;")?;

    let stored = store.append_events(&batch).await?;
    let sequences: Vec<i64> = stored.iter().map(|event| event.sequence).collect();
    assert_eq!(sequences, vec![1, 2, 3]);

    let loaded = store.load_stream(stream_id, None).await?;
    let loaded_sequences: Vec<i64> = loaded.iter().map(|event| event.sequence).collect();
    assert_eq!(loaded_sequences, vec![1, 2, 3]);
    assert_eq!(count_all_events(&db_path)?, 3);

    Ok(())
}

/// Spec: specs/authorization.md § "Whitelist and Trust Persistence"
#[tokio::test]
async fn append_events_rolls_back_cross_stream_batch_on_mid_batch_failure() -> Result<()> {
    let (store, _dir, db_path) = fresh_store().await?;
    let ticket_stream = "ticket:t-rollback-cross";
    let peer_stream = "peer:p-rollback-cross";
    let trust_stream = "trust:alice:p-rollback-cross";

    exec_sql(
        &db_path,
        "CREATE TRIGGER fail_on_peer_stream \
         BEFORE INSERT ON events \
         WHEN NEW.stream_id = 'peer:p-rollback-cross' \
         BEGIN \
             SELECT RAISE(ABORT, 'injected cross-stream failure'); \
         END;",
    )?;

    let batch = vec![
        EventRecord {
            stream_id: ticket_stream.to_string(),
            event_type: "TicketIssued".to_string(),
            payload: r#"{"ticket_id":"t-rollback-cross"}"#.to_string(),
            metadata: None,
        },
        EventRecord {
            stream_id: peer_stream.to_string(),
            event_type: "GrantCreated".to_string(),
            payload: r#"{"node_id":"p-rollback-cross"}"#.to_string(),
            metadata: None,
        },
        EventRecord {
            stream_id: trust_stream.to_string(),
            event_type: "SpaceTrustGranted".to_string(),
            payload: r#"{"space_id":"share-1"}"#.to_string(),
            metadata: None,
        },
    ];

    let err = store
        .append_events(&batch)
        .await
        .expect_err("cross-stream trigger abort must roll back whole batch");
    assert!(
        err.to_string().contains("injected cross-stream failure"),
        "unexpected error: {err:#}"
    );

    assert!(store.load_stream(ticket_stream, None).await?.is_empty());
    assert!(store.load_stream(peer_stream, None).await?.is_empty());
    assert!(store.load_stream(trust_stream, None).await?.is_empty());
    assert_eq!(max_event_id_in_db(&db_path)?, None);
    assert_eq!(count_all_events(&db_path)?, 0);

    exec_sql(&db_path, "DROP TRIGGER fail_on_peer_stream;")?;

    let stored = store.append_events(&batch).await?;
    assert_eq!(stored.len(), 3);
    assert_eq!(stored[0].sequence, 1);
    assert_eq!(stored[1].sequence, 1);
    assert_eq!(stored[2].sequence, 1);
    assert_eq!(count_all_events(&db_path)?, 3);

    Ok(())
}

/// Spec: specs/authorization.md § "Event-Sourced State"
#[tokio::test]
async fn emit_strict_rolls_back_events_and_skips_projection_cache_refresh_on_mid_batch_failure()
-> Result<()> {
    let (store, _dir, db_path) = fresh_store().await?;
    let ticket_id = "t-strict";
    let peer_id = "p-strict";
    let trust_pair = "alice:p-strict";

    exec_sql(
        &db_path,
        "CREATE TRIGGER fail_on_strict_peer \
         BEFORE INSERT ON events \
         WHEN NEW.stream_id = 'peer:p-strict' \
         BEGIN \
             SELECT RAISE(ABORT, 'injected emit_strict failure'); \
         END;",
    )?;

    let batch = vec![
        sample_ticket_issued_event(ticket_id),
        peer_event(
            peer_id,
            PeerEvent::GrantCreated {
                node_id: peer_id.to_string(),
                share_id: "share-rollback".to_string(),
                capability: "Read".to_string(),
                entitlement_id: Some("ent-strict".to_string()),
                grant_id: kinhive_backend::services::window_service::new_grant_id(),
                epoch: 0,
            },
        ),
        trust_event(
            trust_pair,
            TrustEvent::SpaceTrustGranted {
                granter_node_id: "alice".to_string(),
                grantee_node_id: peer_id.to_string(),
                space_id: "share-rollback".to_string(),
                capabilities: TrustCaps {
                    can_discover: true,
                    can_sync_from: true,
                },
            },
        ),
    ];

    let err = emit_strict(&store, &batch)
        .await
        .expect_err("emit_strict must propagate mid-batch append failure");
    assert!(
        err.to_string().contains("injected emit_strict failure"),
        "unexpected error: {err:#}"
    );

    assert!(
        store
            .load_stream(&format!("ticket:{ticket_id}"), None)
            .await?
            .is_empty()
    );
    assert!(
        store
            .load_stream(&format!("peer:{peer_id}"), None)
            .await?
            .is_empty()
    );
    assert!(
        store
            .load_stream(&format!("trust:{trust_pair}"), None)
            .await?
            .is_empty()
    );
    assert_eq!(max_event_id_in_db(&db_path)?, None);
    assert_eq!(count_all_events(&db_path)?, 0);

    assert!(
        store
            .load_ticket_state_cache(&format!("ticket:{ticket_id}"))
            .await?
            .is_none()
    );
    assert!(
        store
            .load_peer_state_cache(&format!("peer:{peer_id}"))
            .await?
            .is_none()
    );
    assert!(
        store
            .load_trust_state_cache(&format!("trust:{trust_pair}"))
            .await?
            .is_none()
    );
    assert!(
        store
            .get_projected_issued_ticket(ticket_id)
            .await?
            .is_none()
    );

    exec_sql(&db_path, "DROP TRIGGER fail_on_strict_peer;")?;

    emit_strict(&store, &batch).await?;

    assert_eq!(count_all_events(&db_path)?, 3);
    assert!(
        store
            .load_ticket_state_cache(&format!("ticket:{ticket_id}"))
            .await?
            .is_some()
    );
    assert!(
        store
            .load_peer_state_cache(&format!("peer:{peer_id}"))
            .await?
            .is_some()
    );
    assert!(
        store
            .load_trust_state_cache(&format!("trust:{trust_pair}"))
            .await?
            .is_some()
    );
    assert!(
        store
            .get_projected_issued_ticket(ticket_id)
            .await?
            .is_some()
    );

    Ok(())
}

/// Spec: specs/authorization.md § "Event-Sourced State"
#[tokio::test]
async fn failed_emit_strict_batch_preserves_prior_committed_events_and_projection_caches()
-> Result<()> {
    let (store, _dir, db_path) = fresh_store().await?;
    let existing_ticket_id = "t-existing";
    let existing_ticket_stream = format!("ticket:{existing_ticket_id}");
    let new_peer_id = "p-new";
    let new_peer_stream = format!("peer:{new_peer_id}");

    emit_strict(&store, &[sample_ticket_issued_event(existing_ticket_id)]).await?;

    let before_events = store.load_stream(&existing_ticket_stream, None).await?;
    assert_eq!(before_events.len(), 1);
    assert_eq!(before_events[0].sequence, 1);
    assert_eq!(before_events[0].event_type, "TicketIssued");

    let before_cache = store
        .load_ticket_state_cache(&existing_ticket_stream)
        .await?
        .expect("seeded ticket cache row");
    assert_eq!(before_cache.last_sequence, 1);

    let before_max_id = store
        .max_event_id()
        .await?
        .expect("seeded store must have max_event_id");
    let before_event_count = count_all_events(&db_path)?;
    assert_eq!(before_event_count, 1);

    exec_sql(
        &db_path,
        "CREATE TRIGGER fail_on_consumer_bound \
         BEFORE INSERT ON events \
         WHEN NEW.event_type = 'ConsumerBound' \
         BEGIN \
             SELECT RAISE(ABORT, 'injected post-seed failure'); \
         END;",
    )?;

    let batch = vec![
        sample_entitlement_created_event(existing_ticket_id, "ent-next"),
        peer_event(
            new_peer_id,
            PeerEvent::Whitelisted {
                node_id: new_peer_id.to_string(),
            },
        ),
        sample_consumer_bound_event(existing_ticket_id, new_peer_id),
    ];

    let err = emit_strict(&store, &batch)
        .await
        .expect_err("mid-batch abort after seeded state must fail emit_strict");
    assert!(
        err.to_string().contains("injected post-seed failure"),
        "unexpected error: {err:#}"
    );

    let after_events = store.load_stream(&existing_ticket_stream, None).await?;
    assert_eq!(after_events.len(), 1);
    assert_eq!(after_events[0].sequence, 1);
    assert_eq!(after_events[0].event_type, "TicketIssued");

    assert!(store.load_stream(&new_peer_stream, None).await?.is_empty());
    assert!(
        store
            .load_peer_state_cache(&new_peer_stream)
            .await?
            .is_none()
    );

    assert_eq!(store.max_event_id().await?, Some(before_max_id));
    assert_eq!(count_all_events(&db_path)?, before_event_count);

    let after_cache = store
        .load_ticket_state_cache(&existing_ticket_stream)
        .await?
        .expect("existing ticket cache must remain present");
    assert_eq!(after_cache.last_sequence, before_cache.last_sequence);
    assert_eq!(after_cache.state_json, before_cache.state_json);

    exec_sql(&db_path, "DROP TRIGGER fail_on_consumer_bound;")?;

    emit_strict(&store, &batch).await?;

    let recovered_events = store.load_stream(&existing_ticket_stream, None).await?;
    let recovered_sequences: Vec<i64> = recovered_events.iter().map(|e| e.sequence).collect();
    assert_eq!(recovered_sequences, vec![1, 2, 3]);

    let updated_ticket_cache = store
        .load_ticket_state_cache(&existing_ticket_stream)
        .await?
        .expect("updated ticket cache");
    assert_eq!(updated_ticket_cache.last_sequence, 3);

    let new_peer_cache = store
        .load_peer_state_cache(&new_peer_stream)
        .await?
        .expect("new peer cache");
    assert_eq!(new_peer_cache.last_sequence, 1);
    assert!(new_peer_cache.state.whitelisted);

    Ok(())
}
