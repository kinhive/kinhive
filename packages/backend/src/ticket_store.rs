use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result, anyhow};
use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::Mutex;

use crate::ticket_policy::{
    TicketConstraints, TicketStatus, constraints_to_json, parse_constraints, status_to_str,
    str_to_status,
};

// ── Schema versioning / migration ────────────────────────────────────────────
//
// Migrations are auto-discovered from `src/sql/migrations/` at startup.
// Files must be named `<NNNN>_<name>.sql` (e.g. `0001_init.sql`).  The
// leading digits become the version number; the full stem (without `.sql`)
// becomes the migration name.  Files are executed in ascending version order.
// No manifest file is required — just drop in a new SQL file.

#[derive(Debug)]
struct Migration {
    version: u32,
    name: String,
    sql: String,
}

const SQL_ISSUED_BY_ID: &str = "SELECT id, share_id, mode, ticket, status, created_at, expires_at, use_count, constraints, cedar_policy FROM issued_tickets WHERE id = ?1";
const SQL_ISSUED_BY_TICKET: &str = "SELECT id, share_id, mode, ticket, status, created_at, expires_at, use_count, constraints, cedar_policy FROM issued_tickets WHERE ticket = ?1";
const SQL_ISSUED_LIST_DESC: &str = "SELECT id, share_id, mode, ticket, status, created_at, expires_at, use_count, constraints, cedar_policy FROM issued_tickets ORDER BY created_at DESC";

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

    // Detect duplicate version prefixes at startup.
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
        eprintln!(
            "[ticket_store] Applied migrations: {}",
            applied_now.join(", ")
        );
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
    pub status: TicketStatus,
    pub created_at: String,
    pub expires_at: Option<String>,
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
}

