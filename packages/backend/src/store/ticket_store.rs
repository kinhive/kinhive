use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::Mutex;

use crate::ticket_policy::TicketConstraints;

// ── Schema versioning / migration ────────────────────────────────────────────
//
// Migrations are auto-discovered from `src/sql/migrations/` at startup.
// Files must be named `<NNNN>_<name>.sql` (e.g. `0000_init.sql`). The
// leading digits become the version number; the full stem (without `.sql`)
// becomes the migration name. Files are executed in ascending version order.
// No manifest file is required — just drop in a new SQL file.

#[derive(Debug)]
struct Migration {
    version: u32,
    name: String,
    sql: String,
}

fn load_migrations() -> Result<Vec<Migration>> {
    let migrations_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/sql/migrations");

    let mut entries: Vec<(u32, String, PathBuf)> = std::fs::read_dir(&migrations_dir)
        .with_context(|| {
            format!(
                "failed to read migrations directory {}",
                migrations_dir.display()
            )
        })?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let filename = path.file_name()?.to_str()?.to_owned();
            if !filename.ends_with(".sql") {
                return None;
            }
            let stem = filename.strip_suffix(".sql")?.to_owned();
            let version_str: String = stem.chars().take_while(|c| c.is_ascii_digit()).collect();
            let version: u32 = version_str.parse().ok()?;
            Some((version, stem, path))
        })
        .collect();

    if entries.is_empty() {
        return Err(anyhow!(
            "no migration SQL files found in {}",
            migrations_dir.display()
        ));
    }

    entries.sort_by_key(|(version, _, _)| *version);

    for window in entries.windows(2) {
        let (v1, name1, _) = &window[0];
        let (v2, name2, _) = &window[1];
        if v1 == v2 {
            return Err(anyhow!(
                "duplicate migration version {} ({} and {})",
                v1,
                name1,
                name2
            ));
        }
    }

    let mut migrations = Vec::with_capacity(entries.len());
    for (version, name, path) in entries {
        let sql = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read migration SQL file {}", path.display()))?;
        migrations.push(Migration { version, name, sql });
    }

    Ok(migrations)
}

