//! Schema creation for the mirror-state database.
//!
//! Every statement is idempotent, so opening a database written by an earlier
//! build creates the tables that build did not know about and leaves its rows
//! in place.

use anyhow::Result;

use super::MirrorStateStore;

const SCHEMA_SQL: &str = "
            PRAGMA journal_mode = WAL;

            CREATE TABLE IF NOT EXISTS mirror_entries (
                share_id TEXT NOT NULL,
                relative_path TEXT NOT NULL,
                path_kind TEXT NOT NULL,
                content_hash TEXT,
                last_seen_revision TEXT,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (share_id, relative_path)
            );

            CREATE INDEX IF NOT EXISTS idx_mirror_entries_share_kind_path
            ON mirror_entries(share_id, path_kind, relative_path);

            CREATE TABLE IF NOT EXISTS sync_conflicts (
                share_id TEXT NOT NULL,
                relative_path TEXT NOT NULL,
                kind TEXT NOT NULL,
                details TEXT NOT NULL,
                active INTEGER NOT NULL DEFAULT 1,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (share_id, relative_path, kind)
            );

            CREATE TABLE IF NOT EXISTS read_mirror_configs (
                share_id TEXT NOT NULL PRIMARY KEY,
                root_path TEXT NOT NULL,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS space_authors (
                share_id TEXT NOT NULL PRIMARY KEY,
                author_id TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS name_map (
                share_id TEXT NOT NULL,
                wire_path BLOB NOT NULL,
                local_path BLOB,
                reason TEXT NOT NULL,
                created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (share_id, wire_path)
            );

            CREATE INDEX IF NOT EXISTS idx_name_map_share_local
            ON name_map(share_id, local_path);

            CREATE TABLE IF NOT EXISTS pending_blob_reclaims (
                share_id TEXT NOT NULL,
                hash TEXT NOT NULL,
                staged_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                PRIMARY KEY (share_id, hash)
            );
            ";

impl MirrorStateStore {
    /// Creates the tables this build uses but the database may not have yet.
    pub(super) async fn init_schema(&self) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute_batch(SCHEMA_SQL)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    use super::MirrorStateStore;
    use crate::store::mirror_state::{ConflictKind, PathKind};

    /// A database written before the read-mirror, per-space-author, name-map
    /// and blob-reclaim tables existed still opens: the missing tables are
    /// created and every row the old build wrote stays readable.
    #[tokio::test]
    async fn opening_an_old_schema_database_creates_current_tables_and_keeps_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");

        {
            let connection = Connection::open(&path).expect("create old-schema db");
            connection
                .execute_batch(
                    "
                    CREATE TABLE mirror_entries (
                        share_id TEXT NOT NULL,
                        relative_path TEXT NOT NULL,
                        path_kind TEXT NOT NULL,
                        content_hash TEXT,
                        last_seen_revision TEXT,
                        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                        PRIMARY KEY (share_id, relative_path)
                    );

                    CREATE TABLE sync_conflicts (
                        share_id TEXT NOT NULL,
                        relative_path TEXT NOT NULL,
                        kind TEXT NOT NULL,
                        details TEXT NOT NULL,
                        active INTEGER NOT NULL DEFAULT 1,
                        created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                        PRIMARY KEY (share_id, relative_path, kind)
                    );

                    INSERT INTO mirror_entries (
                        share_id, relative_path, path_kind, content_hash, last_seen_revision
                    ) VALUES ('share-old', 'photos/a.jpg', 'mirrored', 'hash-a', 'rev-1');

                    INSERT INTO sync_conflicts (share_id, relative_path, kind, details)
                    VALUES ('share-old', 'photos/b.jpg', 'filesystem_apply_error', 'disk full');
                    ",
                )
                .expect("seed old-schema rows");
        }

        let store = MirrorStateStore::load(path.clone())
            .await
            .expect("open old-schema store");

        let entry = store
            .get_entry("share-old", "photos/a.jpg")
            .await
            .expect("entry after opening the old schema")
            .expect("the old row survives");
        assert_eq!(entry.path_kind, PathKind::Mirrored);
        assert_eq!(entry.content_hash.as_deref(), Some("hash-a"));
        assert_eq!(entry.last_seen_revision.as_deref(), Some("rev-1"));

        let conflicts = store
            .list_active_conflicts("share-old")
            .await
            .expect("conflicts after opening the old schema");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind, ConflictKind::FileSystemApplyError);
        assert_eq!(conflicts[0].details, "disk full");

        store
            .upsert_read_mirror_root("share-old", "/mirror")
            .await
            .expect("read mirror root into the new table");
        assert_eq!(
            store
                .get_read_mirror_root("share-old")
                .await
                .expect("read mirror root"),
            Some("/mirror".to_owned())
        );
        store
            .upsert_space_author("share-old", "author-1")
            .await
            .expect("space author into the new table");
        assert_eq!(
            store
                .get_space_author("share-old")
                .await
                .expect("space author"),
            Some("author-1".to_owned())
        );
        store
            .stage_blob_reclaim("share-old", &["hash-a".to_owned()])
            .await
            .expect("reclaim into the new table");
        assert_eq!(
            store
                .list_pending_reclaims("share-old")
                .await
                .expect("pending reclaims"),
            vec!["hash-a".to_owned()]
        );

        let connection = Connection::open(&path).expect("reopen migrated db");
        let mut statement = connection
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .expect("prepare table list");
        let tables: Vec<String> = statement
            .query_map([], |row| row.get(0))
            .expect("query table list")
            .collect::<rusqlite::Result<Vec<String>>>()
            .expect("collect table list");
        assert_eq!(
            tables,
            vec![
                "mirror_entries".to_owned(),
                "name_map".to_owned(),
                "pending_blob_reclaims".to_owned(),
                "read_mirror_configs".to_owned(),
                "space_authors".to_owned(),
                "sync_conflicts".to_owned(),
            ]
        );
    }
}
