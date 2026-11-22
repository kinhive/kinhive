# REASONS Canvas — Living Specification Documents

| Field         | Value                                                                                    |
| ------------- | ---------------------------------------------------------------------------------------- |
| **Canvas ID** | GGQPA-XXX-202507041200                                                                   |
| **Story**     | `spdd/archive/User-story-8/requirements/[User-story-8]living-specification-documents.md` |
| **Status**    | Phase 1–3 implemented                                                                    |

## R — Requirements

Create `specs/` directory with living specification documents that describe **current expected behavior**, organized by domain. Annotate all backend tests with `Spec:` references. Update PR checklist to enforce spec/test co-evolution.

### Acceptance Criteria

- [x] Phase 1: Create initial specs from existing docs
- [x] Phase 2: Annotate existing backend tests
- [x] Phase 3: PR checklist enforcement
- [ ] Phase 4: Optional automation (deferred)

## E — Existing Landscape

Prior to this change:

- `docs/` contained a mix of behavioral specs, architectural overviews, process docs, and historical worklogs
- Tests had no traceability to specifications
- No mechanism to determine if a failing test reflected a spec violation or a stale test

## A — Approach

### Spec Files Created

| File                           | Domain                                                     | Source                |
| ------------------------------ | ---------------------------------------------------------- | --------------------- |
| `specs/space-identity.md`      | Space creation, identity, listing, removal, capabilities   | docs/01, docs/02      |
| `specs/authorization.md`       | TLS identity, whitelist, tickets, entitlements, revocation | docs/03, User-story-6 |
| `specs/sync-reconciliation.md` | Mirror sync, bidirectional sync, LWW, progress             | docs/04               |
| `specs/ticket-lifecycle.md`    | Ticket issuance, statuses, constraints, entitlements       | docs/08               |
| `specs/watcher-behavior.md`    | File watching, ignore patterns, mount validation           | inline code           |

### Test Annotation Format

```rust
/// Spec: specs/<file>.md § "<Section Heading>"
#[tokio::test]
async fn test_name() { ... }
```

### Relationship to SPDD

- **specs/** = behavior contract (what to expect — for testers and reviewers)
- **spdd/prompt/** = implementation contract (how to build — for builders)
- **requirements/** = business intent (what was wanted — for product)

## S — Security

No security impact. Spec files are documentation artifacts only.

## O — Operability

Specs are plain Markdown files requiring no tooling. `Spec:` annotations are doc comments with no runtime impact.

## N — Norms

- PR checklist updated in `.github/copilot-instructions.md`:
  - "If a PR changes observable behavior, update the corresponding `specs/` section"
  - "New tests must include a `Spec:` annotation pointing to the relevant spec section"
- Architecture section updated to reference `specs/` and new backend module boundaries

## S — Safeguards

- Tests continue to pass after annotation (verified: 55/55 pass)
- Spec sections use stable `§` headings for durable references
- Each spec section includes `<!-- Informed by: ... -->` traceability to source stories

## Implementation Log

| Phase   | Commit        | Notes                                       |
| ------- | ------------- | ------------------------------------------- |
| Phase 1 | (this commit) | 5 spec files created                        |
| Phase 2 | (this commit) | ~80 test annotations across 10 test files   |
| Phase 3 | (this commit) | PR checklist + architecture section updated |
