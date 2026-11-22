# User Story 8: Living Specification Documents for Evergreen Test Traceability

## Status

- State: Done
- Readiness: Done
- Priority: Medium

## Summary

As a developer reading a failing test, I want the test to point me to a living specification that always describes the **current expected behavior** so I can immediately determine whether the test or the app is wrong.

## Problem Statement

User stories in `requirements/` describe **write-time intent** — what was wanted when the story was written. As the product evolves, later stories supersede earlier ones. Tests that reference stories point to stale sources of truth. The developer facing a test failure cannot answer: "Is the test wrong, or is the app wrong?"

Additionally, several documents in `docs/` describe system behavior but are organized by topic/history rather than by testable domain. Some are outdated or overlap with requirements.

## Solution

Create `specs/` — a set of **living specification documents** organized by domain, describing **current expected behavior**. Each spec:

1. Is always current — updated in the same PR that changes behavior
2. Is organized by domain (not by story or ticket)
3. Has testable sections with stable `§` headings
4. Lists which stories informed each section (traceability to requirements)
5. Serves as the authoritative "source of truth" for tests

### Relationship to SPDD

```mermaid
graph LR
    R["requirements/<br/>User Stories<br/>(write-time intent)"] -->|"inform"| S["specs/<br/>Living Specs<br/>(current behavior)"]
    S -->|"implemented by"| C["spdd/prompt/<br/>REASONS Canvas<br/>(how to build)"]
    C -->|"generates"| CODE["Source Code"]
    CODE -->|"tested against"| S
    R -.->|"superseded by later stories"| R
    S -->|"always current"| S
```

- **specs/** = behavior contract (what to expect — for testers and reviewers)
- **spdd/prompt/** = implementation contract (how to build — for builders)
- **requirements/** = business intent (what was wanted — for product)

These are complementary, not competing. The Canvas implements the spec; tests verify the spec.

## Acceptance Criteria

### Phase 1: Create Initial Specs from Existing Docs

- [ ] Create `specs/` directory with initial spec files extracted from existing `docs/` and stories
- [ ] Migrate behavioral content from `docs/` to `specs/` (keep architectural/process docs in `docs/`)
- [ ] Each spec organized by domain with `§` section headings
- [ ] Each section includes `<!-- Informed by: ... -->` traceability comment

### Phase 2: Annotate Existing Tests

- [ ] Backend tests include `/// Spec: specs/<file>.md § "<section>"` annotations
- [ ] Frontend tests include `// Spec: specs/<file>.md § "<section>"` annotations
- [ ] New tests require spec annotations

### Phase 3: PR Checklist Enforcement

- [ ] Update `.github/copilot-instructions.md` PR checklist:
  - "If a PR changes observable behavior, update the corresponding `specs/` section"
  - "New tests must include a `Spec:` annotation"

### Phase 4: Optional Automation

- [ ] Pre-commit hook validates `Spec:` annotations reference existing spec headings

## Initial Spec Files

Based on existing `docs/` content and domain boundaries:

| Spec File                | Source                                                                              | Domain                                    |
| ------------------------ | ----------------------------------------------------------------------------------- | ----------------------------------------- |
| `space-identity.md`      | spdd/analysis/01-content-sharing-design.md, spdd/analysis/02-backup-space-design.md | Space creation, identity, naming          |
| `authorization.md`       | spdd/analysis/03-connection-security-design.md, User-story-6                        | Auth, grants, revocation, Cedar           |
| `sync-reconciliation.md` | reconciler.rs (historical) (behavioral parts)                                       | Entry sync, conflict resolution           |
| `ticket-lifecycle.md`    | spdd/analysis/08-ticket-architecture-design.md                                      | Ticket creation, constraints, consumption |
| `watcher-behavior.md`    | (inline in code)                                                                    | File watching, ignore patterns, debounce  |

## docs/ Migration Plan

| Current File                             | Action                                                 | Rationale                                                        |
| ---------------------------------------- | ------------------------------------------------------ | ---------------------------------------------------------------- |
| `01-content-sharing.md`                  | Migrate behavioral parts → `specs/space-identity.md`   | Contains "current expected behavior" mixed with design rationale |
| `02-backup-space.md`                     | Migrate behavioral parts → `specs/space-identity.md`   | Backup space is a space variant                                  |
| `03-connection-security.md`              | Migrate behavioral parts → `specs/authorization.md`    | Security model = authorization spec                              |
| `04-iroh-worklog.md`                     | Keep in `docs/`                                        | Historical worklog, not behavioral spec                          |
| `05-project-structure-and-guidelines.md` | Keep in `docs/`                                        | Process/structure, not behavior                                  |
| `06-openapi-frontend-discovery.md`       | Keep in `docs/`                                        | Process/workflow, not behavior                                   |
| `07-testing-strategy.md`                 | Keep in `docs/`                                        | Process, not behavior                                            |
| `08-ticket-architecture.md`              | Migrate behavioral parts → `specs/ticket-lifecycle.md` | Contains testable behavior                                       |
| `p2p-media.sharing-architecture.md`      | Keep in `docs/`                                        | Architecture overview                                            |
| `spdd-migration.md`                      | Keep in `docs/`                                        | Process                                                          |
| `spdd-workflow-reference.md`             | Keep in `docs/`                                        | Process                                                          |

## Out of Scope

- Automated spec↔test reference validation (Phase 4, future)
- Spec versioning or changelog
- Moving `docs/` directory itself (only migrating behavioral content)

## Dependencies

- No external dependencies
- Builds on SPDD workflow already in place

## Archive

- archived: 2026-10-28
