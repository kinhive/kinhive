## 2026-11-01 — docs(requirements): re-scope Story 54 onto `GetRequest::blob_ranges`

- Scope: `requirements/[User-story-54]chunk-level-parallel-downloads.md`.
- Why lightweight: documentation only — the story text is re-anchored on the mechanism that exists on master; nothing executable changes.
- Risk check: every claim was re-verified against `origin/master` instead of the old prose — `sync/multi_source_download.rs` (iroh-blobs `Downloader`, `RegistryDiscovery`, `SplitStrategy::None`, per-provider connect timeout with failover, `MAX_CONCURRENT_DOWNLOADS`), `sync/content_discovery.rs` (`can_sync_from` filter), `specs/sync-reconciliation.md` SYNC-002/SYNC-003/SYNC-005, `DownloadStatsTracker` (successes/failures/latency only, no byte counter) and iroh-blobs 0.103.1 (`GetRequest::blob_ranges`, `Remote::execute_get`, `BlobStatus::Partial { size }`).
- Follow-up: implementation remains Story 54 Phases 1-4 under full SPDD (Canvas first); SYNC-005 flips from "not met" to met only when chunked serving lands.
