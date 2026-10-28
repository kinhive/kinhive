# User Story 28: SPDD AI-First Workflow Guardrails

## Status

- State: Done
- Readiness: Done — guardrails verified live 2026-10-28: precommit-spdd-gate blocks source changes without SPDD artifacts and passes clean commits (exit 1/0), commitmsg-spdd-instruction-gate rejects messages without SPDD/Instructions-Read trailers and accepts complete ones, advisory-spdd-lint (regex + tree-sitter AST) runs non-blocking; `docs/spdd-workflow-reference.md` is the single canonical flow (linked from `.github/copilot-instructions.md`) and `docs/spdd-guideline-audit-checklist.md` is in place. Phase 5b (LLM/SLM advisory layer) intentionally deferred and tracked separately.
- Priority: Medium (developer experience, AI alignment, long-term artifact hygiene)
- Depends on: Story 8 (living specification documents) — Done
- Related: `docs/spdd-workflow-reference.md`, `docs/spdd-migration.md`, `.github/copilot-instructions.md`, `scripts/hooks/precommit-spdd-gate.sh`, `scripts/hooks/commitmsg-spdd-instruction-gate.sh`, `scripts/hooks/advisory-spdd-lint.sh`, `scripts/hooks/advisory-spdd-lint-ast.mjs`
- Implementation notes:
  - Phase 1: Canonical SPDD flow documented in `docs/spdd-workflow-reference.md`
  - Phase 2: `spdd/review/lightweight-waiver.md` used for lightweight changes
  - Phase 3: `scripts/archive-waiver-entries.sh` implements archive policy; `spdd/archive/` populated as artifacts age out
  - Phase 4: `SPDD-Prompt:`, `Behavior-Changed:`, `SPDD-Reason:` trailers validated by `commitmsg-spdd-instruction-gate.sh`; path checks by `precommit-spdd-gate.sh`
  - Phase 5 (deterministic baseline): `advisory-spdd-lint.sh` (regex heuristics) + `advisory-spdd-lint-ast.mjs` (tree-sitter AST diff) run as advisory pre-commit hooks. No LLM/SLM in the loop yet — by design.
  - No pre-push hooks — all enforcement is pre-commit only (by design)
  - Phase 6: Guideline audit checklist published at `docs/spdd-guideline-audit-checklist.md`; cross-linked from `.github/copilot-instructions.md` and `docs/spdd-workflow-reference.md`

## Story

As an AI-first maintainer,
I want SPDD artifacts, review steps, archive rules, and lightweight semantic guardrails to make the intended workflow explicit,
so that coding agents stay aligned with business intent, current behavior, and prompt contracts without accumulating unbounded documentation clutter.

## Problem

The repository has the building blocks for SPDD, but the active workflow is still easy to misapply:

1. `requirements/`, `specs/`, and `spdd/prompt/` can be confused as competing sources of truth.
2. `spdd/review/` exists, but review reports are not yet part of the normal feature loop.
3. `spdd/archive/` is mentioned as a maintenance option, but no concrete archive policy exists.
4. Current hooks check for the presence of SPDD artifacts, but not whether the right artifact changed for the kind of work being committed.
5. Agent guidance can grow indefinitely if every workflow refinement is appended instead of consolidated or pruned.

This creates room for AI agents to follow the letter of the hooks while missing the SPDD intent: prompt-first logic changes, code-first refactor sync, current behavior specs, and separate review.

## Desired Artifact Model

The implementation should preserve this separation:

| Artifact         | Role                                                         | Mutability                                                 |
| ---------------- | ------------------------------------------------------------ | ---------------------------------------------------------- |
| `requirements/`  | Business intent and backlog history                          | Mostly append/supersede; avoid rewriting historical intent |
| `specs/`         | Current observable behavior contract for tests and reviewers | Update in the same change as behavior                      |
| `spdd/analysis/` | Durable context, research, and decision support              | Add new analysis when assumptions materially change        |
| `spdd/prompt/`   | REASONS Canvas implementation contract for AI builders       | Living; update with `/spdd-prompt-update` or `/spdd-sync`  |
| `spdd/review/`   | Temporary alignment and drift review reports                 | Ephemeral; delete or archive after findings are resolved   |
| `spdd/archive/`  | Inactive SPDD artifacts retained for audit/history           | Optional; never used for active truth                      |

