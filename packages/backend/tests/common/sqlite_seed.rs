//! Reusable SQLite batch-insert helpers for test fixture seeding.
//!
//! Uses a single transaction with a prepared statement for fast bulk inserts,
//! avoiding per-row async overhead from `MirrorStateStore::upsert_entry`.

use std::collections::HashMap;

use kinhive_backend::trust_reducer::{TrustCaps, TrustGrant, TrustState};
use rusqlite::{Connection, params};

/// Batch-insert mirror entries into an existing (schema-initialised) database.
///
/// Each entry gets path `file_{i:06}.txt`, hash `{hash_prefix}_{i:06}`, and
/// revision `rev_{i:06}`.
pub fn batch_insert_mirror_entries(
    db_path: &std::path::Path,
    share_id: &str,
    count: u64,
    hash_prefix: &str,
) {
    batch_insert_mirror_entries_with(
        db_path,
        share_id,
        count,
        |i| format!("file_{:06}.txt", i),
        |i| format!("{hash_prefix}_{i:06}"),
    );
}

/// Batch-insert mirror entries with caller-chosen paths and content hashes.
///
/// Revisions follow [`batch_insert_mirror_entries`]. A test that needs tracked
/// state matching a remote manifest exactly passes both, so the reconcile plans
/// nothing.
pub fn batch_insert_mirror_entries_with(
    db_path: &std::path::Path,
    share_id: &str,
    count: u64,
    path_for: impl Fn(u64) -> String,
    hash_for: impl Fn(u64) -> String,
) {
    let mut connection = Connection::open(db_path).expect("open sqlite db for batch insert");
    let transaction = connection.transaction().expect("start sqlite transaction");
    let mut statement = transaction
        .prepare(
            "
            INSERT INTO mirror_entries (
                share_id, relative_path, path_kind, content_hash, last_seen_revision
            ) VALUES (?1, ?2, ?3, ?4, ?5)
            ON CONFLICT(share_id, relative_path) DO UPDATE SET
                path_kind = excluded.path_kind,
                content_hash = excluded.content_hash,
                last_seen_revision = excluded.last_seen_revision,
                updated_at = CURRENT_TIMESTAMP
            ",
        )
        .expect("prepare mirror_entries insert statement");

    for i in 0..count {
        statement
            .execute(params![
                share_id,
                path_for(i),
                "mirrored",
                hash_for(i),
                format!("rev_{:06}", i),
            ])
            .expect("insert mirror entry");
    }

    drop(statement);
    transaction
        .commit()
        .expect("commit mirror entries transaction");
}

/// Batch-insert name-map rows into an existing (schema-initialised) database.
///
/// Row `i` maps wire path `d{i % 10}/f{i:06}.txt` to the aliased local name
/// `d{i % 10}/f{i:06}_.txt` (tiny names, alias present on every row).
pub fn batch_insert_name_map(db_path: &std::path::Path, share_id: &str, count: u64) {
    let mut connection =
        Connection::open(db_path).expect("open sqlite db for name-map batch insert");
    let transaction = connection
        .transaction()
        .expect("start name-map sqlite transaction");
    let mut statement = transaction
        .prepare(
            "
            INSERT INTO name_map (share_id, wire_path, local_path, reason)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(share_id, wire_path) DO UPDATE SET
                local_path = excluded.local_path,
                reason = excluded.reason,
                updated_at = CURRENT_TIMESTAMP
            ",
        )
        .expect("prepare name_map insert statement");

    for i in 0..count {
        statement
            .execute(params![
                share_id,
                name_map_wire_path(i).into_bytes(),
                name_map_local_path(i).into_bytes(),
                "ForbiddenChar",
            ])
            .expect("insert name_map row");
    }

    drop(statement);
    transaction.commit().expect("commit name_map transaction");
}

/// Wire path used by [`batch_insert_name_map`] row `i`.
pub fn name_map_wire_path(i: u64) -> String {
    format!("d{}/f{:06}.txt", i % 10, i)
}

