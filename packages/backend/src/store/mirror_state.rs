use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use utoipa::ToSchema;

use crate::sync::name_map::{CompatEntry, NameMapIndex};
use crate::sync::name_policy::NameMappingReason;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathKind {
    Mirrored,
    LocalExtra,
    /// Unknown path kind from a newer protocol version.
    Unknown,
}

impl PathKind {
    fn as_str(self) -> &'static str {
        match self {
            PathKind::Mirrored => "mirrored",
            PathKind::LocalExtra => "local_extra",
            PathKind::Unknown => "unknown",
        }
    }

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "mirrored" => Ok(PathKind::Mirrored),
            "local_extra" => Ok(PathKind::LocalExtra),
            other => {
                tracing::warn!(kind = other, "unknown path kind, treating as Unknown");
                Ok(PathKind::Unknown)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    IncomingSharedPathBlocked,
    FileSystemApplyError,
    /// Unknown conflict kind from a newer protocol version.
    Unknown,
}

impl ConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConflictKind::IncomingSharedPathBlocked => "incoming_shared_path_blocked",
            ConflictKind::FileSystemApplyError => "filesystem_apply_error",
            ConflictKind::Unknown => "unknown",
        }
    }

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "incoming_shared_path_blocked" => Ok(ConflictKind::IncomingSharedPathBlocked),
            "filesystem_apply_error" => Ok(ConflictKind::FileSystemApplyError),
            other => {
                tracing::warn!(kind = other, "unknown conflict kind, treating as Unknown");
                Ok(ConflictKind::Unknown)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadMirrorConfig {
    pub share_id: String,
    pub root_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorEntry {
    pub share_id: String,
    pub relative_path: String,
    pub path_kind: PathKind,
    pub content_hash: Option<String>,
    pub last_seen_revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncConflict {
    pub share_id: String,
    pub relative_path: String,
    pub kind: ConflictKind,
    pub details: String,
}

/// A persisted conflict row with its lifecycle timestamps as stored
/// (SQLite `CURRENT_TIMESTAMP`, UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSyncConflict {
    pub share_id: String,
    pub relative_path: String,
    pub kind: ConflictKind,
    pub details: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug)]
pub struct MirrorStateStore {
    db_path: PathBuf,
    connection: Arc<Mutex<Connection>>,
    /// Reverse name-map lookups for the watcher (Story 71): share → local
    /// name → wire name, seeded per share and updated on every row write.
    name_map_reverse: RwLock<HashMap<String, NameMapIndex>>,
}

pub struct MirrorEntryCursor {
    connection: Connection,
    share_id: String,
    batch_size: usize,
    last_path: Option<String>,
    finished: bool,
    buffer: VecDeque<MirrorEntry>,
}

impl MirrorEntryCursor {
    fn new(db_path: &Path, share_id: String, batch_size: usize) -> Result<Self> {
        let connection = Connection::open(db_path)?;
        Ok(Self {
            connection,
            share_id,
            batch_size: batch_size.max(1),
            last_path: None,
            finished: false,
            buffer: VecDeque::new(),
        })
    }

    fn fill_buffer(&mut self) -> Result<()> {
        if self.finished || !self.buffer.is_empty() {
            return Ok(());
        }

        let mut rows_batch = Vec::with_capacity(self.batch_size);

        if let Some(last_path) = self.last_path.as_deref() {
            let mut statement = self.connection.prepare(
                "
                SELECT share_id, relative_path, path_kind, content_hash, last_seen_revision
                FROM mirror_entries
                WHERE share_id = ?1
                  AND path_kind = 'mirrored'
                  AND relative_path > ?2
                ORDER BY relative_path ASC
                LIMIT ?3
                ",
            )?;
            let rows = statement.query_map(
                params![self.share_id, last_path, self.batch_size as i64],
                |row| {
                    Ok(MirrorEntry {
                        share_id: row.get(0)?,
                        relative_path: row.get(1)?,
                        path_kind: PathKind::from_str(&row.get::<_, String>(2)?)
                            .map_err(to_sql_err)?,
                        content_hash: row.get(3)?,
                        last_seen_revision: row.get(4)?,
                    })
                },
            )?;
            for row in rows {
                rows_batch.push(row?);
            }
        } else {
            let mut statement = self.connection.prepare(
                "
                SELECT share_id, relative_path, path_kind, content_hash, last_seen_revision
                FROM mirror_entries
                WHERE share_id = ?1
                  AND path_kind = 'mirrored'
                ORDER BY relative_path ASC
                LIMIT ?2
                ",
            )?;
            let rows =
                statement.query_map(params![self.share_id, self.batch_size as i64], |row| {
                    Ok(MirrorEntry {
                        share_id: row.get(0)?,
                        relative_path: row.get(1)?,
                        path_kind: PathKind::from_str(&row.get::<_, String>(2)?)
                            .map_err(to_sql_err)?,
                        content_hash: row.get(3)?,
                        last_seen_revision: row.get(4)?,
                    })
                })?;
            for row in rows {
                rows_batch.push(row?);
            }
        }

        if rows_batch.is_empty() {
            self.finished = true;
            return Ok(());
        }

        if let Some(last) = rows_batch.last() {
            self.last_path = Some(last.relative_path.clone());
        }
        self.buffer.extend(rows_batch);
        Ok(())
    }

    pub fn next_entry(&mut self) -> Result<Option<MirrorEntry>> {
        self.fill_buffer()?;
        Ok(self.buffer.pop_front())
    }
}

impl MirrorStateStore {
    pub async fn load(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let connection = Connection::open(&path)?;
        let store = Self {
            db_path: path,
            connection: Arc::new(Mutex::new(connection)),
            name_map_reverse: RwLock::new(HashMap::new()),
        };
        store.init_schema().await?;
        Ok(store)
    }

    /// Opens a streaming cursor over mirrored entries ordered by `relative_path`.
    ///
    /// This avoids loading all rows into memory and is intended for very large
    /// shares. Each call to `next_entry()` fetches rows in fixed-size batches.
    pub fn mirrored_entries_cursor(
        &self,
        share_id: &str,
        batch_size: usize,
    ) -> Result<MirrorEntryCursor> {
        MirrorEntryCursor::new(&self.db_path, share_id.to_string(), batch_size)
    }

    pub async fn upsert_entry(
        &self,
        share_id: &str,
        relative_path: &str,
        path_kind: PathKind,
        content_hash: Option<&str>,
        last_seen_revision: Option<&str>,
    ) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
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
            params![
                share_id,
                relative_path,
                path_kind.as_str(),
                content_hash,
                last_seen_revision,
            ],
        )?;
        Ok(())
    }

    pub async fn upsert_read_mirror_root(&self, share_id: &str, root_path: &str) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
            "
            INSERT INTO read_mirror_configs (share_id, root_path)
            VALUES (?1, ?2)
            ON CONFLICT(share_id) DO UPDATE SET
                root_path = excluded.root_path,
                updated_at = CURRENT_TIMESTAMP
            ",
            params![share_id, root_path],
        )?;
        Ok(())
    }

    pub async fn get_read_mirror_root(&self, share_id: &str) -> Result<Option<String>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT root_path
            FROM read_mirror_configs
            WHERE share_id = ?1
            ",
        )?;
        let root_path = statement
            .query_row(params![share_id], |row| row.get::<_, String>(0))
            .optional()?;
        Ok(root_path)
    }

    pub async fn list_read_mirror_configs(&self) -> Result<Vec<ReadMirrorConfig>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT share_id, root_path
            FROM read_mirror_configs
            ORDER BY share_id ASC
            ",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(ReadMirrorConfig {
                share_id: row.get(0)?,
                root_path: row.get(1)?,
            })
        })?;

        let mut configs = Vec::new();
        for row in rows {
            configs.push(row?);
        }
        Ok(configs)
    }

    /// Deletes every row this store keeps for `share_id`, in one transaction.
    pub async fn purge_share(&self, share_id: &str) -> Result<()> {
        let mut connection = self.connection.lock().await;
        let tx = connection.transaction()?;
        for table in [
            "mirror_entries",
            "sync_conflicts",
            "read_mirror_configs",
            "space_authors",
            "name_map",
        ] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE share_id = ?1"),
                params![share_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Records the hashes a purged Space referenced, so the reclamation can
    /// finish — or resume after a restart — once the document is dropped.
    pub async fn stage_blob_reclaim(&self, share_id: &str, hashes: &[String]) -> Result<()> {
        let mut connection = self.connection.lock().await;
        let tx = connection.transaction()?;
        {
            let mut statement = tx.prepare(
                "
                INSERT OR IGNORE INTO pending_blob_reclaims (share_id, hash)
                VALUES (?1, ?2)
                ",
            )?;
            for hash in hashes {
                statement.execute(params![share_id, hash])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Shares with reclaim candidates still waiting for a sweep.
    pub async fn list_pending_reclaim_shares(&self) -> Result<Vec<String>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT DISTINCT share_id
            FROM pending_blob_reclaims
            ORDER BY share_id ASC
            ",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut shares = Vec::new();
        for row in rows {
            shares.push(row?);
        }
        Ok(shares)
    }

    pub async fn list_pending_reclaims(&self, share_id: &str) -> Result<Vec<String>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT hash
            FROM pending_blob_reclaims
            WHERE share_id = ?1
            ORDER BY hash ASC
            ",
        )?;
        let rows = statement.query_map(params![share_id], |row| row.get::<_, String>(0))?;
        let mut hashes = Vec::new();
        for row in rows {
            hashes.push(row?);
        }
        Ok(hashes)
    }

    pub async fn clear_pending_reclaims(&self, share_id: &str) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
            "DELETE FROM pending_blob_reclaims WHERE share_id = ?1",
            params![share_id],
        )?;
        Ok(())
    }

    /// Content hashes a single Space recorded in the mirror projection.
    pub async fn list_referenced_hashes(&self, share_id: &str) -> Result<Vec<String>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT DISTINCT content_hash
            FROM mirror_entries
            WHERE share_id = ?1 AND content_hash IS NOT NULL
            ",
        )?;
        let rows = statement.query_map(params![share_id], |row| row.get::<_, String>(0))?;
        let mut hashes = Vec::new();
        for row in rows {
            hashes.push(row?);
        }
        Ok(hashes)
    }

    /// Content hashes every Space recorded in the mirror projection.
    pub async fn list_all_referenced_hashes(&self) -> Result<Vec<String>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT DISTINCT content_hash
            FROM mirror_entries
            WHERE content_hash IS NOT NULL
            ",
        )?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        let mut hashes = Vec::new();
        for row in rows {
            hashes.push(row?);
        }
        Ok(hashes)
    }

    pub async fn delete_entry(&self, share_id: &str, relative_path: &str) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
            "
            DELETE FROM mirror_entries
            WHERE share_id = ?1 AND relative_path = ?2
            ",
            params![share_id, relative_path],
        )?;
        Ok(())
    }

    pub async fn get_entry(
        &self,
        share_id: &str,
        relative_path: &str,
    ) -> Result<Option<MirrorEntry>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT share_id, relative_path, path_kind, content_hash, last_seen_revision
            FROM mirror_entries
            WHERE share_id = ?1 AND relative_path = ?2
            ",
        )?;

        let entry = statement
            .query_row(params![share_id, relative_path], |row| {
                Ok(MirrorEntry {
                    share_id: row.get(0)?,
                    relative_path: row.get(1)?,
                    path_kind: PathKind::from_str(&row.get::<_, String>(2)?).map_err(to_sql_err)?,
                    content_hash: row.get(3)?,
                    last_seen_revision: row.get(4)?,
                })
            })
            .optional()?;

        Ok(entry)
    }

    pub async fn record_conflict(
        &self,
        share_id: &str,
        relative_path: &str,
        kind: ConflictKind,
        details: &str,
    ) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
            "
            INSERT INTO sync_conflicts (share_id, relative_path, kind, details, active)
            VALUES (?1, ?2, ?3, ?4, 1)
            ON CONFLICT(share_id, relative_path, kind) DO UPDATE SET
                details = excluded.details,
                active = 1,
                updated_at = CURRENT_TIMESTAMP
            ",
            params![share_id, relative_path, kind.as_str(), details],
        )?;
        Ok(())
    }

    pub async fn clear_conflict(
        &self,
        share_id: &str,
        relative_path: &str,
        kind: ConflictKind,
    ) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
            "
            UPDATE sync_conflicts
            SET active = 0, updated_at = CURRENT_TIMESTAMP
            WHERE share_id = ?1 AND relative_path = ?2 AND kind = ?3
            ",
            params![share_id, relative_path, kind.as_str()],
        )?;
        Ok(())
    }

    pub async fn list_active_conflicts(&self, share_id: &str) -> Result<Vec<StoredSyncConflict>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT share_id, relative_path, kind, details, created_at, updated_at
            FROM sync_conflicts
            WHERE share_id = ?1 AND active = 1
            ORDER BY relative_path ASC
            ",
        )?;

        let rows = statement.query_map(params![share_id], |row| {
            Ok(StoredSyncConflict {
                share_id: row.get(0)?,
                relative_path: row.get(1)?,
                kind: ConflictKind::from_str(&row.get::<_, String>(2)?).map_err(to_sql_err)?,
                details: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;

        let mut conflicts = Vec::new();
        for row in rows {
            conflicts.push(row?);
        }
        Ok(conflicts)
    }

    /// Returns all `Mirrored` entries for a share, sorted ascending by `relative_path`.
    ///
    /// Pass the resulting iterator to [`reconcile_sorted`] for O(1)-per-step reconciliation.
    /// For very large shares (millions of files) this still loads all metadata into memory;
    /// a future streaming cursor would avoid that allocation entirely.
    pub async fn list_mirrored_entries_sorted(&self, share_id: &str) -> Result<Vec<MirrorEntry>> {
        let connection = self.connection.lock().await;
        let mut stmt = connection.prepare(
            "SELECT share_id, relative_path, path_kind, content_hash, last_seen_revision
             FROM mirror_entries
             WHERE share_id = ?1 AND path_kind = 'mirrored'
             ORDER BY relative_path ASC",
        )?;
        let rows = stmt.query_map(params![share_id], |row| {
            Ok(MirrorEntry {
                share_id: row.get(0)?,
                relative_path: row.get(1)?,
                path_kind: PathKind::from_str(&row.get::<_, String>(2)?).map_err(to_sql_err)?,
                content_hash: row.get(3)?,
                last_seen_revision: row.get(4)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Returns the relative paths of all `LocalExtra` entries for a share.
    ///
    /// Use the result to build a `HashSet` to pass into the reconciler.
    pub async fn list_local_extra_paths(&self, share_id: &str) -> Result<Vec<String>> {
        let connection = self.connection.lock().await;
        let mut stmt = connection.prepare(
            "SELECT relative_path FROM mirror_entries
             WHERE share_id = ?1 AND path_kind = 'local_extra'
             ORDER BY relative_path ASC",
        )?;
        let rows = stmt.query_map(params![share_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
    }

    // ── Per-space AuthorId mapping ───────────────────────────────────────────

    /// Store a per-space AuthorId. Replaces any existing mapping.
    pub async fn upsert_space_author(&self, share_id: &str, author_id: &str) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute(
            "INSERT INTO space_authors (share_id, author_id)
             VALUES (?1, ?2)
             ON CONFLICT(share_id) DO UPDATE SET author_id = excluded.author_id",
            params![share_id, author_id],
        )?;
        Ok(())
    }

    /// Retrieve the per-space AuthorId, if one has been stored.
    pub async fn get_space_author(&self, share_id: &str) -> Result<Option<String>> {
        let connection = self.connection.lock().await;
        let result = connection
            .query_row(
                "SELECT author_id FROM space_authors WHERE share_id = ?1",
                params![share_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(result)
    }

    // ── Name map (Story 71) ───────────────────────────────────────────────────

    /// Record one name-map row: the local name a wire path materialized under,
    /// or that it could not be materialized at all (`local_path = NULL`).
    pub async fn upsert_name_map(&self, share_id: &str, entry: &CompatEntry) -> Result<()> {
        {
            let connection = self.connection.lock().await;
            connection.execute(
                "
                INSERT INTO name_map (share_id, wire_path, local_path, reason)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(share_id, wire_path) DO UPDATE SET
                    local_path = excluded.local_path,
                    reason = excluded.reason,
                    updated_at = CURRENT_TIMESTAMP
                ",
                params![
                    share_id,
                    entry.wire_path.as_slice(),
                    entry.local_path.as_deref(),
                    entry.reason.as_str(),
                ],
            )?;
        }
        if let Some(local) = &entry.local_path
            && let Ok(mut cache) = self.name_map_reverse.write()
        {
            cache
                .entry(share_id.to_string())
                .or_default()
                .insert(&CompatEntry {
                    wire_path: entry.wire_path.clone(),
                    local_path: Some(local.clone()),
                    reason: entry.reason,
                });
        }
        Ok(())
    }

    /// All name-map rows of a share, ordered by wire path.
    pub async fn list_name_map(&self, share_id: &str) -> Result<Vec<CompatEntry>> {
        let connection = self.connection.lock().await;
        let mut stmt = connection.prepare(
            "SELECT wire_path, local_path, reason FROM name_map
             WHERE share_id = ?1 ORDER BY wire_path ASC",
        )?;
        let rows = stmt.query_map(params![share_id], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, Option<Vec<u8>>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (wire_path, local_path, reason) = row?;
            if let Some(reason) = NameMappingReason::from_code(&reason) {
                entries.push(CompatEntry {
                    wire_path,
                    local_path,
                    reason,
                });
            }
        }
        Ok(entries)
    }

    /// Seed the in-memory reverse index of a share from the persisted rows.
    pub async fn prime_name_map_cache(&self, share_id: &str) -> Result<()> {
        let rows = self.list_name_map(share_id).await?;
        if let Ok(mut cache) = self.name_map_reverse.write() {
            cache.insert(share_id.to_string(), NameMapIndex::from_rows(rows));
        }
        Ok(())
    }

    /// Map a local path back to its wire form through recorded rows only:
    /// aliases map back to their original keys and unrecorded names map to
    /// themselves. `None` means the share has no name map loaded.
    pub fn reverse_wire_path(&self, share_id: &str, local: &[u8]) -> Option<Vec<u8>> {
        let cache = self.name_map_reverse.read().ok()?;
        cache
            .get(share_id)
            .and_then(|index| index.reverse_lookup(local))
    }

    async fn init_schema(&self) -> Result<()> {
        let connection = self.connection.lock().await;
        connection.execute_batch(
            "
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
            ",
        )?;
        Ok(())
    }
}

fn to_sql_err(err: anyhow::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            err.to_string(),
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn persists_entries_and_conflicts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");

        let store = MirrorStateStore::load(path.clone())
            .await
            .expect("load store");
        store
            .upsert_entry(
                "share-1",
                "photos/a.jpg",
                PathKind::Mirrored,
                Some("hash-a"),
                Some("rev-1"),
            )
            .await
            .expect("upsert entry");
        store
            .record_conflict(
                "share-1",
                "photos/asd.qwe",
                ConflictKind::IncomingSharedPathBlocked,
                "local-only file blocks incoming shared path",
            )
            .await
            .expect("record conflict");

        let reloaded = MirrorStateStore::load(path).await.expect("reload store");
        let entry = reloaded
            .get_entry("share-1", "photos/a.jpg")
            .await
            .expect("get entry")
            .expect("entry exists");
        assert_eq!(entry.path_kind, PathKind::Mirrored);
        assert_eq!(entry.content_hash.as_deref(), Some("hash-a"));

        let conflicts = reloaded
            .list_active_conflicts("share-1")
            .await
            .expect("list conflicts");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind, ConflictKind::IncomingSharedPathBlocked);
    }

    #[tokio::test]
    async fn clear_conflict_marks_it_inactive() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");

        let store = MirrorStateStore::load(path).await.expect("load store");
        store
            .record_conflict(
                "share-1",
                "photos/asd.qwe",
                ConflictKind::IncomingSharedPathBlocked,
                "blocked",
            )
            .await
            .expect("record conflict");
        store
            .clear_conflict(
                "share-1",
                "photos/asd.qwe",
                ConflictKind::IncomingSharedPathBlocked,
            )
            .await
            .expect("clear conflict");

        let conflicts = store
            .list_active_conflicts("share-1")
            .await
            .expect("list conflicts");
        assert!(conflicts.is_empty());
    }

    #[tokio::test]
    async fn mirrored_entries_cursor_streams_sorted_entries_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");

        let store = MirrorStateStore::load(path).await.expect("load store");
        store
            .upsert_entry(
                "share-1",
                "zeta.jpg",
                PathKind::Mirrored,
                Some("hash-z"),
                Some("rev-z"),
            )
            .await
            .expect("upsert zeta");
        store
            .upsert_entry(
                "share-1",
                "alpha.jpg",
                PathKind::Mirrored,
                Some("hash-a"),
                Some("rev-a"),
            )
            .await
            .expect("upsert alpha");
        store
            .upsert_entry(
                "share-1",
                "local-only.txt",
                PathKind::LocalExtra,
                None,
                None,
            )
            .await
            .expect("upsert local extra");

        let mut cursor = store.mirrored_entries_cursor("share-1", 1).expect("cursor");

        let first = cursor.next_entry().expect("next first").expect("row 1");
        let second = cursor.next_entry().expect("next second").expect("row 2");
        let third = cursor.next_entry().expect("next third");

        assert_eq!(first.relative_path, "alpha.jpg");
        assert_eq!(second.relative_path, "zeta.jpg");
        assert!(
            third.is_none(),
            "cursor should be exhausted after two mirrored rows"
        );
    }

    #[tokio::test]
    async fn persists_and_lists_read_mirror_configs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");

        let store = MirrorStateStore::load(path).await.expect("load store");
        store
            .upsert_read_mirror_root("share-a", "/tmp/a")
            .await
            .expect("upsert a");
        store
            .upsert_read_mirror_root("share-b", "/tmp/b")
            .await
            .expect("upsert b");
        store
            .upsert_read_mirror_root("share-a", "/tmp/a2")
            .await
            .expect("update a");

        let root_a = store
            .get_read_mirror_root("share-a")
            .await
            .expect("get root a")
            .expect("root a exists");
        assert_eq!(root_a, "/tmp/a2");

        let configs = store
            .list_read_mirror_configs()
            .await
            .expect("list configs");
        assert_eq!(configs.len(), 2);
        assert_eq!(configs[0].share_id, "share-a");
        assert_eq!(configs[1].share_id, "share-b");
    }

    /// Spec: specs/space-identity.md § "Per-Space Author Identity"
    #[tokio::test]
    async fn space_author_upsert_and_lookup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path).await.expect("load store");

        // No author yet
        let result = store.get_space_author("share-1").await.expect("get");
        assert!(result.is_none());

        // Store one
        store
            .upsert_space_author("share-1", "author-abc")
            .await
            .expect("upsert");
        let result = store.get_space_author("share-1").await.expect("get");
        assert_eq!(result.as_deref(), Some("author-abc"));

        // Upsert replaces
        store
            .upsert_space_author("share-1", "author-xyz")
            .await
            .expect("upsert replace");
        let result = store.get_space_author("share-1").await.expect("get");
        assert_eq!(result.as_deref(), Some("author-xyz"));

        // Different share is independent
        let result = store.get_space_author("share-2").await.expect("get");
        assert!(result.is_none());
    }

    /// Name-map rows round-trip through the store and drive the watcher's
    /// reverse lookups: aliases map back to their original wire keys and
    /// unrecorded names map to themselves.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-012)
    #[tokio::test]
    async fn name_map_round_trips_and_reverses_aliases() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path.clone())
            .await
            .expect("load store");

        let alias = CompatEntry {
            wire_path: b"a.txt".to_vec(),
            local_path: Some("a\u{F000} (case conflict 1).txt".as_bytes().to_vec()),
            reason: NameMappingReason::CaseCollision,
        };
        let skipped = CompatEntry {
            wire_path: b"link/x".to_vec(),
            local_path: None,
            reason: NameMappingReason::ContainmentRefused,
        };
        store
            .upsert_name_map("share-1", &alias)
            .await
            .expect("upsert alias");
        store
            .upsert_name_map("share-1", &skipped)
            .await
            .expect("upsert not-materialized");

        let rows = store.list_name_map("share-1").await.expect("list");
        assert_eq!(rows.len(), 2);
        assert!(rows.contains(&alias));
        assert!(rows.contains(&skipped));

        store
            .prime_name_map_cache("share-1")
            .await
            .expect("prime cache");
        assert_eq!(
            store.reverse_wire_path("share-1", alias.local_path.as_deref().unwrap()),
            Some(b"a.txt".to_vec())
        );
        assert_eq!(
            store.reverse_wire_path("share-1", b"plain.txt"),
            Some(b"plain.txt".to_vec())
        );
        assert_eq!(
            store.reverse_wire_path("share-unknown", b"plain.txt"),
            None,
            "unprimed shares have no reverse mapping"
        );
    }

    #[tokio::test]
    async fn staged_blob_reclaims_survive_a_reload_and_leave_purged_rows_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path.clone())
            .await
            .expect("load store");

        store
            .stage_blob_reclaim("share-doomed", &["hash-a".to_owned(), "hash-b".to_owned()])
            .await
            .expect("stage reclaim");
        store
            .upsert_entry(
                "share-doomed",
                "a.bin",
                PathKind::Mirrored,
                Some("hash-a"),
                None,
            )
            .await
            .expect("upsert entry");
        store
            .upsert_entry(
                "share-live",
                "b.bin",
                PathKind::Mirrored,
                Some("hash-b"),
                None,
            )
            .await
            .expect("upsert live entry");

        assert_eq!(
            store
                .list_referenced_hashes("share-doomed")
                .await
                .expect("references"),
            vec!["hash-a".to_owned()]
        );
        let mut live = store
            .list_all_referenced_hashes()
            .await
            .expect("all references");
        live.sort();
        assert_eq!(live, vec!["hash-a".to_owned(), "hash-b".to_owned()]);

        store.purge_share("share-doomed").await.expect("purge rows");
        assert!(
            store
                .list_referenced_hashes("share-doomed")
                .await
                .expect("references after purge")
                .is_empty()
        );

        let reloaded = MirrorStateStore::load(path).await.expect("reload store");
        assert_eq!(
            reloaded
                .list_pending_reclaim_shares()
                .await
                .expect("pending shares"),
            vec!["share-doomed".to_owned()],
            "a staged reclamation must outlive the purge and the process"
        );
        assert_eq!(
            reloaded
                .list_pending_reclaims("share-doomed")
                .await
                .expect("pending hashes"),
            vec!["hash-a".to_owned(), "hash-b".to_owned()]
        );

        reloaded
            .clear_pending_reclaims("share-doomed")
            .await
            .expect("clear");
        assert!(
            reloaded
                .list_pending_reclaim_shares()
                .await
                .expect("pending after clear")
                .is_empty()
        );
    }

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
