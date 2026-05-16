# REASONS Canvas: SPDD AI-First Workflow Guardrails (Story 28)

## Requirements

Source: `requirements/[User-story-28]spdd-ai-first-workflow-guardrails.md`

### Functional Requirements

1. **Canonical Workflow Documentation**: One authoritative place describes the SPDD flow (classify → artifacts → implement → review → merge). Other files link rather than duplicate.
2. **Artifact Role Clarity**: Document the relationship between `requirements/`, `specs/`, `spdd/analysis/`, `spdd/prompt/`, `spdd/review/`, and `spdd/archive/`.
3. **Review Lifecycle**: Define when review reports are created, when findings are resolved, and when reports are deleted or archived.
4. **Archive Policy**: Introduce `spdd/archive/` with concrete rules for what can move there and when.
5. **Deterministic Hook Improvements**: Add optional commit trailers (`SPDD-Prompt:`, `Behavior-Changed:`) and validate them when present.
6. **Advisory LLM Guardrails**: Warn (but don't block) when diffs suggest behavior change without `specs/` update, or when lightweight classification is used for high-risk domains.
7. **Guidance Pruning**: Process to consolidate and reduce always-on agent instructions instead of only appending.

### Non-Functional Requirements

- All deterministic checks must be fast (< 1s) and have zero false positives.
- LLM checks must be advisory-only on first deployment (non-blocking).
- No disruption to existing commit flow — new trailers are optional until proven stable.
- Agent instruction files (`.github/copilot-instructions.md`) must shrink or stay the same size after consolidation.

## Environment

### Current State

- **Hooks**: `precommit-spdd-gate.sh` (30 lines) checks artifact presence; `commitmsg-spdd-instruction-gate.sh` (39 lines) validates SPDD/Instructions-Read trailers.
- **Docs**: `docs/spdd-workflow-reference.md` (162 lines) describes naming, lifecycle, and review. `.github/copilot-instructions.md` (~70 lines SPDD section) duplicates much of it.
- **Templates**: `spdd/template/{backend-norms,frontend-norms,global-safeguards}.md` — reusable canvas sections.
- **Review**: `spdd/review/lightweight-waiver.md` is the only active review artifact. No review template exists.
- **Archive**: `spdd/archive/` doesn't exist yet.
- **Specs**: `specs/` directory has 7 living spec files but is NOT mentioned in the SPDD flow documentation.

### Technology Stack

- Shell scripts (bash) for commit hooks (via lefthook)
- Markdown for all documentation
- Git commit trailers for metadata
- LLM checks: TBD (small model, e.g., prompt in YAML/JSON format)

### Constraints

- Hooks are already managed by lefthook (`lefthook.yml`)
- Cannot add external CI dependencies (offline-first project)
- LLM guardrails must work without network access (local model or deferred to CI)
- Must not break existing `SPDD: lightweight` workflow for quick fixes

## Architecture

### Phase Implementation Strategy

```
Phase 1: Workflow Contract (docs only)
  └── Consolidate + link (no new hooks)
Phase 2: Review Usage (docs + template)
  └── Add review template, document lifecycle
Phase 3: Archive Policy (docs + mkdir on first use)
  └── Archive rules, no automation yet
Phase 4: Deterministic Hook Improvements (shell scripts)
  └── New optional trailers, path validation
Phase 5: LLM Guardrails (advisory script)
  └── New hook script, non-blocking
Phase 6: Guidance Pruning (docs consolidation)
  └── Reduce copilot-instructions, deduplicate
```

### File Changes per Phase

| Phase | Files Modified                                     | Files Created                         |
| ----- | -------------------------------------------------- | ------------------------------------- |
| 1     | `docs/spdd-workflow-reference.md`                  | —                                     |
| 2     | `docs/spdd-workflow-reference.md`                  | `spdd/template/review-report.md`      |
| 3     | `docs/spdd-workflow-reference.md`                  | —                                     |
| 4     | `scripts/hooks/commitmsg-spdd-instruction-gate.sh` | —                                     |
| 5     | `lefthook.yml`                                     | `scripts/hooks/advisory-spdd-lint.sh` |
| 6     | `.github/copilot-instructions.md`                  | —                                     |

## Spec References

- `specs/` behavior contract model: Story 8 (living specifications)
- Commit trailer conventions: `docs/spdd-workflow-reference.md` § "Git Commit Conventions"
- Hook enforcement: `.github/copilot-instructions.md` § "Agent Execution Gates"

## Operations

### Phase 1: Consolidate Workflow Contract

1. Expand `docs/spdd-workflow-reference.md` to be THE canonical source:
   - Add "Artifact Roles" table (from Story 28 requirement)
   - Add "specs/" relationship section: specs describe current behavior, canvas describes implementation contract
   - Add "Classify → Implement → Review" decision tree
2. In `.github/copilot-instructions.md`, replace the inline SPDD flow description with a link to `docs/spdd-workflow-reference.md`
   - Keep only: when to use full/lightweight, commands list, artifact directories, core rules

### Phase 2: Review Usage

1. Create `spdd/template/review-report.md`:

   ```markdown
   # Code Review: [Canvas Name]

   Date: YYYY-MM-DD
   Canvas: spdd/prompt/[file]
   Status: Active | Resolved

   ## Findings

   - [ ] Finding 1

   ## Resolution

   Resolved by commit [hash]. Delete this file after merge.
   ```

2. Add "Review Lifecycle" section to `docs/spdd-workflow-reference.md`:
   - Created after `/spdd-code-review` for full SPDD
   - Active while findings unresolved
   - Deleted after all findings addressed and merged
   - If insights are durable, move to `spdd/analysis/` instead

### Phase 3: Archive Policy

Add "Archive Rules" section to `docs/spdd-workflow-reference.md`:

- **What goes to archive**: Completed review reports (if not deleted), obsolete analysis superseded by newer analysis, canvas for features that shipped and are unlikely to change.
- **What stays active**: All `specs/` files, all `spdd/prompt/` files for features under development, `spdd/template/` files.
- **Process**: Move file to `spdd/archive/`, add front-matter `Archived: YYYY-MM-DD` and `Superseded-By: <path>`.
- **Directory created**: Only when first artifact is archived (no empty directory).

### Phase 4: Deterministic Hook Improvements

Update `scripts/hooks/commitmsg-spdd-instruction-gate.sh`:

1. Parse optional `SPDD-Prompt:` trailer — if present, validate path exists on disk.
2. Parse optional `Behavior-Changed:` trailer — if `yes`, require at least one `specs/` file staged.
3. For `SPDD: full` without `SPDD-Prompt:`, accept if `requirements/` or `spdd/analysis/` changed (early SPDD stages before canvas exists).
4. Keep all new checks non-blocking on first iteration (warn, don't fail).

### Phase 5: Advisory LLM Guardrails

1. Create `scripts/hooks/advisory-spdd-lint.sh`:
   - Run only when `ADVISORY_SPDD_LINT=1` is set (opt-in)
   - Uses git diff content to detect likely behavior changes (heuristic: new routes, changed error messages, modified validation)
   - Warns if behavior change detected but no `specs/` staged
   - Warns if `SPDD: lightweight` touches sync/auth/entitlement paths
   - Output is informational (exit 0 always)
2. Add to `lefthook.yml` as a non-blocking pre-push hook.
3. Document model choice and prompt in `scripts/hooks/advisory-spdd-lint.sh` header.

### Phase 6: Guidance Pruning

1. Reduce `.github/copilot-instructions.md` SPDD section by ~40 lines:
   - Remove duplicated flow description (link to workflow-reference)
   - Remove duplicated artifact directory list (link to workflow-reference)
   - Keep: classification examples, commands, core rules, execution gates
2. Add "Guideline Audit" section to `docs/spdd-workflow-reference.md`:
   - Before adding new always-on instruction, identify what it replaces
   - Path-specific instructions link to workflow docs, don't repeat them
   - Periodic audit: remove stale instructions that no longer apply

## Norms

### Documentation Norms

- One source of truth per concept — link, don't duplicate
- All lifecycle rules use concrete state names (Active, Resolved, Archived)
- Hook scripts include inline comments explaining each check

### Process Norms

- New trailers are optional for 2 weeks before considering blocking enforcement
- LLM checks start advisory (exit 0) — promote to blocking only after measuring FP rate
- Archive actions require explicit justification (front-matter reason)

## Safeguards

### Backward Compatibility

- Existing `SPDD: lightweight` workflow continues to work unchanged
- Existing `SPDD: full` workflow only gains optional enhancements
- No existing passing hook will start failing after these changes

### Risk Mitigation

- Phase 4 new checks are non-blocking initially (`warn` mode)
- Phase 5 LLM checks are opt-in (`ADVISORY_SPDD_LINT=1`)
- Phase 6 consolidation is reviewed for completeness before removing text

### Out of Scope

- Fully automated semantic equivalence checking between code and canvas
- Blocking LLM hooks on first iteration
- Archiving existing active artifacts
- Replacing `specs/` with `spdd/prompt/`
