# Numbered migrations for `mirror_state.sqlite3` (finding 5)

## Status

- **Repo:** `baterja/kinhive` (`master`), read on 2026-10-31 through the GitHub API (read-only).
- **Patch sketch:** a draft, not compiled, proposed separately from this analysis.

## 1. Current state (Obs.)

| Store              | File                   | Schema mechanism                                                                                                                                                                                                                                                                                                                                                                                 |
| ------------------ | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Ticket/event store | `tickets.sqlite3`      | `store/ticket_store.rs:12-137`. `run_migrations()` reads `src/sql/migrations/NNNN_*.sql` **at runtime** from `env!("CARGO_MANIFEST_DIR")` and records each one in `schema_migrations(version, name, applied_at)`. Migrations are `0000_init`, `0001_trust_state_cache`. Each migration is applied with `execute_batch`, and there is **no transaction** around the SQL plus its bookkeeping row. |
| Mirror state       | `mirror_state.sqlite3` | `store/mirror_state.rs:595-660`. `init_schema()` is a single `execute_batch` containing `PRAGMA journal_mode=WAL` followed by `CREATE TABLE/INDEX IF NOT EXISTS` for **5 tables** (`mirror_entries`, `sync_conflicts`, `read_mirror_configs`, `space_authors`, `name_map`) and 2 indexes.                                                                                                        |

New since the 2026-10-25 architecture map: `name_map` (Story 71) was added inline with `IF NOT EXISTS`. This confirms the pattern is still in use, and that new tables are the only kind of schema change it can deliver.

**Inf.** With `IF NOT EXISTS` you cannot add a column, change a column, add a constraint, or backfill data. A column change ships silently to fresh installs only, and existing installs fail at the first query that uses it.

## 2. Design decisions

1. **A separate migration sequence per database file.** New directory `src/sql/mirror_migrations/`, versions starting at `0000`. It does not share numbering with `src/sql/migrations/`, because the two databases evolve independently.
2. **Reuse the bookkeeping format:** the same `schema_migrations(version, name, applied_at)` table, created by the mirror baseline migration. Operators and tests can inspect both databases the same way.
3. **Embed the SQL with `include_str!`** instead of reading it at runtime. Today's ticket-store approach only works because `packages/backend/Dockerfile:39` copies `src/sql` to the same absolute path in the runtime image. That is a fragile coupling. The mirror store should not add a second dependency on it.
4. **Baseline `0000_mirror_init.sql`** is the current inline DDL, byte-for-byte, kept idempotent (`IF NOT EXISTS`):
   - Fresh install: it creates everything and records v0.
   - Existing install (tables present, no `schema_migrations`): it is a no-op on the tables and records v0. This is the adoption path. No data is touched.
5. **Drift guard after migrating.** `IF NOT EXISTS` does not detect a legacy table with a different column set. `assert_columns()` checks the baseline columns with `PRAGMA table_info` and fails loudly at startup. Without it, a corrupted install would produce runtime query errors later.
6. **One transaction per migration.** The DDL and its `schema_migrations` row commit together, so a crash midway cannot leave the migration half-applied but unrecorded. SQLite DDL is transactional. `journal_mode=WAL` is set _before_ migrating, because this PRAGMA cannot run inside a transaction.
7. **Downgrade protection.** If the database's max version is greater than the highest version the binary knows, the store refuses to start. This prevents an older binary from writing to a newer schema.
8. **A shared runner module** `store/sqlite_migrations.rs` (`EmbeddedMigration`, `run`, `validate`, `assert_columns`). `ticket_store` can be moved onto it later (see §5), but it is out of scope here to keep this change small.

## 3. Migration set

| Version | File                   | Purpose                                                                               | Status   |
| ------- | ---------------------- | ------------------------------------------------------------------------------------- | -------- |
| 0000    | `0000_mirror_init.sql` | Baseline: `schema_migrations` + 5 tables + 2 indexes (copy of the current inline DDL) | In patch |
| 0001+   | `0001_<change>.sql`    | Future column changes. Template below.                                                | Future   |

**Template for future column changes** (SQLite has no `ALTER COLUMN`):

- _Add a nullable or defaulted column:_ `ALTER TABLE sync_conflicts ADD COLUMN resolved_at TEXT;`
- _Change a type, constraint, or primary key:_ use a table rebuild inside the migration's transaction:
  ```sql
  CREATE TABLE mirror_entries_new (... new shape ...);
  INSERT INTO mirror_entries_new (cols...) SELECT cols... FROM mirror_entries;
  DROP TABLE mirror_entries;
  ALTER TABLE mirror_entries_new RENAME TO mirror_entries;
  CREATE INDEX idx_mirror_entries_share_kind_path ON mirror_entries(share_id, path_kind, relative_path);
  ```
  Then update `BASELINE_COLUMNS`, or rename it to an "expected columns" list. There are no foreign keys in this database, so `PRAGMA foreign_keys` handling is not needed.

## 4. Patch contents (sketch)

- `sql/mirror_migrations/0000_mirror_init.sql` (new): the baseline DDL.
- `store/sqlite_migrations.rs` (new): the embedded runner, with a transaction per step, a downgrade guard, ordering validation, the column drift guard, and unit tests.
- `store/mod.rs`: `pub(crate) mod sqlite_migrations;`. The surrounding module list was not re-read, so check the context lines.
- `store/mirror_state.rs`: adds the `MIRROR_MIGRATIONS` and `BASELINE_COLUMNS` constants. `init_schema()` becomes `pragma_update(WAL)`, then `run`, then `assert_columns`. New tests:
  - `legacy_db_is_adopted_without_data_loss`: simulates a pre-migration database, then checks that its rows survive and v0 is recorded.
  - `reload_is_idempotent`
  - `mirror_migrations_are_ordered`

**Risks and checks before merging:**

- `MirrorEntryCursor::new` opens a _second_ connection to `db_path`. This is safe because it is only constructed after `load()` has migrated, but keep it that way.
- `Connection::transaction()` needs `&mut Connection`. The `tokio::sync::Mutex` guard gives `DerefMut`, so `let mut connection` is enough.
- `get_entry` is assumed to have the signature `(share_id, relative_path)`, which matches the existing test.
- `chrono` is already a dependency (ticket_store uses it).
- Backups: v0 adoption performs no writes to existing tables. Any later rebuild migration should come with a release note telling users to back up `mirror_state.sqlite3`.

## 5. Remaining work (not done in this installment)

- [ ] Compile the patch and run `cargo test` on a branch. Fix the exact hunk offsets and the `store/mod.rs` context.
- [ ] Optional follow-up: move `ticket_store::run_migrations` onto `sqlite_migrations::run`. That gains transactions, embedded SQL (and lets the Dockerfile drop its `COPY src/sql`, line 39), and the downgrade guard. The shared bookkeeping table stays compatible.
- [ ] Add a short "Schema changes" note to `specs/` or `packages/backend/src/store` docs: per-database migration directories, and never edit a shipped migration.
- [ ] Decide whether `assert_columns` should be kept permanently or only checked once (cost is about 5 `PRAGMA table_info` calls at startup, which is negligible).
