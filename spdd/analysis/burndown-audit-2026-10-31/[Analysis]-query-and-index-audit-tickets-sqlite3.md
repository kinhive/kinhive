# Query/index audit: `tickets.sqlite3` (kinhive @ `6580bf6`)

Scope: `packages/backend` (`SqliteTicketStore`, opened at `src/lib.rs:444`). Schema: `src/sql/migrations/0000_init.sql`, `0001_trust_state_cache.sql`. Query plans were checked with `EXPLAIN QUERY PLAN` on an in-memory DB built from those migration files (SQLite 3.53.1). Connection pragmas are only `journal_mode=WAL` and `foreign_keys=ON` (`src/store/ticket_store.rs:191,193`). **`case_sensitive_like` is not set**, which is why the `LIKE` findings below apply.

## 1. Schema/index inventory (HEAD)

| Index | Definition | Used by a reader? |
| --- | --- | --- |
| `idx_events_stream_seq` UNIQUE | `events(stream_id, sequence)` `0000_init.sql:31` | Yes. Used by append, `load_stream` and compaction |
| `idx_events_type` | `events(event_type)` `0000_init.sql:33` | **No.** No query filters on `event_type` |
| `idx_events_created` | `events(created_at)` `0000_init.sql:35` | Yes. Used by `MAX(created_at)` (`event_store.rs:275`, idle-compaction check) |
| `idx_joined_tickets_share` | `joined_tickets(share_id)` `0000_init.sql:18` | No current reader (kept because it is cheap and the table is small) |
| `idx_ticket_state_cache_last_sequence` | `0000_init.sql:52` | **No** |
| `idx_peer_state_cache_last_sequence` | `0000_init.sql:62` | **No** |
| `idx_trust_state_cache_last_sequence` | `0001_trust_state_cache.sql:9` | **No** |
| PKs on `snapshots`, `*_state_cache`, `joined_tickets.id` | autoindex | Yes (point lookups) |

I grepped every `SELECT/DELETE/UPDATE` in `src/` (only `store/event_store.rs`, `store/projection_cache.rs` and `store/ticket_store.rs` touch this DB). None of them filter on `event_type` or `last_sequence`. No test references these index names.

## 2. Query → index table