fn schema_migrations_table_exists(conn: &Connection) -> Result<bool> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn load_applied_versions(conn: &Connection) -> Result<HashSet<u32>> {
    if !schema_migrations_table_exists(conn)? {
        return Ok(HashSet::new());
    }

    let mut stmt = conn.prepare("SELECT version FROM schema_migrations")?;
    let versions = stmt
        .query_map([], |row| row.get::<_, u32>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    Ok(versions)
}

fn record_applied_migration(conn: &Connection, version: u32, name: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO schema_migrations(version, name, applied_at)
         VALUES (?1, ?2, ?3)",
        params![version, name, chrono::Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

fn run_migrations(conn: &Connection) -> Result<()> {
    let migrations = load_migrations()?;

    let mut applied = load_applied_versions(conn)?;
    let mut applied_now: Vec<String> = Vec::new();

    for migration in &migrations {
        if applied.contains(&migration.version) {
            continue;
        }

        conn.execute_batch(&migration.sql)?;
        if schema_migrations_table_exists(conn)? {
            record_applied_migration(conn, migration.version, &migration.name)?;
        }

        applied.insert(migration.version);
        applied_now.push(format!("v{}:{}", migration.version, migration.name));
    }

    if !applied_now.is_empty() {
        tracing::info!(migrations = %applied_now.join(", "), "applied ticket store migrations");
    }

    Ok(())
}

// ── Stored record types ──────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct StoredIssuedTicket {
    pub id: String,
    pub share_id: String,
    pub mode: String,
    pub ticket: String,
    pub status: crate::ticket_policy::TicketStatus,
    pub created_at: String,
    pub expires_at: Option<String>,
    /// Deadline for redeeming the invite issued with this ticket.
    pub link_expires_at: Option<String>,
    pub use_count: u64,
    pub constraints: TicketConstraints,
    pub cedar_policy: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StoredJoinedTicket {
    pub id: String,
    pub share_id: String,
    pub ticket: String,
    pub joined_at: String,
    pub root_path: Option<String>,
    pub issued_ticket_id: Option<String>,
}

// ── SQLite ticket store ──────────────────────────────────────────────────────

#[derive(Debug)]
pub struct SqliteTicketStore {
    connection: Arc<Mutex<Connection>>,
    /// Snapshot threshold for projection caches (events before snapshotting).
    pub(crate) snapshot_threshold: i64,
    /// Peer grant projections materialised since the store was opened.
    grant_projections: AtomicU64,
}

impl SqliteTicketStore {
    pub(crate) async fn connection(&self) -> tokio::sync::MutexGuard<'_, rusqlite::Connection> {
        self.connection.lock().await
    }

    /// Record one materialised peer grant projection.
    pub(crate) fn note_grant_projection(&self) {
        self.grant_projections.fetch_add(1, Ordering::Relaxed);
    }

    /// Peer grant projections this store has materialised so far.
    ///
    /// A refused blob request must not disclose whether the hash is known, so
    /// both denial paths project the peer's grants; this meter makes that work
    /// observable.
    pub fn grant_projections(&self) -> u64 {
        self.grant_projections.load(Ordering::Relaxed)
    }

    pub async fn load(path: PathBuf) -> Result<Self> {
        Self::load_with_threshold(path, 100).await
    }

    pub async fn load_with_threshold(path: PathBuf, snapshot_threshold: i64) -> Result<Self> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let connection = Connection::open(&path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        run_migrations(&connection)?;
        connection.pragma_update(None, "foreign_keys", "ON")?;

        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            snapshot_threshold,
            grant_projections: AtomicU64::new(0),
        })
    }

    /// Get the next ticket sequence number (max existing id + 1).
    pub async fn next_seq(&self) -> Result<u64> {
        let conn = self.connection.lock().await;
        let max_event_ticket: Option<i64> = conn
            .query_row(
                "SELECT MAX(CAST(REPLACE(SUBSTR(stream_id, 8), 'ticket-', '') AS INTEGER))
                 FROM events
                 WHERE stream_id >= 'ticket:ticket-' AND stream_id < 'ticket:ticket.'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let max_joined: Option<i64> = conn
            .query_row(
                "SELECT MAX(CAST(REPLACE(id, 'ticket-', '') AS INTEGER)) FROM joined_tickets",
                [],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let combined = std::cmp::max(max_event_ticket.unwrap_or(0), max_joined.unwrap_or(0));
        Ok((combined + 1) as u64)
    }

    pub async fn insert_joined(&self, ticket: &StoredJoinedTicket) -> Result<()> {
        let conn = self.connection.lock().await;
        conn.execute(
            "INSERT INTO joined_tickets (id, share_id, ticket, joined_at, root_path, issued_ticket_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                ticket.id,
                ticket.share_id,
                ticket.ticket,
                ticket.joined_at,
                ticket.root_path,
                ticket.issued_ticket_id,
            ],
        )?;
        Ok(())
    }

    pub async fn delete_joined_for_share(&self, share_id: &str) -> Result<usize> {
        let conn = self.connection.lock().await;
        Ok(conn.execute(
            "DELETE FROM joined_tickets WHERE share_id = ?1",
            params![share_id],
        )?)
    }

    pub async fn list_joined(&self) -> Result<Vec<StoredJoinedTicket>> {
        let conn = self.connection.lock().await;
        let mut stmt = conn.prepare(
            "SELECT id, share_id, ticket, joined_at, root_path, issued_ticket_id
             FROM joined_tickets ORDER BY joined_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(StoredJoinedTicket {
                    id: row.get(0)?,
                    share_id: row.get(1)?,
                    ticket: row.get(2)?,
                    joined_at: row.get(3)?,
                    root_path: row.get(4)?,
                    issued_ticket_id: row.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub(crate) fn next_ticket_id(state: &crate::AppState) -> String {
    let seq = state.ticket_seq.fetch_add(1, Ordering::Relaxed);
    format!("ticket-{}", seq)
}
