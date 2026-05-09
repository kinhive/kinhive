# User Story 17: Backup Space Model

## Status

- State: Draft
- Readiness: Needs SPDD full cycle
- Priority: Low (future feature, foundational)
- References: `spdd/analysis/02-backup-space-design.md`

## Problem

Currently, all peers store and serve content they also consume. There is no concept of a "storage provider" — a peer that holds content for backup purposes without authoring it. Users cannot designate a remote machine as a backup destination with storage quotas.

## Business Value

1. **Data safety**: Users can back up content to a remote peer (friend's NAS, cloud VM) for redundancy.
2. **Privacy**: Backup provider stores encrypted blobs — cannot read content.
3. **Control**: Storage quotas prevent abuse; owner controls allocation.

## Concept

A **Backup Space** is a special ticket mode where the provider stores content without authorship rights:

- Provider receives blobs and verifies hashes but cannot decrypt content
- Owner sets storage quota; provider enforces it during sync
- Provider can serve blobs to other authorized peers (multi-source prerequisite)

## Phases (high-level — each needs SPDD canvas)

### Phase 1: Backup ticket type

- New ticket mode: `Backup { quota_bytes: u64 }`
- Backend: new `BackupCapability` variant in ticket policy
- Quota tracking table: `backup_quotas (share_id, provider_node_id, quota_bytes, used_bytes)`

### Phase 2: Quota enforcement in sync

- During `ReadSyncManager` blob download, check remaining quota before writing
- Reject sync when quota exceeded; notify owner via activity event
- Provider-side: validate incoming blob against remaining quota before persisting

### Phase 3: Encrypted blob storage

- Owner encrypts blobs before syncing to backup provider
- Key management: per-Space symmetric key, derived from Space keypair
- Provider stores opaque blobs; cannot read filenames or content
- Restore: owner decrypts blobs on download

### Phase 4: Quota management UI

- Storage tab shows backup allocation per provider
- Quota increase/decrease requests between owner and provider
- Usage visualization (used/remaining/total)

## Dependencies

- Story 14 Stage 2+ (Content Provider Registry) for multi-source serving from backup providers
- Story 13 (Ticket Re-Sharing) for backup ticket issuance patterns

## Scope Out

- Paid storage marketplace (provider compensation)
- Automatic backup scheduling (user manually triggers or configures)
- Erasure coding / redundancy across multiple providers
- Provider reputation system

## Risk Assessment

| Risk                                 | Severity | Mitigation                                               |
| ------------------------------------ | -------- | -------------------------------------------------------- |
| Encryption key management complexity | High     | Use established key derivation (HKDF from Space keypair) |
| Quota enforcement race conditions    | Medium   | Atomic quota check + blob write; reject on overflow      |
| Provider storage exhaustion          | Low      | Provider sets hard limit; rejects beyond allocation      |
