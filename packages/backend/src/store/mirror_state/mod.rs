mod migrations;

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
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
    /// A shared path this node has metadata for but does not download: the
    /// path is selected out by the local `.kinhive-select`, so the row carries
    /// the content hash and revision without a local file behind it.
    Available,
    /// A mirrored path whose local file was removed on purpose. The row keeps
    /// the content hash and revision, so the path stays part of the selection
    /// and a restore costs no network fetch while the blob is still stored.
    ///
    /// Distinct from [`Self::Available`] because the reconciler re-materializes
    /// an available path the selection includes: a freed path must survive a
    /// cycle untouched until the user restores it.
    Freed,
    /// Unknown path kind from a newer protocol version.
    Unknown,
}

impl PathKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PathKind::Mirrored => "mirrored",
            PathKind::LocalExtra => "local_extra",
            PathKind::Available => "available",
            PathKind::Freed => "freed",
            PathKind::Unknown => "unknown",
        }
    }

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "mirrored" => Ok(PathKind::Mirrored),
            "local_extra" => Ok(PathKind::LocalExtra),
            "available" => Ok(PathKind::Available),
            "freed" => Ok(PathKind::Freed),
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
    /// The blob of an incoming file could not be fetched from any provider.
    ContentFetchFailed,
    /// Unknown conflict kind from a newer protocol version.
    Unknown,
}

impl ConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConflictKind::IncomingSharedPathBlocked => "incoming_shared_path_blocked",
            ConflictKind::FileSystemApplyError => "filesystem_apply_error",
            ConflictKind::ContentFetchFailed => "content_fetch_failed",
            ConflictKind::Unknown => "unknown",
        }
    }

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "incoming_shared_path_blocked" => Ok(ConflictKind::IncomingSharedPathBlocked),
            "filesystem_apply_error" => Ok(ConflictKind::FileSystemApplyError),
            "content_fetch_failed" => Ok(ConflictKind::ContentFetchFailed),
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

const SQLITE_BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const UPSERT_ENTRY_SQL: &str = "
    INSERT INTO mirror_entries (
        share_id, relative_path, path_kind, content_hash, last_seen_revision
    ) VALUES (?1, ?2, ?3, ?4, ?5)
    ON CONFLICT(share_id, relative_path) DO UPDATE SET
        path_kind = excluded.path_kind,
        content_hash = excluded.content_hash,
        last_seen_revision = excluded.last_seen_revision,
        updated_at = CURRENT_TIMESTAMP
    ";

const DELETE_ENTRY_SQL: &str = "
    DELETE FROM mirror_entries
    WHERE share_id = ?1 AND relative_path = ?2
    ";

const RECORD_CONFLICT_SQL: &str = "
    INSERT INTO sync_conflicts (share_id, relative_path, kind, details, active)
    VALUES (?1, ?2, ?3, ?4, 1)
    ON CONFLICT(share_id, relative_path, kind) DO UPDATE SET
        details = excluded.details,
        active = 1,
        updated_at = CURRENT_TIMESTAMP
    ";

const INSERT_MISSING_LOCAL_EXTRA_SQL: &str = "
    INSERT INTO mirror_entries (
        share_id, relative_path, path_kind, content_hash, last_seen_revision
    ) VALUES (?1, ?2, ?3, NULL, NULL)
    ON CONFLICT(share_id, relative_path) DO NOTHING
    ";