## Proposed Scope

### Phase 1: Workflow Contract

Document the canonical AI-first SPDD flow in one authoritative place, then prune or link from overlapping guidance instead of duplicating it:

1. Classify work as `SPDD full` or `SPDD lightweight` before edits.
2. For full SPDD, identify related `requirements/`, `specs/`, and `spdd/prompt/` artifacts before implementation.
3. For new behavior, update `specs/` and the REASONS Canvas before or alongside code.
4. For logic corrections, run `/spdd-prompt-update` before changing code.
5. For refactors with no behavior change, change code first and run `/spdd-sync` before merge.
6. Run `/spdd-code-review` after generation or substantial AI-assisted edits.
7. Resolve review findings before merge; delete or archive review reports afterward.

### Phase 2: Review Usage

Make `spdd/review/` useful without making it permanent clutter:

1. Add a review report template or command output convention for `/spdd-code-review`.
2. Require review for full SPDD changes that generate or substantially modify source code.
3. Allow lightweight changes to use `spdd/review/lightweight-waiver.md` instead.
4. Define review lifecycle: active while findings are unresolved; deleted or moved to archive when complete.
5. Prefer a separate AI reviewer from the builder when practical.

### Phase 3: Archive Policy

Introduce archive rules only for inactive artifacts:

1. Create `spdd/archive/` if the first archived artifact is produced.
2. Archive completed review reports and obsolete analysis documents when they are no longer active guidance.
3. Archive stable canvases only after a canvas health check confirms the feature is unlikely to change and no active agent should use it as current guidance.
4. Do not archive `specs/` documents or active `spdd/prompt/` canvases.
5. Add a short index or front matter to archived artifacts indicating why they were archived and what supersedes them.

### Phase 4: Deterministic Hook Improvements

Extend existing shell hooks with objective checks before adding semantic LLM gates:

1. Add an optional `SPDD-Prompt: spdd/prompt/...` trailer for full SPDD commits.
2. Validate that `SPDD-Prompt` paths exist when present.
3. Add an optional `Behavior-Changed: yes|no` trailer.
4. If `Behavior-Changed: yes`, require a staged change under `specs/`.
5. If `SPDD: full`, require staged changes under `spdd/prompt/` or a documented reason why only `requirements/` or `spdd/analysis/` changed.
6. Keep regex/path checks blocking only when they are deterministic and low-noise.

### Phase 5: Lightweight Semantic Guardrails

Add advisory semantic-alignment checks that run cheaply on every commit. Start with deterministic implementations (AST diff + regex heuristics) and only later promote to LLM/SLM-backed checks once the baseline is well understood:

1. Warn when a diff appears to change behavior but no `specs/` file changed.
2. Warn when a commit claims `SPDD lightweight` while touching high-risk domains such as sync, reconciliation, authorization, entitlement, or API contracts.
3. Warn when implementation changes add operations, dependencies, defaults, error messages, or validation rules not represented in the related REASONS Canvas.
4. Warn when review findings appear unresolved.
5. Keep all semantic checks advisory at first; promote individual checks to blocking only after Phase 5b's false-positive gate is satisfied.
6. Record the detection technique (regex / AST / future LLM) and known limitations so the guardrail itself remains reviewable.

### Phase 5b: LLM/SLM Advisory Layer (Future)

Once the deterministic baseline (Phase 5) is stable, layer LLM/SLM-backed semantic checks on top to catch drift the AST/regex pass cannot see (e.g. "this implementation contradicts the canvas's stated invariant"):

1. Pick a small/fast model and version the prompt(s) used for each check.
2. Run as advisory only — no blocking commits on first introduction.
3. Track false positives in `spdd/review/advisory-fp-log.md` (one entry per surfaced warning that the author judged spurious).
4. Define a promotion criterion (e.g. <X% FP rate over N commits, or zero false positives over M consecutive triggers) before any LLM-backed check moves from advisory to blocking.
5. Document model choice, prompt version, and limitations alongside each check so the guardrail itself remains reviewable.
6. Phase 5b is explicitly out of scope for the initial Story 28 close-out — it is the natural follow-up.

### Phase 6: Guidance Pruning

