# Analysis: Documentation Directory Restructuring

## Status

- State: Analysis complete
- Execution: Not started
- Priority: Low (hygiene)

## Problem Statement

The `/docs` directory contains 11 files serving 5 distinct purposes:

| Purpose                                | Files                                                 | Current Home | Better Home                         |
| -------------------------------------- | ----------------------------------------------------- | ------------ | ----------------------------------- |
| **Unimplemented designs**              | 01-content-sharing, 02-backup-space                   | docs/        | `spdd/analysis/` or `requirements/` |
| **Implemented architecture decisions** | 03-connection-security, 08-ticket-architecture        | docs/        | `specs/` (behavior) or keep as ADRs |
| **Historical records**                 | 04-iroh-worklog                                       | docs/        | Archive or delete                   |
| **Process/contributor docs**           | 05-project-structure, 06-openapi, 07-testing-strategy | docs/        | Keep in docs/ (redefined scope)     |
| **SPDD workflow docs**                 | spdd-migration, spdd-workflow-reference               | docs/        | Keep in docs/ (process)             |
| **Architecture overview**              | p2p-media.sharing-architecture                        | docs/        | `spdd/analysis/`                    |

The confusion: docs/ has no defined scope. It's a catch-all for "anything written down."

## Proposed Resolution

Redefine `/docs` as **process and contributor documentation only** — how to work on the project, not what the project does or will do.

### Migration Plan

```mermaid
flowchart LR
    subgraph "Current docs/"
        D01[01-content-sharing]
        D02[02-backup-space]
        D03[03-connection-security]
        D04[04-iroh-worklog]
        D05[05-project-structure]
        D06[06-openapi-frontend]
        D07[07-testing-strategy]
        D08[08-ticket-architecture]
        D09[p2p-media.sharing-arch]
        D10[spdd-migration]
        D11[spdd-workflow-ref]
    end

    subgraph "Target: requirements/"
        R01[deferred stories from 01/02]
    end

    subgraph "Target: spdd/analysis/"
        A01[01 → design analysis]
        A02[02 → design analysis]
        A09[p2p-media → architecture analysis]
    end

    subgraph "Target: specs/"
        S03[03 → merge into authorization.md]
        S08[08 → merge into ticket-lifecycle.md]
    end

    subgraph "Target: docs/ (redefined)"
        K05[05 ✓ keep]
        K06[06 ✓ keep]
        K07[07 ✓ keep]
        K10[spdd-migration ✓ keep]
        K11[spdd-workflow-ref ✓ keep]
    end

    subgraph "Archive/Delete"
        X04[04-iroh-worklog → delete]
    end

    D01 --> A01
    D02 --> A02
    D03 --> S03
    D04 --> X04
    D05 --> K05
    D06 --> K06
    D07 --> K07
    D08 --> S08
    D09 --> A09
    D10 --> K10
    D11 --> K11
```

### Per-File Decisions

#### Move to `spdd/analysis/`

**01-content-sharing.md** — Unimplemented design for R/O and R/W enforcement, CRDT merging. This is a design analysis, not a current behavior spec. Move to `spdd/analysis/` and extract actionable features into deferred `requirements/` stories.

**02-backup-space.md** — Unimplemented design for backup quotas, storage allocation. Same treatment as 01.

**p2p-media.sharing-architecture.md** — System architecture overview. This is a design reference. Move to `spdd/analysis/`.

#### Merge into `specs/`

**03-connection-security.md** — The implemented portions (EndpointHooks whitelist, QUIC mutual auth) should merge into `specs/authorization.md` as a new § Connection Security section. Design-only portions (if any) become analysis.

**08-ticket-architecture.md** — The implemented ticket model, Cedar integration, and evaluated alternatives. The "current design" portions are already covered by `specs/ticket-lifecycle.md`. The "evaluated alternatives" section is ADR-style content — keep as a subsection in the spec or in a dedicated `specs/decisions/` directory.

#### Keep in `docs/` (redefined scope)

**05-project-structure-and-guidelines.md** — Contributor playbook. Process doc. ✓

**06-openapi-frontend-discovery.md** — Developer workflow. Process doc. ✓

**07-testing-strategy.md** — Test strategy and commands. Process doc. ✓

**spdd-migration.md** — SPDD adoption plan. Process doc. ✓

**spdd-workflow-reference.md** — SPDD naming/lifecycle reference. Process doc. ✓

#### Delete

**04-iroh-worklog.md** — Historical migration log. Migration is complete. No ongoing value. Delete (git history preserves it).

### New `/docs` Scope Definition

Add to `docs/README.md`:

```markdown
# docs/

Process and contributor documentation — how to work on the project.

## What belongs here

- Contributor guides and project conventions
- Development workflows and tooling setup
- Testing strategy and CI/CD documentation
- SPDD workflow references

## What does NOT belong here

- Feature designs → `spdd/analysis/`
- Current behavior specifications → `specs/`
- User stories and requirements → `requirements/`
- Architecture decision records → `specs/` or `spdd/analysis/`
```

### References to Update

Several files reference `docs/` paths:

- `.github/copilot-instructions.md` — references 03, 05, 06 in "Reference Docs" section
- `.github/instructions/backend.instructions.md` — references 03, 05
- `spdd/template/backend-norms.md` — may reference docs/
- `README.md` — may reference docs/

All references must be updated to new locations in the same commit.

## Execution Phases

### Phase 1: Define scope + easy moves

- Add `docs/README.md` with scope definition
- Move 01, 02, p2p-media to `spdd/analysis/`
- Delete 04-iroh-worklog
- Update all cross-references

### Phase 2: Spec merges

- Extract implemented portions of 03 into `specs/authorization.md`
- Extract implemented portions of 08 into `specs/ticket-lifecycle.md`
- Delete 03 and 08 after merge

### Phase 3: Renumber remaining docs

- Remove numeric prefixes (05→ project-structure, 06→ openapi-frontend, 07→ testing-strategy)
- Or keep numbering for reading order — low priority either way

## Risk Assessment

- **Low risk**: All changes are file moves and reference updates. No runtime code changes.
- **Medium effort**: Many cross-references to update across instruction files, README, and templates.
- **Recommendation**: Execute as a single SPDD-lightweight commit with comprehensive reference updates.

## Related Artifacts

- `.github/copilot-instructions.md` § Reference Docs
- `.github/instructions/backend.instructions.md` § References
- All files in `docs/`