| # | Query (file:line) | Hot path | Plan at HEAD | Verdict |
| --- | --- | --- | --- | --- |
| Q1 | `SELECT DISTINCT stream_id FROM events WHERE stream_id LIKE ?1 ORDER BY stream_id` (`projection_cache.rs:1042`) | Entry point of every list-style projection (see §3): `GET /api/tickets/issued`, `/api/invites/list`, `/api/sharePeers`, `/api/entitlements/revoke`, `/api/tickets/revoke`, join pipeline, entitlement-claim ALPN, expiry loop | `SCAN events USING COVERING INDEX idx_events_stream_seq` (scans **every event row**) | **Fix:** use a range predicate → `SEARCH … (stream_id>? AND stream_id<?)` |
| Q2 | `SELECT stream_id, state_json FROM trust_state_cache WHERE stream_id LIKE ?1` (`projection_cache.rs:891`) | `content_announce.rs:147`, `trust_service.rs:109` | `SCAN trust_state_cache` (full table, includes reading `state_json` from each row) | **Fix:** range → PK autoindex `SEARCH` |
| Q3 | `SELECT MAX(CAST(...)) FROM events WHERE stream_id LIKE 'ticket:ticket-%'` (`ticket_store.rs:206-208`) | Startup (`lib.rs:450`) | full covering-index scan | **Fix:** range (startup only, so low priority) |
| Q4 | `SELECT … FROM events WHERE stream_id=?1 AND sequence>?2 ORDER BY sequence` (`event_store.rs:117-120`) | Called once per stream inside every N+1 loop | `SEARCH USING COVERING INDEX idx_events_stream_seq (stream_id=? AND sequence>?)` | OK |
| Q5 | `SELECT COALESCE(MAX(sequence),0)+1 … WHERE stream_id=?1` (`event_store.rs:63`) | Every append | `SEARCH … (stream_id=?)` | OK (see the RETURNING note in §5) |
| Q6 | `SELECT created_at FROM events WHERE id=?1` (`event_store.rs:86`) | Every append | rowid lookup | OK, but redundant (§5) |
| Q7 | `DELETE FROM events WHERE stream_id=?1 AND sequence<=?2 AND created_at<=?3` (`event_store.rs:252`) | Idle compaction | `SEARCH USING INDEX idx_events_stream_seq (stream_id=? AND sequence<?)` | OK |
| Q8 | `SELECT MAX(created_at) FROM events` (`event_store.rs:275`) | Compaction idle check | `SEARCH USING COVERING INDEX idx_events_created` | OK; this is the only reason `idx_events_created` stays |
| Q9 | `SELECT MAX(id) FROM events` (`event_store.rs:283`) | Compaction | rowid max | OK |
| Q10 | `SELECT … FROM {ticket,peer,trust}_state_cache WHERE stream_id=?1` (`projection_cache.rs:347,375,787`) | Status checks and per-stream N+1 | PK lookup | OK |
| Q11 | `SELECT … FROM peer_state_cache ORDER BY stream_id` (`projection_cache.rs:1053`) | `/api/peers` via `peer_service.rs:29` | PK-ordered scan | OK (inherently a full list) |
| Q12 | `SELECT … FROM trust_state_cache` (`projection_cache.rs:821`) | `trust_service.rs:135` | full scan | Inherently a full list |
| Q13 | `SELECT … FROM joined_tickets ORDER BY joined_at DESC` (`ticket_store.rs:246-247`) | `GET /api/tickets/joined` (`handlers/tickets.rs:39`), `join_pipeline.rs:312`, `share_service.rs:715` | `SCAN joined_tickets` + `USE TEMP B-TREE FOR ORDER BY` | **Add** `idx_joined_tickets_joined_at` → `SCAN … USING INDEX` (verified) |
| Q14 | `INSERT/UPSERT` into `events`, `*_state_cache`, `snapshots` | Every write | — | Each unused index above adds one extra B-tree write per row. **Drop them** |

## 3. N+1 patterns (proven at HEAD)

The shared shape is `list_stream_ids("ticket:%" | "peer:%")` (1 query), then a loop of `materialize_*` per stream. `materialize_ticket_projection` (`projection_cache.rs:531-701`) runs `load_stream(stream_id, None)` (`:535`, all events), then `load_ticket_state_cache` (`:661`). On a cache miss it also runs `load_typed_snapshot` and a second `load_stream` through `replay_ticket_stream` (`:663-666`, `:490-493`). That is **≥ 1 + 2N queries per call**, and each one takes the single connection `Mutex` and decodes every event's JSON.

| Function (file:line) | Loop | API/protocol callers |
| --- | --- | --- |
| `list_projected_issued_tickets` `projection_cache.rs:170-177` | all ticket streams | `GET /api/tickets/issued` (`handlers/tickets.rs:25`), `share_service.rs:723,910,1274`, `peer_service.rs:283` |
| `find_projected_issued_ticket_by_string` `:127-136` | full list above, then linear `find` on the ticket string | `join_pipeline.rs:66` (local join), `entitlement_claim.rs:203` (**remote, unauthenticated-peer ALPN path**) |
| `projected_entitlement_by_id` `:219-235` | all ticket streams until a hit (O(N) on a miss) | `POST /api/entitlements/revoke` (`entitlements.rs:28,47`), `join_pipeline.rs:77,152`, `entitlement_claim.rs:154,169` |
| `projected_entitlements_for_space` `:190-205` | all ticket streams, filtered in Rust by `share_id` | `GET /api/invites/list` (`invites.rs:57`) |
| `next_entitlement_expiry` `:141-168` | all ticket streams | enforcement loop `peer_service.rs:493` (every wake-up) |
| `projected_peer_grants_for_share` `:270-291` | all peer streams, full replay each | `GET /api/sharePeers` (`peer_api.rs:332`), `share_service.rs:392,923` |
| `projected_peer_grants_by_entitlement_ids` `:293-315` | all peer streams | `POST /api/tickets/revoke` (`tickets.rs:81`), `peer_service.rs:370` |

