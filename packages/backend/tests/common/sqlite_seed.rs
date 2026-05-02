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
