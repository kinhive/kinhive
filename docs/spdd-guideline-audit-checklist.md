# SPDD Guideline Audit Checklist

> **Purpose**: keep agent-facing guidelines (always-on instructions, SPDD docs, hook scripts) coherent and bounded. Forces every change to SPDD process to either replace, consolidate, or justify itself before landing.
>
> **When to run**: any time a PR adds, modifies, or removes guidance in any of the files listed under [Scope](#scope). Also run a periodic audit (target cadence: once per quarter, or whenever the touched files grow by ≥ 20% since the last audit).
>
> **Authority**: this checklist is the canonical Phase 6 deliverable for [User Story 28](../requirements/%5BUser-story-28%5Dspdd-ai-first-workflow-guardrails.md). Section 1 of [`docs/spdd-workflow-reference.md`](./spdd-workflow-reference.md) summarises the rules; this file is the executable form.

---

## Scope

The audit applies to every file that ships always-on guidance to coding agents or governs the SPDD workflow:

- `docs/spdd-workflow-reference.md` — canonical SPDD flow
- `docs/spdd-migration.md` — historical migration record
- `docs/spdd-guideline-audit-checklist.md` — this file
- `.github/copilot-instructions.md` — repo-wide always-on instructions
- `.github/instructions/*.instructions.md` — path-scoped instructions
- `scripts/hooks/precommit-spdd-gate.sh`
- `scripts/hooks/commitmsg-spdd-instruction-gate.sh`
- `scripts/hooks/advisory-spdd-lint.sh`
- `scripts/hooks/advisory-spdd-lint-ast.mjs`
- `scripts/hooks/prepare-commit-msg-spdd-template.sh`
- `spdd/template/*.md` — reusable canvas norms and safeguards

If a change touches none of these, this checklist does not apply.

---

## When to use which gate

```mermaid
flowchart TD
    START["Change touches a guideline file?"] --> SCOPE{"In Scope list?"}
    SCOPE -->|No| SKIP["Skip checklist"]
    SCOPE -->|Yes| KIND{"Kind of change?"}
    KIND -->|Add new instruction| ADD["Run §1 — Adding"]
    KIND -->|Modify existing| MOD["Run §2 — Modifying"]
    KIND -->|Remove instruction| REM["Run §3 — Removing"]
    KIND -->|Periodic audit| AUDIT["Run §4 — Periodic Audit"]
    ADD --> RECORD["Record outcome in PR description"]
    MOD --> RECORD
    REM --> RECORD
    AUDIT --> RECORD
```

---

## §1 — Adding a new always-on instruction

Run this before adding any rule that fires on every commit, every agent turn, or every SPDD operation.

- [ ] **Canonical home identified.** Pin the topic to exactly one file. Examples:
  - SPDD flow rules → `docs/spdd-workflow-reference.md`
  - Repo-wide build/test conventions → `.github/copilot-instructions.md`
  - Path-scoped style/test rules → `.github/instructions/<scope>.instructions.md`
  - Hook enforcement → the relevant hook script under `scripts/hooks/`
- [ ] **Replace or consolidate first.** Search for existing guidance covering the same topic (`grep -ri "<keyword>" docs/ .github/ scripts/hooks/`). If anything matches, prefer rewriting in place over adding a new section. Append only when none exists.
- [ ] **Replacement / additivity statement included.** The PR description (or commit body) explicitly states one of:
  - **Replaces** `<file>:<section>` because `<reason>`
  - **Consolidates** `<file>:<section1>` + `<file>:<section2>` into `<new location>`
  - **Additive** because `<reason no existing instruction can carry it>`
- [ ] **No cross-file duplication.** If a path-specific instruction file (e.g. `.github/instructions/web.instructions.md`) needs the rule, it links to the canonical home rather than restating it. Path-specific files describe _path-specific_ details only.
- [ ] **Enforceable or advisory, declared.** Each new rule is annotated as one of:
  - **Blocking** (a hook fails the commit) — only acceptable for deterministic checks
  - **Advisory** (warning printed, commit allowed) — required for any LLM/SLM-backed check
  - **Documented expectation** (no automation) — acceptable; PR explains why no hook is needed
- [ ] **Cost vs. benefit captured.** One sentence in the PR description naming the failure mode the rule prevents and the rough cost (e.g. "+2 lines of always-on context per turn", "+200ms on each commit"). If the cost is unclear, the rule is not ready.
- [ ] **No size regression on the entry-point doc.** `.github/copilot-instructions.md` line count after this change is ≤ its line count before, _unless_ the PR description explains the growth and lists what was consolidated to offset it.

---

## §2 — Modifying an existing instruction

- [ ] **Diff is minimal.** Edit the smallest span that carries the change. Avoid drive-by rewording.
- [ ] **Cross-file consistency preserved.** If the canonical home changes, any link or summary in path-specific files still resolves to a coherent rule. Run `grep -r "<old phrase>" .github/ docs/ scripts/hooks/` and update or delete stale references.
- [ ] **Hook scripts and prose stay in sync.** If `precommit-spdd-gate.sh`, `commitmsg-spdd-instruction-gate.sh`, or the advisory lints change, the matching prose in `docs/spdd-workflow-reference.md` and `.github/copilot-instructions.md` is updated in the same commit.
- [ ] **Detection technique still recorded.** For advisory checks, the in-source comment naming the technique (regex / AST / future LLM) and known limitations remains accurate.
- [ ] **Backwards-compatibility considered.** If commit-message trailers, hook exit codes, or path patterns change, the PR description states whether existing in-flight branches still pass.

---

## §3 — Removing an instruction

- [ ] **Replacement or obsolescence stated.** PR description names either the rule that replaces this one or the reason this rule is no longer needed (feature removed, redundant with another rule, etc.).
- [ ] **Dangling references cleaned up.** `grep -r "<removed marker>" docs/ .github/ scripts/hooks/ requirements/ spdd/` returns no live references. Historical mentions in `requirements/` are acceptable; live cross-links are not.
- [ ] **Tests / hooks updated.** If the removed rule had hook coverage, the corresponding hook branch is deleted (not just commented out). Dead branches are not allowed.
- [ ] **Supersession recorded.** The story or change that removes the rule records the supersession (and the [Audit Log](#audit-log) does, when an audit finds it). A `Done` story's requirements file is not edited: it is the record of its time.

---

## §4 — Periodic audit

Run end-to-end at least once per quarter and whenever the in-scope files grow by ≥ 20% since the last audit. Steps:

1. **Inventory.** List the in-scope files with line counts:
   ```sh
   wc -l docs/spdd-workflow-reference.md docs/spdd-migration.md \
         .github/copilot-instructions.md .github/instructions/*.instructions.md \
         scripts/hooks/*.sh scripts/hooks/*.mjs spdd/template/*.md
   ```
2. **Duplicate scan.** For each section heading in `.github/copilot-instructions.md`, confirm the same topic does not have a competing canonical section in another file. If it does, decide one and remove the other.
3. **Stale-rule scan.** For each instruction:
   - [ ] Does it still match current code/process? (cross-check by sampling 3 recent PRs)
   - [ ] Did the rule fire (block or warn) at least once in the last quarter, or does it describe an evergreen expectation? Rules that have neither blocked nor warned in a year and are not evergreen are candidates for removal.
   - [ ] Is its scope still narrow? Rules that have grown into "and also..." lists are candidates for splitting.
4. **Hook drift scan.** Re-read each hook script alongside its prose summary. Mismatch → fix the prose, not the script (unless the script is wrong, in which case fix the script and run the matching tests).
5. **Advisory check health (Phase 5 baseline).** Confirm `advisory-spdd-lint.sh` and `advisory-spdd-lint-ast.mjs` still document their detection technique and limitations in-source. If a check has been silently disabled, remove it; if a check has produced repeated false positives, log them per Phase 5b and consider tightening or retiring the check.
6. **Record outcome.** Add a dated entry to the [Audit Log](#audit-log) below with:
   - Files inventoried (and their line counts)
   - Rules removed, consolidated, or split
   - Open follow-ups (with owner and due date)

---

## §5 — When promoting an advisory check to blocking

This section bridges Phase 5 (deterministic baseline, shipped) and Phase 5b (LLM/SLM advisory layer, deferred). It applies to any advisory check — deterministic or LLM-backed — being considered for promotion.

- [ ] **False-positive rate measured.** A documented FP rate exists for the check, drawn from at least one of:
  - For deterministic checks: `scripts/advisory-fire-rate.sh <rev-range>` over the measurement window — fires recorded as `Advisory-Fire:` trailers by the `commit-msg` gate, judged-spurious ones answered by `Behavior-Changed: no`.
  - For LLM/SLM checks: entries in `spdd/review/advisory-fp-log.md` covering the measurement window.
- [ ] **Promotion criterion met.** The check satisfies the documented bar (e.g. < X% FP rate over N commits, or zero FPs over M consecutive triggers). The bar itself is recorded in the check's source comment.
- [ ] **Reversal path documented.** The PR notes how the check would be demoted back to advisory if blocking causes regressions in the first month.
- [ ] **Hook output unchanged on the happy path.** Promoting a check must not introduce new blocking output for commits that previously passed cleanly.

---

## Audit Log

> Append a new dated section per audit. Keep entries terse — link to PRs for detail.

### 2026-05-22 — Phase 6 close-out

- **Trigger**: Story 28 close-out.
- **Files inventoried**: `docs/spdd-workflow-reference.md` (262 lines), `docs/spdd-migration.md` (1040 lines), `.github/copilot-instructions.md` (152 lines), `scripts/hooks/{precommit-spdd-gate,commitmsg-spdd-instruction-gate,advisory-spdd-lint,prepare-commit-msg-spdd-template}.sh`, `scripts/hooks/advisory-spdd-lint-ast.mjs`, `spdd/template/{backend-norms,frontend-norms,global-safeguards,review-report}.md`.
- **Outcome**: Checklist created. No rule removals or consolidations in this audit — this entry establishes the baseline.
- **Open follow-ups**:
  - Phase 5b (LLM/SLM advisory layer) remains deferred. When it lands, §5 applies.
  - Next periodic audit due: 2026-08-22 or earlier if the inventoried files grow by ≥ 20%.

<!--
### YYYY-MM-DD — <short title>
- **Trigger**: <PR / periodic / growth threshold>
- **Files inventoried**: …
- **Outcome**: …
- **Open follow-ups**: …
-->
