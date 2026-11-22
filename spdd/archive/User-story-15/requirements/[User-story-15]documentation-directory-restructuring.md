# User Story 15: Documentation Directory Restructuring

## Status

- State: Done
- Readiness: Implemented
- Priority: Low (hygiene)
- References: `spdd/analysis/GGQPA-XXX-202605041300-[Analysis]-docs-directory-restructuring.md`

## Problem

`/docs` serves as a catch-all for 5 distinct content types: unimplemented designs, historical worklogs, connection security specs, project process docs, and workflow references. This creates confusion about what's authoritative vs aspirational.

## Solution

Redefine `/docs` as **process and contributor documentation only**.

### Migration Plan

| File                                     | Action | Destination                                    |
| ---------------------------------------- | ------ | ---------------------------------------------- |
| `01-content-sharing.md`                  | Move   | `spdd/analysis/` (unimplemented design)        |
| `02-backup-space.md`                     | Move   | `spdd/analysis/` (unimplemented design)        |
| `03-connection-security.md`              | Merge  | `specs/authorization.md` (implemented spec)    |
| `04-iroh-worklog.md`                     | Delete | Historical, no ongoing value                   |
| `05-project-structure-and-guidelines.md` | Keep   | Process doc ✓                                  |
| `06-openapi-frontend-discovery.md`       | Keep   | Process doc ✓                                  |
| `07-testing-strategy.md`                 | Keep   | Process doc ✓                                  |
| `08-ticket-architecture.md`              | Merge  | `specs/ticket-lifecycle.md` (implemented spec) |
| `e2e-sync-flow-diagram.md`               | Keep   | Process/reference doc ✓                        |
| `p2p-media.sharing-architecture.md`      | Move   | `spdd/analysis/` (design exploration)          |
| `spdd-migration.md`                      | Keep   | Process doc ✓                                  |
| `spdd-workflow-reference.md`             | Keep   | Process doc ✓                                  |

### Post-migration

- Update cross-references in `README.md`, `.github/copilot-instructions.md`, and any code comments
- Add scope definition comment at top of `docs/README.md`

## Acceptance Criteria

- [x] Unimplemented designs moved to `spdd/analysis/`
- [x] Implemented specs merged into `specs/`
- [x] Historical worklog deleted
- [x] Cross-references updated
- [x] `docs/` scope definition documented
- [x] No broken links in markdown files

## Archive

- archived: 2026-10-28
