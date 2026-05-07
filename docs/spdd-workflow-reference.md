# SPDD Workflow Reference

This document covers naming conventions, file lifecycle, git conventions, and the review workflow for SPDD artifacts.

## File Naming Convention

### Analysis Files

```
spdd/analysis/{ID}-{TIMESTAMP}-[Analysis]-{description}.md
```

- `GGQPA-XXX-202605021200-[Analysis]-ticket-expiry-automation.md`
- `GH-42-202605031400-[Analysis]-sync-resume-disconnect.md`

### REASONS Canvas Files

```
spdd/prompt/{ID}-{TIMESTAMP}-[{ACTION}]-{description}.md
```

- `GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md`
- `GH-42-202605031430-[Fix]-sync-resume-after-disconnect.md`
- `baseline-{subsystem}.md` (for pre-existing subsystem baselines)

### Review Files

```
spdd/review/{ID}-{TIMESTAMP}-[Review]-{description}.md
```

### User Stories

```
requirements/[User-story-{N}]{kebab-case-title}.md
```

### Conventions

- **ID**: GitHub issue number (e.g., `GH-42`) or `GGQPA-XXX` if no issue
- **TIMESTAMP**: `YYYYMMDDHHmm` format
- **ACTION**: `[Feat]`, `[Fix]`, `[Refactor]`, `[Test]`, `[Docs]`

## File Lifecycle

```mermaid
flowchart TD
    REQ["requirements/*.md"] -->|/spdd-analysis| ANA["spdd/analysis/*.md"]
    ANA -->|/spdd-reasons-canvas| CANVAS["spdd/prompt/*.md"]
    CANVAS -->|/spdd-generate| CODE["Source code"]
    CODE -->|/spdd-code-review| REVIEW["spdd/review/*.md"]
    CODE -->|refactoring| CODE
    CODE -->|/spdd-sync| CANVAS
    CANVAS -->|requirement change| CANVAS
    CANVAS -->|/spdd-prompt-update| CANVAS
    CANVAS -->|/spdd-generate| CODE

    style CANVAS fill:#f9f,stroke:#333,stroke-width:2px
    style CODE fill:#bbf,stroke:#333,stroke-width:2px
```

### Retention Rules

| Artifact             | Retention     | Notes                                                   |
| -------------------- | ------------- | ------------------------------------------------------- |
| `spdd/prompt/*.md`   | **Permanent** | Evolves with code — the primary SPDD artifact           |
| `spdd/analysis/*.md` | **Permanent** | Strategic context for future reference                  |
| `spdd/review/*.md`   | **Ephemeral** | Delete after findings addressed and code merged         |
| `requirements/*.md`  | **Permanent** | Business-level stories for traceability                 |
| `spdd/template/*.md` | **Permanent** | Reusable norms/safeguards; update as conventions evolve |

## Git Commit Conventions

### Commit Template (Recommended)

Configure the repository commit template locally:

```bash
pnpm setup:git-commit-template
```

Notes:

- `prepare-commit-msg` appends SPDD trailer lines when missing.
- `commit-msg` gate validates trailer correctness (`SPDD`, `Instructions-Read`, `SPDD-Reason` when lightweight).
- When a work session finishes with repository changes, commit and push the completed work before handing off unless the user explicitly asks to leave it local. Keep commits atomic and include the required SPDD artifact or lightweight waiver so hooks can validate the change.

```bash
# Analysis phase
docs(spdd): analyze ticket-expiry-automation feature

# Canvas creation
docs(spdd): create REASONS canvas for ticket-expiry-automation

# Code generation (prompt + code together — co-commit rule)
feat(tickets): implement ticket expiry automation

  SPDD: spdd/prompt/GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md

# Prompt update (requirement change → prompt → code)
feat(tickets): add configurable expiry duration

  SPDD: updated GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md

# Code refactoring + sync back to prompt
refactor(tickets): extract expiry check into service

  SPDD: synced to GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md
```

## Review Workflow

### When to Review Prompts vs. Code

```mermaid
flowchart LR
    subgraph "Prompt Review (Design)"
        A["REASONS Canvas created"] --> B["Business intent aligned?"]
        B --> C["Entities accurate?"]
        C --> D["Safeguards complete?"]
        D --> E["Approve → generate code"]
    end

    subgraph "Code Review (Implementation)"
        F["Code generated"] --> G["/spdd-code-review"]
        G --> H{"Findings?"}
        H -->|Logic issue| I["/spdd-prompt-update → /spdd-generate"]
        H -->|Style issue| J["Refactor → /spdd-sync"]
        H -->|None| K["Merge"]
    end

    E --> F
```

### Canvas Review Checklist (Abstraction First)

- [ ] Requirements capture core intent, not feature list
- [ ] Entities reflect real domain (verify with Mermaid diagram)
- [ ] Approach is sound and addresses core problem
- [ ] Structure fits existing module hierarchy
- [ ] Operations are atomic, testable, ordered by dependency
- [ ] Norms encode project standards (reference templates, not generic practices)
- [ ] Safeguards define what NOT to do (negative space)

### Canvas Review Checklist (Alignment)

- [ ] Business value clear and stated for specific audience
- [ ] Domain terms consistent with UI Terminology table
- [ ] Acceptance criteria testable with concrete examples
- [ ] Out-of-scope explicitly stated
- [ ] Upstream dependencies identified
- [ ] Legacy constraints acknowledged

### Post-Generation Review Checklist (Iterative)

- [ ] Prompt and code consistent — no drift
- [ ] Module boundaries respected
- [ ] No magic numbers, long functions, or code smells
- [ ] Imports correct and minimal
- [ ] No hallucinated APIs or invented dependencies
- [ ] Tests added or updated
- [ ] Verification checklist passed (fmt, clippy, test)
