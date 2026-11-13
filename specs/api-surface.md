# Spec: API Surface Coverage

> Living specification — always reflects current expected behavior.
> Updated in the same PR that changes behavior.

## § Route Coverage

<!-- Informed by: [User-story-108] -->

Every route of the generated OpenAPI document
(`packages/web/src/client/generated/openapi.json`) is either named in a spec contract
(column "Contract") or listed here as covered by the OpenAPI schema alone ("OpenAPI-only") —
pure listing routes whose request and response shapes are fully described by the schema and
that add no behavior beyond the listing itself. The row list is generated from
`openapi.json`, never from memory; when a route is added, extend this table in the same PR.

| Method | Route                        | Coverage                                                                                                          |
| ------ | ---------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| GET    | `/api/activity`              | OpenAPI-only (listing)                                                                                            |
| POST   | `/api/admin/compact`         | `specs/authorization.md` § "Event Compaction"                                                                     |
| POST   | `/api/admin/prune-invites`   | `specs/ticket-lifecycle.md` § "Expired Pending Link Retention" (TLC-005)                                          |
| POST   | `/api/conflicts/resolve`     | `specs/sync-reconciliation.md` § "Peer Path Safety" (DOC-KEY-005), § "Conflict Recording"                         |
| POST   | `/api/conflicts/resolve-all` | `specs/sync-reconciliation.md` § "Bulk Conflict Resolution" (CONF-001)                                            |
| GET    | `/api/contentProviders`      | `specs/sync-reconciliation.md` § "Content Provider Registry"                                                      |
| GET    | `/api/entitlements`          | `specs/ticket-lifecycle.md` § "Entitlement Listing"                                                               |
| POST   | `/api/entitlements/revoke`   | `specs/ticket-lifecycle.md` § "Entitlement Revocation"                                                            |
| POST   | `/api/invites/create`        | `specs/ticket-lifecycle.md` § "Ticket Issuance", § "Invite String Format"                                         |
| GET    | `/api/invites/list`          | OpenAPI-only (listing)                                                                                            |
| POST   | `/api/invites/redeem`        | `specs/ticket-lifecycle.md` § "Invite String Format"; `specs/authorization.md` § "Self-Join Rejection" (JOIN-001) |
| GET    | `/api/mounts`                | `specs/api-surface.md` § "Mount Listing"                                                                          |
| GET    | `/api/nodeInfo`              | `specs/web-infrastructure.md` § "Express Proxy Server"                                                            |
| GET    | `/api/openapi.json`          | OpenAPI-only (the schema document itself)                                                                         |
| GET    | `/api/peers`                 | `specs/authorization.md` § "Peer Grant Updates"; `specs/endpoint-runtime.md` § "Connection Path Reporting"        |
| POST   | `/api/peers/grant`           | `specs/authorization.md` § "Peer Grant Updates"                                                                   |
| POST   | `/api/peers/revoke`          | `specs/authorization.md` § "Peer Revocation", § "Per-Share Peer Revocation"                                       |
| POST   | `/api/peers/revokeShare`     | `specs/authorization.md` § "Per-Share Peer Revocation"                                                            |
| GET    | `/api/shareConflicts`        | `specs/sync-reconciliation.md` § "Conflict Recording"                                                             |
| POST   | `/api/shareCreate`           | `specs/space-identity.md` § "Space Creation"                                                                      |
| GET    | `/api/sharePeers`            | `specs/endpoint-runtime.md` § "Connection Path Reporting"                                                         |
| POST   | `/api/shareRemove`           | `specs/space-identity.md` § "Space Removal"                                                                       |
| GET    | `/api/shareSyncProgress`     | `specs/sync-reconciliation.md` § "Sync Progress Reporting"                                                        |
| POST   | `/api/shareFreePath`         | `specs/sync-reconciliation.md` § "Freeing a Mirrored Path" (SYNC-017)                                             |
| POST   | `/api/shareRestorePath`      | `specs/sync-reconciliation.md` § "Freeing a Mirrored Path" (SYNC-018)                                             |
| GET    | `/api/shares/{id}/compat`    | `specs/sync-reconciliation.md` § "Peer Path Safety"                                                               |
| GET    | `/api/shares/{id}/freed`     | `specs/sync-reconciliation.md` § "Freeing a Mirrored Path" (SYNC-018)                                             |
| GET    | `/api/sharesList`            | `specs/space-identity.md` § "Space Listing"                                                                       |
| POST   | `/api/tickets/constraints`   | `specs/ticket-lifecycle.md` § "Ticket Constraint Updates"                                                         |
| GET    | `/api/tickets/issued`        | OpenAPI-only (listing)                                                                                            |
| GET    | `/api/tickets/joined`        | OpenAPI-only (listing)                                                                                            |
| POST   | `/api/tickets/revoke`        | `specs/ticket-lifecycle.md` § "Ticket Revocation"                                                                 |
| GET    | `/api/trust/discoverable`    | `specs/authorization.md` § "Trust API Contract" (TRUST-004)                                                       |
| DELETE | `/api/trust/grant`           | `specs/authorization.md` § "Trust API Contract" (TRUST-002)                                                       |
| POST   | `/api/trust/grant`           | `specs/authorization.md` § "Trust API Contract" (TRUST-001)                                                       |
| GET    | `/api/trust/grants`          | `specs/authorization.md` § "Trust API Contract" (TRUST-003)                                                       |
| POST   | `/api/validatePath`          | `specs/space-identity.md` § "Root Path Validation"                                                                |

## § Mount Listing

`GET /api/mounts` lists the entries of `proc/self/mounts` whose source is a block device or a
remote path, each with `source`, `target`, `fsType`, `isReadOnly` and `isDirectory`.

`isDirectory` reports whether the mount target is a directory in the backend's filesystem view:
true for directory targets, including those whose name contains a dot, and false for file bind
mounts such as `/etc/hosts` and for targets that cannot be inspected. Consumers filter folder
pickers and the Locations list on this field instead of inferring folder-ness from the target
path's shape.

Bound tests: `packages/backend/tests/api_shares.rs` (`mounts_list_items_have_expected_fields`,
`mounts_list_reports_directory_state_from_the_filesystem`), `packages/backend/src/fs/validation.rs`
(`mount_descriptor_reports_directory_targets_from_the_filesystem`),
`packages/web/src/client/utils/__tests__/mountUtils.test.mts` (`isDirectoryMount`).
