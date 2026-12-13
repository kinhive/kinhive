# Spec: API Surface Coverage

> Living specification — always reflects current expected behavior. Updated in the same PR that changes behavior.

## § Route Coverage

<!-- Informed by: [User-story-108] -->

Every route of the generated OpenAPI document (`packages/web/src/client/generated/openapi.json`) is either named in a spec contract (column "Contract") or listed here as covered by the OpenAPI schema alone ("OpenAPI-only") — pure listing routes whose request and response shapes are fully described by the schema and that add no behavior beyond the listing itself. The row list is generated from `openapi.json`, never from memory; when a route is added, extend this table in the same PR.

| Method | Route                           | Coverage                                                                                                                    |
| ------ | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| GET    | `/api/activity`                 | OpenAPI-only (listing)                                                                                                      |
| POST   | `/api/admin/compact`            | `specs/authorization.md` § "Event Compaction"                                                                               |
| POST   | `/api/admin/prune-invites`      | `specs/ticket-lifecycle.md` § "Expired Pending Link Retention" (TLC-005)                                                    |
| POST   | `/api/conflicts/resolve`        | `specs/sync-reconciliation.md` § "Peer Path Safety" (DOC-KEY-005), § "Conflict Recording"                                   |
| POST   | `/api/conflicts/resolve-all`    | `specs/sync-reconciliation.md` § "Bulk Conflict Resolution" (CONF-001)                                                      |
| GET    | `/api/contentProviders`         | `specs/sync-reconciliation.md` § "Content Provider Registry"                                                                |
| GET    | `/api/diagnostics/bundle`       | `specs/api-surface.md` § "Diagnostics Bundle" (DIAG-001)                                                                    |
| POST   | `/api/diagnostics/client-event` | `specs/api-surface.md` § "Diagnostics Bundle" (DIAG-002)                                                                    |
| GET    | `/api/entitlements`             | `specs/ticket-lifecycle.md` § "Entitlement Listing"                                                                         |
| POST   | `/api/entitlements/revoke`      | `specs/ticket-lifecycle.md` § "Entitlement Revocation"                                                                      |
| POST   | `/api/invites/create`           | `specs/ticket-lifecycle.md` § "Ticket Issuance", § "Invite String Format"                                                   |
| GET    | `/api/invites/list`             | OpenAPI-only (listing)                                                                                                      |
| POST   | `/api/invites/redeem`           | `specs/ticket-lifecycle.md` § "Invite String Format"; `specs/authorization.md` § "Self-Join Rejection" (JOIN-001)           |
| GET    | `/api/mounts`                   | `specs/api-surface.md` § "Mount Listing"                                                                                    |
| GET    | `/api/nodeInfo`                 | `specs/web-infrastructure.md` § "Express Proxy Server"                                                                      |
| GET    | `/api/openapi.json`             | OpenAPI-only (the schema document itself)                                                                                   |
| GET    | `/api/peers`                    | `specs/authorization.md` § "Peer Grant Updates", § "Peer Labels"; `specs/endpoint-runtime.md` § "Connection Path Reporting" |
| POST   | `/api/peers/grant`              | `specs/authorization.md` § "Peer Grant Updates"                                                                             |
| POST   | `/api/peers/label`              | `specs/authorization.md` § "Peer Labels"                                                                                    |
| POST   | `/api/peers/revoke`             | `specs/authorization.md` § "Peer Revocation", § "Per-Share Peer Revocation"                                                 |
| POST   | `/api/peers/revokeShare`        | `specs/authorization.md` § "Per-Share Peer Revocation"                                                                      |
| GET    | `/api/shareConflicts`           | `specs/sync-reconciliation.md` § "Conflict Recording"                                                                       |
| POST   | `/api/shareCreate`              | `specs/space-identity.md` § "Space Creation"                                                                                |
| GET    | `/api/sharePeers`               | `specs/endpoint-runtime.md` § "Connection Path Reporting"                                                                   |
| POST   | `/api/shareRemove`              | `specs/space-identity.md` § "Space Removal"                                                                                 |
| GET    | `/api/shareSyncProgress`        | `specs/sync-reconciliation.md` § "Sync Progress Reporting"                                                                  |
| POST   | `/api/shareFreePath`            | `specs/sync-reconciliation.md` § "Freeing a Mirrored Path" (SYNC-017)                                                       |
| POST   | `/api/shareRestorePath`         | `specs/sync-reconciliation.md` § "Freeing a Mirrored Path" (SYNC-018)                                                       |
| GET    | `/api/shares/{id}/compat`       | `specs/sync-reconciliation.md` § "Peer Path Safety"                                                                         |
| GET    | `/api/shares/{id}/freed`        | `specs/sync-reconciliation.md` § "Freeing a Mirrored Path" (SYNC-018)                                                       |
| GET    | `/api/sharesList`               | `specs/space-identity.md` § "Space Listing"                                                                                 |
| POST   | `/api/tickets/constraints`      | `specs/ticket-lifecycle.md` § "Ticket Constraint Updates"                                                                   |
| GET    | `/api/tickets/issued`           | OpenAPI-only (listing)                                                                                                      |
| GET    | `/api/tickets/joined`           | OpenAPI-only (listing)                                                                                                      |
| POST   | `/api/tickets/revoke`           | `specs/ticket-lifecycle.md` § "Ticket Revocation"                                                                           |
| GET    | `/api/trust/discoverable`       | `specs/authorization.md` § "Trust API Contract" (TRUST-004)                                                                 |
| DELETE | `/api/trust/grant`              | `specs/authorization.md` § "Trust API Contract" (TRUST-002)                                                                 |
| POST   | `/api/trust/grant`              | `specs/authorization.md` § "Trust API Contract" (TRUST-001)                                                                 |
| GET    | `/api/trust/grants`             | `specs/authorization.md` § "Trust API Contract" (TRUST-003)                                                                 |
| GET    | `/api/trust/peers`              | `specs/authorization.md` § "Trust API Contract" (TRUST-009)                                                                 |
| POST   | `/api/trust/new-space-default`  | `specs/authorization.md` § "Trust API Contract" (TRUST-008)                                                                 |
| POST   | `/api/validatePath`             | `specs/space-identity.md` § "Root Path Validation"                                                                          |

