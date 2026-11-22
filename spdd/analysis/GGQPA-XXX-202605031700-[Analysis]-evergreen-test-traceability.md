# Analysis: Evergreen Test–Requirement Traceability

## Status

- Date: 2026-05-03
- Trigger: Need for tests to point to "source of truth" that remains correct even as user stories supersede each other

---

## Problem

User stories in `requirements/` document **write-time intent** — what was wanted _when the story was written_. As the product evolves, Story 3 may partially supersede Story 1. If a test points to Story 1, and Story 3 changed the expected behavior, the test's "source of truth" reference is now stale. The developer facing a failing test cannot answer: _"Is the test wrong, or is the app wrong?"_

What we need: tests point to an **evergreen** artifact that always reflects **current expected behavior**.

## Options Considered

### Option A: Living Spec Documents (Recommended)

Maintain a set of **specification files** (not stories) that describe _current_ expected behavior. Stories feed into specs; when a story changes behavior, the spec is updated in the same PR.

```
specs/
├── space-identity.md          # How Spaces are created, identified, shared
├── authorization.md           # Who can do what, when (Cedar, grants, lifecycle)
├── sync-reconciliation.md     # How entries are reconciled, conflicts handled
├── blob-serving.md            # Content delivery, provider registry, dedup
├── ticket-lifecycle.md        # Ticket creation, constraints, consumption, revocation
└── watcher-behavior.md        # File watching, ignore patterns, debounce
```

Tests reference specs, not stories:

```rust
/// Spec: specs/authorization.md § "Revocation takes effect immediately"
#[tokio::test]
async fn revoked_peer_cannot_sync() { ... }
```

**SPDD integration:** Specs become the "evergreen view" that REASONS Canvases implement. The flow becomes:

```mermaid
graph LR
    R[requirements/<br/>User Stories] -->|inform| S[specs/<br/>Living Specs]
    S -->|implemented by| C[spdd/prompt/<br/>REASONS Canvas]
    C -->|generates| Code
    Code -->|tested against| S
    R -.->|superseded by later stories| R
    S -->|always current| S
```

**Pros:**

- Specs are always current — updating them is a PR requirement when behavior changes
- Tests have a single, authoritative reference
- Specs are human-readable and reviewable
- Natural fit with SPDD: Canvas implements spec, code implements Canvas, tests verify spec

**Cons:**