Prevent agentic guidelines from growing forever. Materialize the discipline as a checklist at `docs/spdd-guideline-audit-checklist.md` so future SPDD process changes are forced through it:

1. Before adding new guidance, identify the current canonical location for that topic.
2. Prefer replacing or consolidating older instructions over appending another section.
3. Keep path-specific instructions focused on path-specific rules; link to SPDD workflow docs instead of repeating them.
4. Add a periodic guideline audit (codified in `docs/spdd-guideline-audit-checklist.md`) that removes stale, duplicated, or overly broad instructions.
5. Require any new always-on instruction to state what existing instruction it replaces or why it must be additive.

## Acceptance Criteria

### Workflow and Docs

- [x] The canonical SPDD flow is documented in one primary place (`docs/spdd-workflow-reference.md`).
- [x] `.github/copilot-instructions.md` links to the canonical flow via Reference Docs section.
- [x] The artifact roles for `requirements/`, `specs/`, `spdd/analysis/`, `spdd/prompt/`, `spdd/review/`, and `spdd/archive/` are documented.
- [x] Guidance explains that `requirements/` preserve business intent, `specs/` describe current behavior, and `spdd/prompt/` describes the implementation contract for AI builders.

### Review and Archive

- [x] Full SPDD changes include a `/spdd-code-review` step or an explicit reason it was skipped.
- [x] Review reports have a clear lifecycle: active, resolved, then deleted or archived (`scripts/archive-waiver-entries.sh`).
- [x] `spdd/archive/` is introduced only with clear rules for what can move there.
- [x] Active specs and active prompts remain outside archive.

### Hooks and Guardrails

- [x] Commit trailers or equivalent metadata can identify the related prompt and whether behavior changed (`SPDD-Prompt:`, `Behavior-Changed:` trailers).
- [x] Deterministic hooks validate paths and required artifact categories (`precommit-spdd-gate.sh`, `commitmsg-spdd-instruction-gate.sh`).
- [x] Advisory deterministic semantic checks can report likely SPDD drift without blocking commits (`advisory-spdd-lint.sh` regex heuristics + `advisory-spdd-lint-ast.mjs` tree-sitter AST diff).
- [x] Each advisory check records its detection technique (regex / AST) and known limitations in-source so the guardrail itself remains reviewable.
- [ ] **(Phase 5b — deferred)** When LLM/SLM-backed advisory checks are added, false-positive tracking is wired up at `spdd/review/advisory-fp-log.md` and a documented promotion criterion gates any move to blocking. Tracked against Phase 5b; explicitly out of scope for this story's close-out.

### Guideline Hygiene

- [x] Any changed agent guidance removes or consolidates obsolete text where possible.
- [x] Path-specific instruction files do not duplicate the global SPDD flow.
- [x] A guideline audit checklist exists at `docs/spdd-guideline-audit-checklist.md` for future SPDD process changes.

## Scope Out

- Fully automated semantic proof that code and REASONS Canvas are equivalent.
- Blocking LLM-based commit hooks on the first iteration.
- Phase 5b LLM/SLM-backed advisory checks themselves — deferred to a follow-up cycle once the deterministic baseline is well-understood. Story 28 closes once the audit checklist (Phase 6) lands; LLM/SLM work tracks separately.
- Archiving all historical requirements or specs.
- Replacing `specs/` with `spdd/prompt/` as the behavior source of truth.
- Moving active prompts into archive just to reduce directory size.

## SPDD Gate

This story should use full SPDD before implementation because it changes contributor workflow, commit governance, and AI agent behavior:

1. Run `/spdd-analysis` against this requirement and the current SPDD docs/hooks.
2. Create a REASONS Canvas in `spdd/prompt/` before modifying hooks or always-on instructions.
3. Prefer deterministic shell checks for hard blocking behavior.
4. Use any future LLM-backed checks as advisory until measured false-positive rates meet the Phase 5b promotion criterion.
5. Run `/spdd-code-review` with a separate reviewer agent before merge.

## Notes for Concurrent Agents

This requirement intentionally starts as a single new file so other running agents see a predictable unstaged change. Follow-up implementation may update generated backlog dashboards, hooks, SPDD docs, and agent instructions in a separate SPDD cycle.