## § Mount Listing

`GET /api/mounts` lists the entries of `proc/self/mounts` whose source is a block device or a remote path, each with `source`, `target`, `fsType`, `isReadOnly` and `isDirectory`.

`isDirectory` reports whether the mount target is a directory in the backend's filesystem view: true for directory targets, including those whose name contains a dot, and false for file bind mounts such as `/etc/hosts` and for targets that cannot be inspected. Consumers filter folder pickers and the Locations list on this field instead of inferring folder-ness from the target path's shape.

Bound tests: `packages/backend/tests/api_shares.rs` (`mounts_list_items_have_expected_fields`, `mounts_list_reports_directory_state_from_the_filesystem`), `packages/backend/src/fs/validation.rs` (`mount_descriptor_reports_directory_targets_from_the_filesystem`), `packages/web/src/client/utils/__tests__/mountUtils.test.mts` (`isDirectoryMount`).

## § Diagnostics Bundle

A beta tester hands the owner one archive instead of a screenshot and a description. The archive names the build it came from and carries the state the process already holds; it is assembled on request, never written to disk, and dies with the process.

`GET /api/diagnostics/bundle` answers `application/zip` with these members, each serialised from the same value its endpoint serves:

| Member                | Source                                                                          |
| --------------------- | ------------------------------------------------------------------------------- |
| `node-info.json`      | `GET /api/nodeInfo`                                                             |
| `config.json`         | the effective configuration the process runs                                    |
| `activity.json`       | `GET /api/activity`                                                             |
| `download-stats.json` | the per-provider download tracker                                               |
| `provider-stats.json` | `GET /api/contentProviders`                                                     |
| `client-events.json`  | the client error ring (DIAG-002)                                                |
| `blob-reclaim.json`   | the reclaimer's last completed run and the oldest staged plan's age (SPACE-012) |
| `space_shadow.json`   | the byte-plane shadow's counters and its bounded sample ring (AUTH-047)         |
| `collectedAt.json`    | `{"collectedAt": "<RFC 3339, UTC>"}`                                            |

**DIAG-001 (MUST).** The bundle MUST carry no log content of any kind and MUST answer `413` naming its cap rather than stream an unbounded body. The subscriber writes to stdout, so the process cannot read its own history; the owner pairs the archive with `docker compose logs --since <collectedAt>`. The cap is 8 MiB. The response also carries `x-kinhive-collected-at` and a `content-disposition` filename of `kinhive-diagnostics-<short-sha>-<collectedAt>.zip`, so a caller can name what it saves. <!-- invariant: DIAG-001 -->

The cap is a defensive bound, not a limit a request reaches: the activity ring (`STORE_MAX_ACTIVITY_EVENTS`, default 200) and the client-event ring (`DIAGNOSTICS_MAX_CLIENT_EVENTS`, default 100) together bound a filled bundle at ~4.6 MiB, measured with both rings at their configured caps and maximum-length content. The guard is therefore bound at its own boundary — `enforce_bundle_cap` is exercised at `cap - 1`, `cap` and `cap + 1` with a small cap, and the rejection asserts both the `413` status and a body naming the observed size and the cap — rather than by driving the endpoint past 8 MiB.

**DIAG-002 (MUST).** `POST /api/diagnostics/client-event` MUST store one report in an in-memory ring capped by `DIAGNOSTICS_MAX_CLIENT_EVENTS` (default 100), dropping the oldest entry rather than growing, and MUST reject a body over 16 KiB with `413`. The ring MUST NOT feed the user-facing activity feed: the feed is a product surface, while a raw JavaScript stack trace is diagnostic material. <!-- invariant: DIAG-002 -->

Bound tests: `packages/backend/tests/api_diagnostics.rs` (`bundle_contains_every_member`, `bundle_carries_no_log_and_a_collection_time`, `bundle_config_carries_no_secrets`, `api_diagnostics_bundle_carries_the_oldest_staged_plan_age`, `client_event_ring_is_capped`, `client_event_body_over_the_cap_is_rejected`), `packages/backend/src/handlers/diagnostics.rs` (`bundle_cap_boundary_answers_413_naming_the_cap`, `bundle_cap_is_eight_mebibytes`), `packages/backend/tests/api_node_info.rs` (`node_info_reports_the_build_stamp`), `packages/web/src/client/utils/__tests__/errorCapture.test.mts`, `packages/web/src/client/components/__tests__/SettingsTab.test.mts`, `packages/web/src/client/components/__tests__/AppHeader.test.mts`.