- Another artifact to maintain (but replaces the problem, doesn't add to it)
- Requires discipline to update specs when stories change behavior

### Option B: Tests Reference REASONS Canvas Directly

SPDD Canvases in `spdd/prompt/` already describe intended behavior. Tests could reference the Canvas section:

```rust
/// Canvas: spdd/prompt/GGQPA-003-authorization.md § "Norm: revocation-drain"
#[tokio::test]
async fn revoked_peer_cannot_sync() { ... }
```

**Pros:**

- No new artifact — reuses existing SPDD deliverables
- Canvases are already detailed and structured

**Cons:**

- Canvases are **implementation specs**, not **behavior specs** — they describe _how to build_, not _what to expect_
- Canvas naming includes timestamps and ticket IDs — fragile references
- Not all behavior has a Canvas (lightweight SPDD skips them)
- Canvases can be updated via `/spdd-sync` without reviewing test references

### Option C: Annotated User Stories with Supersession Chain

Add a `superseded-by` field to stories:

```markdown
# User Story 1: Basic Sharing

Superseded-By: [User-story-3], [User-story-6]
```

Tests reference the latest non-superseded story in the chain.

**Pros:**

- Minimal new artifacts
- Story history is preserved

**Cons:**

- Following the chain is tedious ("Story 1 → superseded by 3 → superseded by 6 → still current")
- Partial supersession is hard to express ("Story 6 changes auth but not sharing")
- No single document shows current expected behavior

### Option D: Test Contracts (Executable Specs)

Write behavior specs as test fixtures that are both documentation and validation:

```rust
mod spec_authorization {
    /// When a peer's grant is revoked, active sync must stop within one cycle.
    #[tokio::test]
    async fn revocation_stops_sync() { ... }

    /// A Read-capability peer cannot create document entries.
    #[tokio::test]
    async fn read_peer_cannot_write() { ... }
}
```

**Pros:**

- Spec and test are the same artifact — can't go out of sync
- Clear, behavior-driven structure

**Cons:**

- Doesn't solve the "what's the intended behavior?" question for non-test-readers
- Hard to review spec changes (buried in test code)
- Doesn't integrate with SPDD document flow

---

## Recommendation: Option A (Living Specs) with SPDD Integration

### Artifact: `specs/`

A new top-level directory containing **living specification documents**. Each spec:

1. Describes **current expected behavior** (not historical intent)
2. Is organized by **domain** (not by story or ticket)
3. Uses **testable sections** with stable anchors (§ headings)
4. Is **updated in the same PR** that changes the behavior
5. Lists **which stories informed** each section (traceability back to requirements)

### Spec Structure

```markdown
# Spec: Authorization

## § Revocation Takes Effect Immediately

<!-- Informed by: [User-story-6] Phase 1 -->

When a peer's grant is revoked:

- Active sync tasks for that peer MUST stop within one sync cycle
- The QUIC connection MUST be closed if no other grants remain
- The AuthHook whitelist MUST be updated before the HTTP response returns

## § Cedar Policy Re-evaluation

<!-- Informed by: [User-story-6] Phase 2 -->

Before each sync cycle, the peer's Cedar policy MUST be re-evaluated. If the policy now denies access (e.g., ExpiresAfter elapsed):

- The sync task stops itself
- An EntitlementExpired activity event is recorded
```

### Test Annotation Convention

```rust
// Backend (Rust)
/// Spec: specs/authorization.md § "Revocation Takes Effect Immediately"
#[tokio::test]
async fn revoked_peer_cannot_sync() { ... }

// Frontend (TypeScript)
// Spec: specs/sync-reconciliation.md § "LWW Conflict Resolution"
test('latest writer wins on concurrent edits', () => { ... });
```

### SPDD Flow Update

```mermaid
graph TD
    US[requirements/<br/>User Story] -->|"new/changed behavior"| SP[specs/<br/>Living Spec]
    SP -->|"spec section referenced"| RC[spdd/prompt/<br/>REASONS Canvas]
    RC -->|"generates"| CODE[Source Code]
    CODE -->|"tested against"| SP

    subgraph "PR Checklist"
        A["If behavior changes → update spec"]
        B["If spec changes → update affected tests"]
        C["If test fails → check spec first"]
    end
```

### Enforcement

Add to the PR checklist in `.github/copilot-instructions.md`:

> - If a PR changes observable behavior, the corresponding `specs/` section must be updated in the same PR.
> - New tests must include a `Spec:` annotation pointing to the relevant spec section.

A future pre-commit hook could validate that `Spec:` annotations in test files reference existing spec headings (lightweight grep check).

### Migration Path

1. **Phase 1:** Create `specs/` with initial specs extracted from existing docs and stories
2. **Phase 2:** Annotate existing backend tests with `Spec:` references
3. **Phase 3:** Add PR checklist enforcement
4. **Phase 4:** Optional: pre-commit hook for spec reference validation

### Why Not Just Use REASONS Canvas?

The Canvas is an **implementation contract** — it tells the builder _how_ to implement. The spec is a **behavior contract** — it tells the tester _what to expect_. These are different audiences:

| Aspect      | REASONS Canvas                                | Living Spec            |
| ----------- | --------------------------------------------- | ---------------------- |
| Audience    | Builder                                       | Tester / reviewer      |
| Granularity | Feature-level                                 | Behavior-level         |
| Lifecycle   | Created per feature, updated via `/spdd-sync` | Continuously updated   |
| Naming      | Timestamped, ticket-scoped                    | Domain-scoped, stable  |
| Content     | Norms, safeguards, examples, edge cases       | Expected behavior only |

The Canvas _implements_ the spec. The spec _validates_ the code. Both are needed.

---

## AuthorId Cross-Space Correlation Addendum

**Finding:** AuthorId IS constant per node. iroh-docs uses a single default author (`author_default()`) across all documents. This project uses that default author for all writes.

**Privacy impact:** If Elaine has read access to Space X (from Alice) and Space Y (from Bob), and Bob contributed entries to both spaces, Elaine can see the same AuthorId β in both spaces and conclude the same person wrote in both.

**Mitigation options (for future implementation):**

1. **Per-space authors** — Call `docs.author_create()` for each new space instead of `author_default()`. Prevents cross-space correlation entirely. Moderate implementation effort.
2. **Shared space author** — All writers in a space use a single shared AuthorId (the space's signing key). Prevents identifying individual contributors but loses per-author attribution.
3. **Document the limitation** — Accept the leakage and document it in the security model.

**Recommendation:** Option 1 (per-space authors) is the right long-term fix and should be tracked as a requirement. For now, document the limitation.
