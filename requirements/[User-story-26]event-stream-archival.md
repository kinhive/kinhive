# User Story 26: Event Stream Archival (Deferred)

## Status

- State: Deferred
- Readiness: Needs design — non-essential enhancement
- Priority: Very Low (nice-to-have for audit trail preservation)
- Depends on: Story 23 (compaction — provides the trim infrastructure)
- Extracted from: Story 23 (was "Alternative: Stream Archival")

## Story

As a backend maintainer,
I want an option to archive old events to a separate store instead of deleting them,
so that audit history is preserved without burdening the hot event store.

## Problem

Story 23's compaction strategy deletes events from terminal-state streams after the retention period. For deployments that require long-term audit trails (regulatory, compliance, or user-trust requirements), permanently deleting events is unacceptable.

## Proposed Approach

- Move old events to a separate `event_archive` table (SQLite) or export to append-only files
- Archive happens during the compaction job, just before deletion
- Archive format should be self-describing (include stream ID, event type, sequence, timestamp, payload)
- Optional: compress archived events (zstd or gzip)

## Acceptance Criteria

_To be defined if/when this story is prioritized._

## Scope Out

- Cross-node archive replication
- Archive query API (read-only access to archived events)
- Archive rotation / expiry