fn open_connection(path: &Path) -> Result<Connection> {
    let connection = Connection::open(path)?;
    connection.busy_timeout(SQLITE_BUSY_TIMEOUT)?;
    Ok(connection)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MirrorStateBatchOp {
    UpsertEntry {
        relative_path: String,
        path_kind: PathKind,
        content_hash: Option<String>,
        last_seen_revision: Option<String>,
    },
    DeleteEntry {
        relative_path: String,
    },
    RecordConflict {
        relative_path: String,
        kind: ConflictKind,
        details: String,
    },
}

#[derive(Debug)]
pub struct MirrorStateStore {
    db_path: PathBuf,
    connection: Arc<Mutex<Connection>>,
    /// Reverse name-map lookups for the watcher (Story 71): share → local
    /// name → wire name, seeded per share and updated on every row write.
    name_map_reverse: RwLock<HashMap<String, NameMapIndex>>,
    /// Cached per-share local name policies (#426): probed once per share root
    /// (and overridable in tests for simulated case-insensitive roots).
    local_name_policies: RwLock<HashMap<String, crate::sync::LocalNamePolicy>>,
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
        let connection = open_connection(db_path)?;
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
                  AND path_kind IN ('mirrored', 'available', 'freed')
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
                  AND path_kind IN ('mirrored', 'available', 'freed')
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

        let connection = open_connection(&path)?;
        let store = Self {
            db_path: path,
            connection: Arc::new(Mutex::new(connection)),
            name_map_reverse: RwLock::new(HashMap::new()),
            local_name_policies: RwLock::new(HashMap::new()),
        };
        store.init_schema().await?;
        Ok(store)
    }

    /// Opens a streaming cursor over mirrored and available entries ordered by
    /// `relative_path`.
    ///
    /// This avoids loading all rows into memory and is intended for very large
    /// shares. Each call to `next_entry()` fetches rows in fixed-size batches.
    /// Available rows carry metadata for a path this node does not download, so
    /// the reconciler can tell "available, not on disk" from "never selected".
    pub fn mirrored_entries_cursor(
        &self,
        share_id: &str,
        batch_size: usize,
    ) -> Result<MirrorEntryCursor> {
        MirrorEntryCursor::new(&self.db_path, share_id.to_string(), batch_size)
    }

    /// Path of the SQLite database backing this store.
    ///
    /// Bulk fixture seeding opens its own connection, so a test needs the path
    /// rather than the store.
    pub fn db_path(&self) -> std::path::PathBuf {
        self.db_path.clone()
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
            UPSERT_ENTRY_SQL,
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

    /// Apply a sequence of mirror-entry and conflict mutations in a single
    /// SQLite transaction, preserving exact operation order and rolling back
    /// atomically on failure.
    pub async fn apply_batch(&self, share_id: &str, ops: Vec<MirrorStateBatchOp>) -> Result<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let share_id = share_id.to_owned();
        let mut connection = Arc::clone(&self.connection).lock_owned().await;
        tokio::task::spawn_blocking(move || apply_batch_on_conn(&mut connection, &share_id, &ops))
            .await?
    }

    /// Insert `LocalExtra` rows for local files that are not yet tracked in
    /// `mirror_entries`, leaving any existing row for `(share_id, relative_path)`
    /// untouched in a single SQLite transaction.
    pub async fn insert_missing_local_extras(
        &self,
        share_id: &str,
        relative_paths: Vec<String>,
    ) -> Result<()> {
        if relative_paths.is_empty() {
            return Ok(());
        }
        let share_id = share_id.to_owned();
        let mut connection = Arc::clone(&self.connection).lock_owned().await;
        tokio::task::spawn_blocking(move || {
            let tx = connection.transaction()?;
            {
                let mut stmt = tx.prepare(INSERT_MISSING_LOCAL_EXTRA_SQL)?;
                for relative_path in &relative_paths {
                    stmt.execute(params![
                        share_id,
                        relative_path,
                        PathKind::LocalExtra.as_str(),
                    ])?;
                }
            }
            tx.commit()?;
            Ok::<(), anyhow::Error>(())
        })
        .await?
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
        drop(connection);
        if let Ok(mut cache) = self.local_name_policies.write() {
            cache.remove(share_id);
        }
        Ok(())
    }

    /// Return the cached [`crate::sync::LocalNamePolicy`] for `share_id`,
    /// probing `root_path` once on a cache miss and storing the result.
    pub fn local_name_policy_for_root(
        &self,
        share_id: &str,
        root_path: &Path,
    ) -> crate::sync::LocalNamePolicy {
        if let Some(hit) = self
            .local_name_policies
            .read()
            .ok()
            .and_then(|cache| cache.get(share_id).copied())
        {
            return hit;
        }
        let policy = crate::sync::LocalNamePolicy::detect(root_path);
        if let Ok(mut cache) = self.local_name_policies.write() {
            cache.insert(share_id.to_string(), policy);
        }
        policy
    }

    /// Override the cached [`crate::sync::LocalNamePolicy`] for `share_id`
    /// (used by tests to simulate case- or normalization-insensitive roots).
    pub fn set_local_name_policy(&self, share_id: &str, policy: crate::sync::LocalNamePolicy) {
        if let Ok(mut cache) = self.local_name_policies.write() {
            cache.insert(share_id.to_string(), policy);
        }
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
        drop(connection);
        if let Ok(mut cache) = self.name_map_reverse.write() {
            cache.remove(share_id);
        }
        if let Ok(mut cache) = self.local_name_policies.write() {
            cache.remove(share_id);
        }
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

    /// Oldest staged timestamp per share with reclaim candidates, ordered by
    /// share id.
    ///
    /// A share stages one batch per removal, so the oldest row is the age of the
    /// plan as a whole.
    pub async fn pending_reclaim_staged_at(&self) -> Result<Vec<(String, String)>> {
        let connection = self.connection.lock().await;
        let mut statement = connection.prepare(
            "
            SELECT share_id, MIN(staged_at)
            FROM pending_blob_reclaims
            GROUP BY share_id
            ORDER BY share_id ASC
            ",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut plans = Vec::new();
        for row in rows {
            plans.push(row?);
        }
        Ok(plans)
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
        connection.execute(DELETE_ENTRY_SQL, params![share_id, relative_path])?;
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
            RECORD_CONFLICT_SQL,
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

    /// Every `Available` entry of a share: a shared path this node holds
    /// metadata for and has not downloaded.
    pub async fn list_available_entries(&self, share_id: &str) -> Result<Vec<MirrorEntry>> {
        let connection = self.connection.lock().await;
        let mut stmt = connection.prepare(
            "SELECT share_id, relative_path, path_kind, content_hash, last_seen_revision
             FROM mirror_entries
             WHERE share_id = ?1 AND path_kind = 'available'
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

    /// Every `Freed` entry of a share: a path the user removed from disk while
    /// keeping it in the selection.
    ///
    /// The row still carries the content hash and revision, so a restore can
    /// materialize the current version without consulting the document.
    pub async fn list_freed_entries(&self, share_id: &str) -> Result<Vec<MirrorEntry>> {
        let connection = self.connection.lock().await;
        let mut stmt = connection.prepare(
            "SELECT share_id, relative_path, path_kind, content_hash, last_seen_revision
             FROM mirror_entries
             WHERE share_id = ?1 AND path_kind = 'freed'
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
}

fn apply_batch_on_conn(
    connection: &mut Connection,
    share_id: &str,
    ops: &[MirrorStateBatchOp],
) -> Result<()> {
    let tx = connection.transaction()?;
    {
        let mut upsert_stmt: Option<rusqlite::Statement<'_>> = None;
        let mut delete_stmt: Option<rusqlite::Statement<'_>> = None;
        let mut conflict_stmt: Option<rusqlite::Statement<'_>> = None;

        for op in ops {
            match op {
                MirrorStateBatchOp::UpsertEntry {
                    relative_path,
                    path_kind,
                    content_hash,
                    last_seen_revision,
                } => {
                    let stmt = match upsert_stmt.as_mut() {
                        Some(stmt) => stmt,
                        None => upsert_stmt.insert(tx.prepare(UPSERT_ENTRY_SQL)?),
                    };
                    stmt.execute(params![
                        share_id,
                        relative_path,
                        path_kind.as_str(),
                        content_hash.as_deref(),
                        last_seen_revision.as_deref(),
                    ])?;
                }
                MirrorStateBatchOp::DeleteEntry { relative_path } => {
                    let stmt = match delete_stmt.as_mut() {
                        Some(stmt) => stmt,
                        None => delete_stmt.insert(tx.prepare(DELETE_ENTRY_SQL)?),
                    };
                    stmt.execute(params![share_id, relative_path])?;
                }
                MirrorStateBatchOp::RecordConflict {
                    relative_path,
                    kind,
                    details,
                } => {
                    let stmt = match conflict_stmt.as_mut() {
                        Some(stmt) => stmt,
                        None => conflict_stmt.insert(tx.prepare(RECORD_CONFLICT_SQL)?),
                    };
                    stmt.execute(params![share_id, relative_path, kind.as_str(), details])?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(())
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

    #[tokio::test]
    async fn apply_batch_empty_is_noop() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path).await.expect("load store");

        store
            .upsert_entry(
                "share-1",
                "keep.txt",
                PathKind::Mirrored,
                Some("h1"),
                Some("r1"),
            )
            .await
            .expect("seed entry");

        store
            .apply_batch("share-1", Vec::new())
            .await
            .expect("empty batch");

        let keep = store
            .get_entry("share-1", "keep.txt")
            .await
            .expect("get entry")
            .expect("entry preserved");
        assert_eq!(keep.content_hash.as_deref(), Some("h1"));
    }

    #[tokio::test]
    async fn apply_batch_executes_mixed_ops_and_preserves_duplicate_path_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path).await.expect("load store");

        store
            .upsert_entry(
                "share-1",
                "b.txt",
                PathKind::Mirrored,
                Some("old-b"),
                Some("rev-0"),
            )
            .await
            .expect("seed b.txt");
        store
            .upsert_entry(
                "share-1",
                "stale.txt",
                PathKind::Mirrored,
                Some("old-stale"),
                Some("rev-0"),
            )
            .await
            .expect("seed stale.txt");

        let ops = vec![
            MirrorStateBatchOp::UpsertEntry {
                relative_path: "a.txt".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash-a".to_string()),
                last_seen_revision: Some("rev-1".to_string()),
            },
            MirrorStateBatchOp::DeleteEntry {
                relative_path: "a.txt".to_string(),
            },
            MirrorStateBatchOp::DeleteEntry {
                relative_path: "b.txt".to_string(),
            },
            MirrorStateBatchOp::UpsertEntry {
                relative_path: "b.txt".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash-b2".to_string()),
                last_seen_revision: Some("rev-2".to_string()),
            },
            MirrorStateBatchOp::UpsertEntry {
                relative_path: "c.txt".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash-c1".to_string()),
                last_seen_revision: Some("rev-1".to_string()),
            },
            MirrorStateBatchOp::UpsertEntry {
                relative_path: "c.txt".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash-c2".to_string()),
                last_seen_revision: Some("rev-2".to_string()),
            },
            MirrorStateBatchOp::DeleteEntry {
                relative_path: "stale.txt".to_string(),
            },
            MirrorStateBatchOp::RecordConflict {
                relative_path: "blocked.txt".to_string(),
                kind: ConflictKind::IncomingSharedPathBlocked,
                details: "local file present".to_string(),
            },
        ];

        store
            .apply_batch("share-1", ops)
            .await
            .expect("apply mixed batch");

        assert!(
            store
                .get_entry("share-1", "a.txt")
                .await
                .expect("get a.txt")
                .is_none(),
            "upsert followed by delete must leave a.txt absent"
        );
        let b = store
            .get_entry("share-1", "b.txt")
            .await
            .expect("get b.txt")
            .expect("delete followed by upsert must recreate b.txt");
        assert_eq!(b.content_hash.as_deref(), Some("hash-b2"));
        let c = store
            .get_entry("share-1", "c.txt")
            .await
            .expect("get c.txt")
            .expect("c.txt present");
        assert_eq!(c.content_hash.as_deref(), Some("hash-c2"));
        assert!(
            store
                .get_entry("share-1", "stale.txt")
                .await
                .expect("get stale.txt")
                .is_none()
        );
        let conflicts = store
            .list_active_conflicts("share-1")
            .await
            .expect("list conflicts");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].relative_path, "blocked.txt");
        assert_eq!(conflicts[0].kind, ConflictKind::IncomingSharedPathBlocked);
    }

    #[tokio::test]
    async fn apply_batch_rolls_back_atomically_on_mid_batch_failure() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path.clone())
            .await
            .expect("load store");

        store
            .upsert_entry(
                "share-1",
                "existing.txt",
                PathKind::Mirrored,
                Some("hash-orig"),
                Some("rev-0"),
            )
            .await
            .expect("seed existing");

        {
            let conn = store.connection.lock().await;
            conn.execute_batch(
                "CREATE TRIGGER fail_on_boom
                 BEFORE INSERT ON mirror_entries
                 WHEN NEW.relative_path = 'boom.txt'
                 BEGIN
                     SELECT RAISE(ABORT, 'injected mid-batch failure');
                 END;",
            )
            .expect("create trigger");
        }

        let ops = vec![
            MirrorStateBatchOp::UpsertEntry {
                relative_path: "new-before-boom.txt".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash-new".to_string()),
                last_seen_revision: Some("rev-1".to_string()),
            },
            MirrorStateBatchOp::DeleteEntry {
                relative_path: "existing.txt".to_string(),
            },
            MirrorStateBatchOp::RecordConflict {
                relative_path: "conflict-before-boom.txt".to_string(),
                kind: ConflictKind::FileSystemApplyError,
                details: "apply error".to_string(),
            },
            MirrorStateBatchOp::UpsertEntry {
                relative_path: "boom.txt".to_string(),
                path_kind: PathKind::Mirrored,
                content_hash: Some("hash-boom".to_string()),
                last_seen_revision: Some("rev-2".to_string()),
            },
        ];

        let err = store
            .apply_batch("share-1", ops)
            .await
            .expect_err("mid-batch trigger must abort");
        assert!(err.to_string().contains("injected mid-batch failure"));

        {
            let conn = store.connection.lock().await;
            conn.execute_batch("DROP TRIGGER fail_on_boom;")
                .expect("drop trigger");
        }

        let existing = store
            .get_entry("share-1", "existing.txt")
            .await
            .expect("get existing")
            .expect("delete must be rolled back");
        assert_eq!(existing.content_hash.as_deref(), Some("hash-orig"));
        assert!(
            store
                .get_entry("share-1", "new-before-boom.txt")
                .await
                .expect("get new-before-boom")
                .is_none(),
            "prior upsert must be rolled back"
        );
        assert!(
            store
                .list_active_conflicts("share-1")
                .await
                .expect("list conflicts")
                .is_empty(),
            "prior conflict insert must be rolled back"
        );
    }

    #[tokio::test]
    async fn insert_missing_local_extras_adds_missing_and_leaves_existing_untouched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path).await.expect("load store");

        store
            .upsert_entry(
                "share-1",
                "a.txt",
                PathKind::Mirrored,
                Some("h1"),
                Some("r1"),
            )
            .await
            .expect("seed mirrored row");

        store
            .insert_missing_local_extras("share-1", Vec::new())
            .await
            .expect("empty local extras");

        store
            .insert_missing_local_extras(
                "share-1",
                vec![
                    "a.txt".to_string(),
                    "b.txt".to_string(),
                    "c.txt".to_string(),
                ],
            )
            .await
            .expect("insert missing local extras");

        let a = store
            .get_entry("share-1", "a.txt")
            .await
            .expect("get a.txt")
            .expect("a.txt exists");
        assert_eq!(a.path_kind, PathKind::Mirrored);
        assert_eq!(a.content_hash.as_deref(), Some("h1"));
        assert_eq!(a.last_seen_revision.as_deref(), Some("r1"));

        for extra_path in ["b.txt", "c.txt"] {
            let entry = store
                .get_entry("share-1", extra_path)
                .await
                .expect("get extra")
                .expect("extra exists");
            assert_eq!(entry.path_kind, PathKind::LocalExtra);
            assert!(entry.content_hash.is_none());
            assert!(entry.last_seen_revision.is_none());
        }
    }

    #[tokio::test]
    async fn cursor_and_store_set_busy_timeout_and_wait_for_lock_release() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mirror_state.sqlite3");
        let store = MirrorStateStore::load(path.clone())
            .await
            .expect("load store");

        store
            .upsert_entry(
                "share-1",
                "alpha.txt",
                PathKind::Mirrored,
                Some("hash-alpha"),
                Some("rev-1"),
            )
            .await
            .expect("seed entry");

        {
            let conn = store.connection.lock().await;
            let timeout_ms: i64 = conn
                .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
                .expect("query store busy_timeout");
            assert_eq!(timeout_ms, 5000);
        }

        {
            let cursor = store
                .mirrored_entries_cursor("share-1", 10)
                .expect("open cursor");
            let timeout_ms: i64 = cursor
                .connection
                .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
                .expect("query cursor busy_timeout");
            assert_eq!(timeout_ms, 5000);
        }

        // Write-write lock contention on MirrorStateStore in WAL mode:
        // another connection holds BEGIN IMMEDIATE + INSERT for 150ms.
        let (tx_wal, rx_wal) = std::sync::mpsc::channel();
        let wal_path = path.clone();
        let wal_holder = std::thread::spawn(move || {
            let conn = Connection::open(&wal_path).expect("open wal holder");
            conn.execute_batch("BEGIN IMMEDIATE; INSERT INTO mirror_entries (share_id, relative_path, path_kind, content_hash, last_seen_revision) VALUES ('share-1', 'wal.txt', 'mirrored', 'hash-wal', 'rev-wal');")
                .expect("begin immediate");
            tx_wal.send(()).expect("signal wal lock held");
            std::thread::sleep(Duration::from_millis(150));
            conn.execute_batch("COMMIT;").expect("commit wal holder");
        });
        rx_wal.recv().expect("wait for wal lock");

        store
            .apply_batch(
                "share-1",
                vec![MirrorStateBatchOp::UpsertEntry {
                    relative_path: "beta.txt".to_string(),
                    path_kind: PathKind::Mirrored,
                    content_hash: Some("hash-beta".to_string()),
                    last_seen_revision: Some("rev-2".to_string()),
                }],
            )
            .await
            .expect("apply_batch waits for lock and succeeds");
        wal_holder.join().expect("join wal holder");
        assert!(
            store
                .get_entry("share-1", "wal.txt")
                .await
                .expect("get wal.txt")
                .is_some()
        );
        assert!(
            store
                .get_entry("share-1", "beta.txt")
                .await
                .expect("get beta.txt")
                .is_some()
        );

        // Exclusive lock contention on MirrorEntryCursor (DELETE journal mode so
        // BEGIN EXCLUSIVE blocks concurrent readers until released).
        drop(store);
        {
            let conn = Connection::open(&path).expect("switch to delete journal");
            let _: String = conn
                .query_row("PRAGMA journal_mode = DELETE;", [], |row| row.get(0))
                .expect("set delete journal mode");
        }

        let (tx_excl, rx_excl) = std::sync::mpsc::channel();
        let excl_path = path.clone();
        let excl_holder = std::thread::spawn(move || {
            let conn = Connection::open(&excl_path).expect("open excl holder");
            conn.execute_batch("BEGIN EXCLUSIVE;").expect("begin excl");
            tx_excl.send(()).expect("signal excl lock held");
            std::thread::sleep(Duration::from_millis(150));
            conn.execute_batch("COMMIT;").expect("commit excl holder");
        });
        rx_excl.recv().expect("wait for excl lock");

        let mut cursor =
            MirrorEntryCursor::new(&path, "share-1".to_string(), 10).expect("open cursor");
        let first = cursor
            .next_entry()
            .expect("cursor waits for exclusive lock release")
            .expect("first entry");
        assert_eq!(first.relative_path, "alpha.txt");
        excl_holder.join().expect("join excl holder");
    }
}