impl SqliteTicketStore {
    /// Access the underlying connection (for entitlement_store extension).
    pub(crate) async fn connection(&self) -> tokio::sync::MutexGuard<'_, rusqlite::Connection> {
        self.connection.lock().await
    }

    pub async fn load(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        let connection = Connection::open(&path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        run_migrations(&connection)?;
        connection.pragma_update(None, "foreign_keys", "ON")?;

        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    // ── Issued ticket operations ─────────────────────────────────────────

    pub async fn insert_issued(&self, ticket: &StoredIssuedTicket) -> Result<()> {
        let conn = self.connection.lock().await;
        conn.execute(
            "INSERT INTO issued_tickets (
                id, share_id, mode, ticket, status, created_at, expires_at,
                use_count, constraints, cedar_policy
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                ticket.id,
                ticket.share_id,
                ticket.mode,
                ticket.ticket,
                status_to_str(&ticket.status),
                ticket.created_at,
                ticket.expires_at,
                ticket.use_count as i64,
                constraints_to_json(&ticket.constraints),
                ticket.cedar_policy,
            ],
        )?;
        Ok(())
    }

    pub async fn find_or_create_issued(
        &self,
        ticket: &StoredIssuedTicket,
    ) -> Result<StoredIssuedTicket> {
        let conn = self.connection.lock().await;
        conn.execute(
            "INSERT OR IGNORE INTO issued_tickets (
                id, share_id, mode, ticket, status, created_at, expires_at,
                use_count, constraints, cedar_policy
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                ticket.id,
                ticket.share_id,
                ticket.mode,
                ticket.ticket,
                status_to_str(&ticket.status),
                ticket.created_at,
                ticket.expires_at,
                ticket.use_count as i64,
                constraints_to_json(&ticket.constraints),
                ticket.cedar_policy,
            ],
        )?;

        let stored = conn
            .query_row(SQL_ISSUED_BY_TICKET, params![ticket.ticket], row_to_issued)
            .optional()?
            .ok_or_else(|| anyhow!("failed to load issued ticket after insert-or-ignore"))?;
        Ok(stored)
    }

    pub async fn get_issued_by_id(&self, id: &str) -> Result<Option<StoredIssuedTicket>> {
        let conn = self.connection.lock().await;
        let result = conn
            .query_row(SQL_ISSUED_BY_ID, params![id], row_to_issued)
            .optional()?;
        Ok(result)
    }

    pub async fn get_issued_by_ticket_string(
        &self,
        ticket_str: &str,
    ) -> Result<Option<StoredIssuedTicket>> {
        let conn = self.connection.lock().await;
        let result = conn
            .query_row(SQL_ISSUED_BY_TICKET, params![ticket_str], row_to_issued)
            .optional()?;
        Ok(result)
    }

    pub async fn list_issued(&self) -> Result<Vec<StoredIssuedTicket>> {
        self.expire_due().await?;
        self.cleanup_expired_unclaimed().await?;
        let conn = self.connection.lock().await;
        let mut stmt = conn.prepare(SQL_ISSUED_LIST_DESC)?;
        let rows = stmt
            .query_map([], row_to_issued)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub async fn update_status(&self, id: &str, new_status: &TicketStatus) -> Result<()> {
        let conn = self.connection.lock().await;
        conn.execute(
            "UPDATE issued_tickets SET status = ?1 WHERE id = ?2",
            params![status_to_str(new_status), id],
        )?;
        Ok(())
    }

    pub async fn increment_use_count(&self, id: &str) -> Result<u64> {
        let conn = self.connection.lock().await;
        conn.execute(
            "UPDATE issued_tickets SET use_count = use_count + 1 WHERE id = ?1",
            params![id],
        )?;
        let new_count: i64 = conn.query_row(
            "SELECT use_count FROM issued_tickets WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        Ok(new_count as u64)
    }

    pub async fn get_consumer_count(&self, id: &str) -> Result<u64> {
        let conn = self.connection.lock().await;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM issued_ticket_consumers WHERE ticket_id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        Ok(count as u64)
    }

    pub async fn is_consumer_bound(&self, id: &str, consumer_peer_id: &str) -> Result<bool> {
        let conn = self.connection.lock().await;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM issued_ticket_consumers WHERE ticket_id = ?1 AND consumer_peer_id = ?2",
                params![id, consumer_peer_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Bind a successful joiner peer identity to a ticket.
    /// Returns true when newly inserted, false when already bound.
    pub async fn bind_consumer(&self, id: &str, consumer_peer_id: &str) -> Result<bool> {
        let conn = self.connection.lock().await;
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO issued_ticket_consumers(ticket_id, consumer_peer_id, joined_at)
             VALUES (?1, ?2, ?3)",
            params![id, consumer_peer_id, chrono::Utc::now().to_rfc3339()],
        )?;
        Ok(inserted > 0)
    }

    pub async fn update_constraints(
        &self,
        id: &str,
        constraints: &TicketConstraints,
        cedar_policy: Option<&str>,
    ) -> Result<Option<StoredIssuedTicket>> {
        let conn = self.connection.lock().await;
        conn.execute(
            "UPDATE issued_tickets SET constraints = ?1, cedar_policy = ?2
             WHERE id = ?3 AND status = 'pending'",
            params![constraints_to_json(constraints), cedar_policy, id],
        )?;
        let result = conn
            .query_row(SQL_ISSUED_BY_ID, params![id], row_to_issued)
            .optional()?;
        Ok(result)
    }

    pub async fn update_cedar_policy(&self, id: &str, cedar_policy: &str) -> Result<()> {
        let conn = self.connection.lock().await;
        conn.execute(
            "UPDATE issued_tickets SET cedar_policy = ?1 WHERE id = ?2",
            params![cedar_policy, id],
        )?;
        Ok(())
    }

    /// Revoke all pending tickets for a given share.
    pub async fn revoke_all_for_share(&self, share_id: &str) -> Result<()> {
        let conn = self.connection.lock().await;
        conn.execute(
            "UPDATE issued_tickets SET status = 'revoked'
             WHERE share_id = ?1 AND status = 'pending'",
            params![share_id],
        )?;
        Ok(())
    }

    /// Expire pending tickets whose `expires_at` has passed.
    async fn expire_due(&self) -> Result<()> {
        let conn = self.connection.lock().await;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE issued_tickets SET status = 'expired'
             WHERE status = 'pending' AND expires_at IS NOT NULL AND expires_at <= ?1",
            params![now],
        )?;
        Ok(())
    }

    /// Remove expired tickets that were never used by a successful join.
    /// Child entitlements are removed automatically via ON DELETE CASCADE.
    async fn cleanup_expired_unclaimed(&self) -> Result<()> {
        let conn = self.connection.lock().await;
        conn.execute(
            "DELETE FROM issued_tickets
             WHERE status = 'expired'
               AND NOT EXISTS (
                   SELECT 1
                   FROM joined_tickets
                   WHERE joined_tickets.issued_ticket_id = issued_tickets.id
               )",
            [],
        )?;
        Ok(())
    }

    /// Get the next ticket sequence number (max existing id + 1).
    pub async fn next_seq(&self) -> Result<u64> {
        let conn = self.connection.lock().await;
        let max: Option<i64> = conn
            .query_row(
                "SELECT MAX(CAST(REPLACE(id, 'ticket-', '') AS INTEGER)) FROM issued_tickets",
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
        let combined = std::cmp::max(max.unwrap_or(0), max_joined.unwrap_or(0));
        Ok((combined + 1) as u64)
    }

    // ── Joined ticket operations ─────────────────────────────────────────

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

// ── Row mapping helpers ──────────────────────────────────────────────────────

fn row_to_issued(row: &rusqlite::Row) -> rusqlite::Result<StoredIssuedTicket> {
    let status_str: String = row.get(4)?;
    let constraints_json: String = row.get(8)?;
    Ok(StoredIssuedTicket {
        id: row.get(0)?,
        share_id: row.get(1)?,
        mode: row.get(2)?,
        ticket: row.get(3)?,
        status: str_to_status(&status_str),
        created_at: row.get(5)?,
        expires_at: row.get(6)?,
        use_count: row.get::<_, i64>(7)? as u64,
        constraints: parse_constraints(&constraints_json),
        cedar_policy: row.get(9)?,
    })
}

pub(crate) fn next_ticket_id(state: &crate::AppState) -> String {
    let seq = state.ticket_seq.fetch_add(1, Ordering::Relaxed);
    format!("ticket-{}", seq)
}