/// Aliased local name used by [`batch_insert_name_map`] row `i`.
pub fn name_map_local_path(i: u64) -> String {
    format!("d{}/f{:06}_.txt", i % 10, i)
}

/// Batch-append events to an existing (schema-initialised) event store.
///
/// Stream `stream_id` receives `count` events with contiguous `sequence`
/// numbers starting at 1; `payload_for(i)` builds event `i`'s payload and
/// `event_type` is written verbatim. One transaction, one prepared statement —
/// the same shape as the other seeders, so the cost lands in the seed rather
/// than in the measurement.
pub fn batch_append_events(
    db_path: &std::path::Path,
    stream_id: &str,
    count: u64,
    event_type: &str,
    payload_for: impl Fn(u64) -> String,
) {
    let mut connection = Connection::open(db_path).expect("open sqlite db for event seed");
    let transaction = connection
        .transaction()
        .expect("start event seed transaction");
    let mut statement = transaction
        .prepare(
            "
            INSERT INTO events (stream_id, event_type, payload, metadata, sequence)
            VALUES (?1, ?2, ?3, NULL, ?4)
            ",
        )
        .expect("prepare events insert statement");

    for i in 0..count {
        statement
            .execute(params![stream_id, event_type, payload_for(i), i as i64 + 1])
            .expect("insert event");
    }

    drop(statement);
    transaction.commit().expect("commit event seed transaction");
}

/// Batch-insert trust state cache rows into an existing (schema-initialised)
/// database.
///
/// Row `i` is the `trust:{granter}:{grantee}` stream for grantee `grantee`,
/// granter [`trust_granter_id`]`(i)`, carrying `grants_per_row` space grants.
/// The grantee is the node that queries `list_discoverable`, so every seeded
/// row is a candidate the endpoint must decode.
///
/// `state_json` is a serialized [`TrustState`], not a hand-written literal: the
/// column is decoded back into that type by `list_all_trust_state_cache_rows`, so
/// building the value through the domain type makes a cached-shape change break
/// this fixture at compile time instead of as a decode error at query time.
pub fn batch_insert_trust_state_cache(
    db_path: &std::path::Path,
    grantee: &str,
    rows: u64,
    grants_per_row: u64,
) {
    let mut connection = Connection::open(db_path).expect("open sqlite db for trust cache seed");
    let transaction = connection
        .transaction()
        .expect("start trust cache seed transaction");
    let mut statement = transaction
        .prepare(
            "
            INSERT INTO trust_state_cache (stream_id, state_json, last_sequence, updated_at)
            VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            ON CONFLICT(stream_id) DO UPDATE SET
                state_json = excluded.state_json,
                last_sequence = excluded.last_sequence,
                updated_at = excluded.updated_at
            ",
        )
        .expect("prepare trust cache insert statement");

    for i in 0..rows {
        let granter = trust_granter_id(i);
        let mut grants = HashMap::with_capacity(grants_per_row as usize);
        for g in 0..grants_per_row {
            grants.insert(
                format!("space-{i:03}-{g:03}"),
                TrustGrant {
                    capabilities: TrustCaps {
                        can_discover: true,
                        can_sync_from: true,
                    },
                    bundle_id: None,
                },
            );
        }
        let state_json = serde_json::to_string(&TrustState {
            grants,
            ..TrustState::empty()
        })
        .expect("encode seed trust state");
        statement
            .execute(params![
                format!("trust:{granter}:{grantee}"),
                state_json,
                grants_per_row as i64
            ])
            .expect("insert trust cache row");
    }

    drop(statement);
    transaction
        .commit()
        .expect("commit trust cache seed transaction");
}

/// Granter node id used by [`batch_insert_trust_state_cache`] row `i`.
pub fn trust_granter_id(i: u64) -> String {
    format!("granter-{i:03}")
}
