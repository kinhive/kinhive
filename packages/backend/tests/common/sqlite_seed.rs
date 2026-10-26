//! Reusable SQLite batch-insert helpers for test fixture seeding.
//!
//! Uses a single transaction with a prepared statement for fast bulk inserts,
//! avoiding per-row async overhead from `MirrorStateStore::upsert_entry`.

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
                format!("file_{:06}.txt", i),
                "mirrored",
                format!("{hash_prefix}_{:06}", i),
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