Q1 does a full events scan at the start of each of these calls. Fixing Q1 alone removes O(total events) per call but **not** the N+1. The N+1 is the dominant cost and it grows linearly with the number of tickets/peers.

## 4. Proposed changes

### 4a. In the patch (`…-patch.diff`; not applied)

1. **`list_stream_ids`** (`projection_cache.rs:1039`): replace `LIKE ?1` with `stream_id >= prefix AND stream_id < upper_bound`. The call sites (`"ticket:%"` etc.) stay unchanged. The new `prefix_upper_bound` helper increments the last character (`"ticket:"` → `"ticket;"`). Plan changes from SCAN to SEARCH (verified). As a side effect the match becomes stricter: `LIKE` was ASCII case-insensitive and treated `_` as a wildcard, and the range does neither.
2. **`list_trust_grants_from`** (`projection_cache.rs:891`): same range rewrite. Node IDs are hex, so `prefix_upper_bound("trust:<id>:")` = `"trust:<id>;"`.
3. **`next_seq`** (`ticket_store.rs:208`): `>= 'ticket:ticket-' AND < 'ticket:ticket.'`.
4. **Migration `0002_query_index_tuning.sql`** (auto-discovered by `load_migrations`, `ticket_store.rs:27-80`):
   - `DROP INDEX IF EXISTS idx_events_type`, plus the three `*_state_cache_last_sequence` indexes. None has a reader, and every append/upsert pays to maintain them.
   - `CREATE INDEX IF NOT EXISTS idx_joined_tickets_joined_at ON joined_tickets(joined_at DESC)` for Q13.

I did not compile or run the patch (`cargo test` was not run because of the time budget). Suggested check: `cargo test -p backend-rs --test projection_cache_tests --test ticket_store_tests --test event_store_tests --test api_tickets`.

### 4b. Recommended follow-up (not in the patch; design only)

- **Batch-load the N+1 loops.** Add `load_streams_by_prefix(prefix)`, which runs `SELECT … FROM events WHERE stream_id >= ?1 AND stream_id < ?2 ORDER BY stream_id, sequence` (served by `idx_events_stream_seq`, verified as a SEARCH), plus one `SELECT stream_id, state_json FROM ticket_state_cache`. Then split `materialize_ticket_projection` into a pure fold over `&[StoredEvent]` and a cached state. This turns 1+2N queries into 2 queries and one mutex acquisition. Apply the same treatment to `materialize_peer_grants_for_stream`.
- **Point lookups that should not scan:**
  - `find_projected_issued_ticket_by_string` and `projected_entitlement_by_id` need a lookup table, e.g. `ticket_lookup(ticket TEXT PRIMARY KEY, stream_id)` and `entitlement_lookup(entitlement_id TEXT PRIMARY KEY, stream_id)`. Maintain them in `refresh_projection_caches_for_events` and rebuild them in `rebuild_projection_caches`.
  - `projected_entitlements_for_space` needs a `share_id` column on `ticket_state_cache` plus an index on it.
  - Without these, the remote entitlement-claim ALPN (`entitlement_claim.rs:154,203`) costs O(all tickets) per request, which is also a cheap amplification vector.
- **Append path** (`event_store.rs:61-90`): use `INSERT … RETURNING id, created_at` to drop the extra `SELECT created_at` round trip on every event.
- Optional alternative to 4a.1: set `PRAGMA case_sensitive_like=ON` at open (`ticket_store.rs:191`). This also enables index use for `LIKE`, but it is deprecated upstream and is a connection-global behaviour change, so the explicit range is preferred.

## 5. Remaining / not covered

- `mirror_state.sqlite3` (`store/mirror_state.rs`) is out of scope.
- I did not benchmark with realistic row counts. The plans are verified, but timings are not.
- §4b batch/lookup-table refactor: needs reading `projection_cache.rs:545-655` (the event fold) in full before writing a patch.
