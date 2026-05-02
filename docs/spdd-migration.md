# SPDD Migration Plan — kinhive

> Structured Prompt-Driven Development adoption plan.
> Source: [martinfowler.com/articles/structured-prompt-driven](https://martinfowler.com/articles/structured-prompt-driven/)
> Tool: [openspdd](https://github.com/gszhangwei/open-spdd) (v0.4.13+)

## Context

### What Is SPDD

SPDD treats **prompts as first-class delivery artifacts** — version-controlled, reviewed, reusable, and kept in sync with the code. Its core structure is the **REASONS Canvas** — a 7-dimension specification that guides AI from intent through execution through governance:

| Layer                   | Dimension            | Purpose                                                   |
| ----------------------- | -------------------- | --------------------------------------------------------- |
| Strategic (Why/What)    | **R** — Requirements | Core problem, business goals, scope                       |
| Strategic (Why/What)    | **E** — Entities     | Domain model, relationships (Mermaid class diagrams)      |
| Strategic (Why/What)    | **A** — Approach     | Solution strategy, trade-offs, design decisions           |
| Implementation (How)    | **S** — Structure    | Architecture, inheritance, dependencies, layers           |
| Implementation (How)    | **O** — Operations   | Concrete tasks down to method signatures, in order        |
| Governance (Boundaries) | **N** — Norms        | Coding standards, patterns, naming conventions            |
| Governance (Boundaries) | **S** — Safeguards   | Constraints: what NOT to do, performance limits, security |

### Core Principle

> "When reality diverges, fix the prompt first — then update the code."

Two exception paths:

- **Logic corrections** (behavior changes) → `/spdd-prompt-update` then `/spdd-generate`
- **Refactoring** (no behavior change) → refactor code, then `/spdd-sync` back to prompt

### Why Adopt for This Project

This project has clear characteristics that match SPDD's sweet spot (★★★★★):

- **Complex business logic**: P2P sync, reconciliation, ticket-based access, Cedar policy
- **Dual-stack monorepo**: Rust backend + Ripple/TSRX frontend — AI often conflates conventions
- **Strict module boundaries**: sync/, fs/, reconciler, mirror_state — explicit negative-space constraints prevent AI from blurring them
- **Long-term maintainability**: Architecture decisions (Iroh, axum, reactive UI) need durable documentation
- **Existing instruction files**: Already invested in copilot-instructions.md / .instructions.md — SPDD adds feature-level granularity on top

### What Already Exists (Assets to Preserve)

| Asset                       | Path                                            | SPDD Role                                                         |
| --------------------------- | ----------------------------------------------- | ----------------------------------------------------------------- |
| Project-level instructions  | `.github/copilot-instructions.md`               | Maps to global **Norms + Safeguards**                             |
| Backend instructions        | `.github/instructions/backend.instructions.md`  | Maps to backend **Norms + Structure**                             |
| Web instructions            | `.github/instructions/web.instructions.md`      | Maps to frontend **Norms + Structure**                            |
| Services layer instructions | `.github/instructions/services.instructions.md` | Maps to handler↔service **Structure**                             |
| Formatting instructions     | `.github/instructions/agent-formatting.md`      | Maps to **Norms**                                                 |
| Patterns inventory          | `.github/patterns-inventory.md`                 | Maps to **Norms** (patterns catalog)                              |
| Todo workflow               | `todos/README.md` + files                       | Coexists — SPDD for feature specs, todos for in-flight checklists |
| Architecture docs           | `docs/01-08*.md`                                | Maps to **Requirements + Approach** context                       |
| Backend README              | `packages/backend/README.md`                    | Maps to **Structure + Entities**                                  |
| Superpowers skills          | Various SKILL.md files                          | Coexists — brainstorming/planning skills complement SPDD          |

---

## Phase 0: Tooling & Directory Structure

### 0.1 Install openspdd CLI

```bash
# In devcontainer (Debian, Go available via rust toolchain's proximity)
# Option A: Go install (if go is on PATH)
go install github.com/gszhangwei/open-spdd/cmd/openspdd@latest

# Option B: Download binary from GitHub Releases
curl -L https://github.com/gszhangwei/open-spdd/releases/latest/download/openspdd_linux_amd64.tar.gz | tar xz
sudo mv openspdd /usr/local/bin/
```

Verify: `openspdd -v` should print version ≥ 0.4.13.

### 0.2 Initialize for GitHub Copilot

```bash
cd /workspaces/kinhive
openspdd --tool github-copilot init
```

This auto-detects the `.github/copilot-instructions.md` and creates:

```
.github/
├── copilot-instructions.md        # Existing — openspdd appends SPDD markers
└── copilot-prompts/               # NEW — SPDD command prompt files
    ├── spdd-analysis.prompt.md
    ├── spdd-reasons-canvas.prompt.md
    ├── spdd-generate.prompt.md
    ├── spdd-prompt-update.prompt.md
    └── spdd-sync.prompt.md
```

**Important**: openspdd uses marker comments (`<!-- SPDD:BEGIN -->` / `<!-- SPDD:END -->`) when merging into copilot-instructions.md. Review the merge to ensure existing content is preserved.

### 0.3 Generate optional commands

```bash
openspdd generate spdd-story
openspdd generate spdd-code-review
```

These add:

```
.github/copilot-prompts/
├── spdd-story.prompt.md           # Story decomposition (INVEST)
└── spdd-code-review.prompt.md     # Code review against REASONS Canvas
```

### 0.4 Create SPDD artifact directories

```bash
mkdir -p spdd/analysis spdd/prompt spdd/review requirements
```

Final directory structure:

```
kinhive/
├── requirements/          # NEW — User stories (from /spdd-story)
├── spdd/
│   ├── analysis/          # NEW — Strategic analysis docs (from /spdd-analysis)
│   ├── prompt/            # NEW — REASONS Canvas prompts (from /spdd-reasons-canvas)
│   └── review/            # NEW — Code review reports (from /spdd-code-review)
├── .github/
│   ├── copilot-instructions.md   # EXISTING — augmented with SPDD markers
│   ├── copilot-prompts/          # NEW — SPDD command templates
│   └── instructions/             # EXISTING — preserved as-is
├── todos/                 # EXISTING — in-flight checklists (coexists)
└── docs/                  # EXISTING — architecture docs (coexists)
```

### 0.5 Update .gitignore

No changes needed — SPDD artifacts (`spdd/`, `requirements/`, `.github/copilot-prompts/`) should be committed. They are first-class delivery artifacts.

### 0.6 Checkpoint

- [ ] `openspdd -v` works
- [ ] `.github/copilot-prompts/` contains 5 core + 2 optional `.prompt.md` files
- [ ] `copilot-instructions.md` still contains all existing content (no regressions)
- [ ] `spdd/analysis/`, `spdd/prompt/`, `spdd/review/`, `requirements/` directories exist
- [ ] All new files committed with message: `chore: initialize SPDD tooling and directories`

---

## Phase 1: Adapt Command Templates for This Project

The vanilla openspdd templates are heavily Java/Spring-oriented (annotations like `@Service`, `@RestController`, `@Transactional`, Spring DI, etc.). This project is a **Rust + Ripple/TSRX monorepo**. The templates need adaptation.

### 1.1 Understand the Template Structure

Each `.prompt.md` file in `.github/copilot-prompts/` contains the full command definition (the same content as the raw templates from the openspdd repo). The key sections to customize per command:

| Command               | What to Adapt                                                                                                                                                                                                                                     |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `spdd-analysis`       | Project fingerprint step (reads `Cargo.toml` + `package.json`, not `pom.xml`); schema exploration (SQLite migrations, not JPA entities)                                                                                                           |
| `spdd-reasons-canvas` | Entity diagram style (Rust structs/traits, not Java classes); Structure section (Rust module hierarchy, not Spring layers); Operations format (Rust function signatures, not Java methods with annotations); Norms (cargo clippy, not checkstyle) |
| `spdd-generate`       | Package structure → Rust module paths; annotations → derive macros; imports → `use` statements; transaction → SQLite connection management                                                                                                        |
| `spdd-prompt-update`  | No code block rule still applies; natural language describes Rust types                                                                                                                                                                           |
| `spdd-sync`           | Same general flow — compare code against canvas                                                                                                                                                                                                   |
| `spdd-story`          | Minimal adaptation needed — stories are business language                                                                                                                                                                                         |
| `spdd-code-review`    | Review dimensions remain, but code inventory uses Rust/TS terminology                                                                                                                                                                             |

### 1.2 Customize `spdd-analysis.prompt.md`

Edit the "Project fingerprint" step (Step 2a) to:

```markdown
a. Project fingerprint (lightweight bootstrap — always do first):
◦ Read `Cargo.toml` (root) and `packages/backend/Cargo.toml` to detect Rust dependencies and features
◦ Read `package.json` (root) and `packages/web/package.json` to detect frontend stack
◦ List the top-level directory structure and `packages/backend/src/` + `packages/web/src/` module layouts
◦ Read `.github/copilot-instructions.md` for project conventions and module boundaries
◦ Read `packages/backend/README.md` for backend architecture and API surface
◦ This step should touch 4-5 files maximum
```

Edit "Targeted schema exploration" (Step 2c) to:

```markdown
c. Targeted schema exploration (scoped by concepts):
◦ Search for SQLite migration files or schema definitions (this project uses inline SQLite via rusqlite)
◦ Search `mirror_state.rs`, `ticket_store.rs`, `entitlement_store.rs` for table definitions
◦ Read matched persistence modules to understand existing data model
◦ For frontend state, search for `track<T>` reactive state definitions
```

### 1.3 Customize `spdd-reasons-canvas.prompt.md`

**E — Entities section**: Replace Java class diagram guidance with:

````markdown
### E - Entities

Objective: Build clear domain model using Rust structs/enums and TypeScript types

Output Format:

```mermaid
classDiagram
direction TB

class StructName {
    +field_name: FieldType
    +method_name() ReturnType
}

class EnumName {
    <<enumeration>>
    Variant1
    Variant2(InnerType)
}

StructName "1" -- "*" RelatedStruct : relationship
```
````

Construction Guidance:
◦ Use Rust naming conventions: snake_case fields, PascalCase types
◦ For backend: model with structs, enums, and trait interfaces
◦ For frontend: model with TypeScript interfaces and reactive state shapes
◦ Include both backend and frontend entities when feature spans the stack
◦ Mark persistence types vs. API types vs. domain types

````

**S — Structure section**: Replace Spring layers with project's actual architecture:

```markdown
### S - Structure
Objective: Define where changes fit in the existing module hierarchy

Output Format:
## Structure

### Backend Module Boundaries
1. `src/sync/` — Read-only mirror sync lifecycle and progress
2. `src/fs/` — Filesystem watching and operations
3. `src/reconciler.rs` — Sort-merge reconciliation engine
4. `src/mirror_state.rs` — SQLite persistence for mirror entries
5. `src/handlers/` — HTTP-only: parse request → call service → build response
6. `src/services/` — Business logic: validation, orchestration, domain rules

### Frontend Architecture
1. Components (`src/client/components/`) — Ripple .tsrx reactive components
2. API layer (`src/client/api.mts`) — tRPC/fetch client
3. Server proxy (`src/server.mts`) — Express /api forwarding

### Dependencies
1. [ComponentA] depends on [ComponentB]

### Trait/Interface Relationships
1. [Trait] defines [capability]
2. [Struct] implements [Trait]

Construction Guidance:
  ◦ Respect existing module boundaries (sync, fs, reconciler, mirror_state)
  ◦ Services never depend on HTTP types (axum extractors, Json<T>)
  ◦ Handlers are thin adapters — parse → call service → map Result to response
  ◦ Frontend components use reactive &[] destructuring, not .value
````

**O — Operations section**: Replace Java method format with Rust/TS:

```markdown
### O - Operations

### Create/Update [Module] - [component_name]

1. Responsibility: [Clear responsibility description]
2. Location: `packages/backend/src/[path].rs` or `packages/web/src/[path].mts`
3. Public interface:
   - `pub async fn function_name(param: Type) -> Result<ReturnType, AppError>`
     - Logic:
       - [Step-by-step implementation]
       - [Error handling: use ? operator, return AppError variants]
4. Derive macros / traits: [Debug, Clone, Serialize, Deserialize, etc.]
5. Constraints: [Validation rules, invariants]

Construction Guidance:
◦ Rust functions use `async fn` with `Result<T, AppError>` returns
◦ Frontend functions use TypeScript async/await
◦ Use ? operator for error propagation, not try/catch in Rust
◦ Group operations by module boundary
```

**N — Norms section**: Replace Java norms with project-specific:

```markdown
### N - Norms

## Norms

1. Rust conventions:
   - `cargo fmt` formatting (enforced, no manual overrides)
   - `cargo clippy -- -D warnings` (zero warnings policy)
   - Constructor injection via function parameters, not global state
   - Error types: domain-specific enums implementing `thiserror::Error`
   - Async: `tokio` runtime, `async fn` with `.await`
2. Frontend conventions:
   - `.tsrx` extension for components, `.mts` for TypeScript
   - Reactive state: `let &[x] = track<T>(value)` (lazy destructuring)
   - Props: `export component Foo(&{ a, b }: { a: T; b: U })`
   - Double quotes for strings, tabs for indentation
   - camelCase events: `onClick`, `onChange`
3. API conventions:
   - Handlers parse request → call service → map Result to HTTP response
   - Services return `Result<T, AppError>`, never HTTP types
   - OpenAPI spec served at `/api/openapi.json`
4. Testing:
   - Backend: integration tests with real FS (TempDir), not mocks
   - Frontend: vitest
   - E2E: Playwright (no webServer block, test orchestration in spec file)
5. Documentation:
   - Mermaid diagrams for architecture/flow changes
   - Update README and docs/ when APIs or behavior change
```

**S — Safeguards section**: Add project-specific constraints:

```markdown
### S - Safeguards

## Safeguards

1. Module boundaries: Do NOT put sync logic in fs/, filesystem logic in sync/, or persistence logic in reconciler
2. Handler purity: Handlers must NOT contain business logic — only request parsing and response mapping
3. Service isolation: Services must NOT import axum types (extractors, Json, StatusCode)
4. Port isolation: Dev ports (3000, 46815) must NOT appear in test code; test ports (3001, 46816) must NOT appear in dev code
5. Package manager: Use pnpm ONLY — do NOT use npm or yarn
6. File extensions: Frontend .mts (not .ts), components .tsrx (not .tsx/.ripple)
7. Reactive patterns: Do NOT use .value at component call sites; use &[] destructuring
8. E2E isolation: Do NOT add Playwright webServer config; test orchestration stays in spec file
9. Security: Follow OWASP Top 10; sanitize all user inputs at system boundaries
10. Backward compatibility: Preserve existing API endpoint behavior unless intentionally changing
```

### 1.4 Customize `spdd-generate.prompt.md`

Edit Step 3 (Analyze project context) to:

```markdown
3. Analyze project context

Before generating code:
◦ Determine if changes are backend (Rust), frontend (TSRX/MTS), or both
◦ For Rust: identify existing module structure in `packages/backend/src/`
◦ For frontend: identify component tree in `packages/web/src/client/`
◦ Locate existing similar patterns for reference (check patterns-inventory.md)
◦ Read `.github/instructions/backend.instructions.md` or `web.instructions.md` as appropriate
◦ Check for existing base types, error enums, and shared utilities to reuse

IMPORTANT: Generated code MUST align with existing project conventions.
◦ Rust: run `cargo clippy` and `cargo fmt --check` after generation
◦ Frontend: run `pnpm exec prettier --check` and `pnpm exec eslint` after generation
```

Edit Step 6 (Batch validation) to:

```markdown
6. Batch validation after generation

a. Compilation check:
◦ Rust: `cargo check --manifest-path packages/backend/Cargo.toml`
◦ Frontend: `pnpm exec tsc --noEmit` (if applicable)
◦ Fix any type mismatches or missing imports

b. Lint check:
◦ Rust: `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings`
◦ Frontend: `pnpm exec eslint packages/web/src/`

c. Format check:
◦ Rust: `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`
◦ Frontend: `pnpm exec prettier --check packages/web/src/`

d. Test check:
◦ Rust: `cargo test --manifest-path packages/backend/Cargo.toml`
◦ Frontend: `pnpm test:frontend`
```

### 1.5 Checkpoint

- [ ] All 7 `.prompt.md` files customized for Rust/TSRX stack
- [ ] Java/Spring-specific references removed from all templates
- [ ] Project-specific module boundaries, naming conventions, and tool commands injected
- [ ] Templates committed with message: `chore: customize SPDD templates for Rust/TSRX monorepo`

---

## Phase 2: Extract Reusable Norms & Safeguards Templates

SPDD encourages reusable "Common standards" that apply across features. Extract these from existing instruction files into SPDD-formatted templates.

### 2.1 Create Backend Norms Template

Create `spdd/template/backend-norms.md`:

```markdown
# Backend Norms (Rust / axum / Iroh)

## Coding Standards

- Zero clippy warnings: `cargo clippy -- -D warnings`
- Formatting: `cargo fmt --all` (enforced by CI)
- Error handling: `thiserror` for domain errors, `anyhow` for infrastructure; propagate with `?`
- Async: All I/O-bound operations use `async fn` with tokio runtime
- Serialization: `serde` with `#[derive(Serialize, Deserialize)]`
- Naming: snake_case for functions/variables, PascalCase for types, SCREAMING_SNAKE for constants

## Architecture Norms

- Handlers: thin HTTP adapters (parse → service call → response mapping)
- Services: business logic only, no HTTP types (`axum::extract::*`, `Json<T>`, status codes)
- Domain errors: services return `Result<T, AppError>` — handlers convert to HTTP
- Persistence: SQLite via rusqlite, migrations inline in store modules
- One service per domain: share_service, ticket_service, join_service, peer_service, entitlement_service

## Testing Norms

- Integration tests with real FS (`TempDir`) over mocked flows
- Tests in `packages/backend/tests/` for cross-module behavior
- Timing-resilient: avoid brittle sleeps, handle peer uncertainty
- Verification checklist: `cargo fmt --check` → `cargo clippy -D warnings` → `cargo test`
```

### 2.2 Create Frontend Norms Template

Create `spdd/template/frontend-norms.md`:

```markdown
# Frontend Norms (Ripple / TSRX / Express)

## Coding Standards

- File extensions: `.tsrx` for components, `.mts` for TypeScript, `.css` for styles
- Formatting: Prettier (tabs, double quotes) — `pnpm exec prettier --write`
- Linting: ESLint with typescript-eslint + @tsrx/eslint-plugin
- Strings: double quotes (not single)
- Indentation: tabs (not spaces)

## Reactivity Conventions

- State: `let &[x] = track<T>(value)` — lazy destructuring, read/write `x` directly
- Props: `export component Foo(&{ a, b }: { a: T; b: U })` — lazy destructuring
- Hooks: return tracked objects with getter accessors, consumer uses `const &{ x } = useHook()`
- Events: React-style camelCase — `onClick`, `onChange`, `onInput`
- Text: double-quoted string literals — `"Hello"` (not `{'Hello'}`)

## Compiler Pitfalls (MUST respect)

- Text on own line is dropped — always inline with parent tag or use expression
- Mixed text+expression fails — use template literals: `{\`text${expr}\`}`
- Vite plugin: `import { ripple } from "@ripple-ts/vite-plugin"` (named, NOT default)
- Import extensions: `.tsrx` files use `.mts` extension in import paths

## Architecture

- Proxy: `src/server.mts` forwards /api requests to backend
- Port isolation: dev=3000/46815, test=3001/46816 — NEVER mix

## UI Terminology

- Share → Shared Folder / Folder (tab: "Folders")
- Ticket → Link / Invite Link (tab: "Links")
- Peers → People (tab: "People")
- Node Health → Device Status
```

### 2.3 Create Global Safeguards Template

Create `spdd/template/global-safeguards.md`:

```markdown
# Global Safeguards

## Module Boundary Constraints

- Do NOT put sync lifecycle logic outside `src/sync/`
- Do NOT put filesystem logic outside `src/fs/`
- Do NOT put reconciliation logic outside `src/reconciler.rs`
- Do NOT put SQLite persistence outside dedicated store modules
- Do NOT blur handler↔service boundary (handlers = HTTP, services = business)

## Tooling Constraints

- Do NOT use npm or yarn — pnpm only
- Do NOT add Playwright `webServer` config
- Do NOT mix dev and test ports in any file
- Do NOT wait for `pnpm dev:*` commands to terminate (long-running servers)

## Code Quality Constraints

- Do NOT commit code with clippy warnings
- Do NOT commit code that fails `cargo fmt --check`
- Do NOT commit frontend code that fails prettier/eslint checks
- Do NOT skip tests — all verification checklists must pass

## Security Constraints

- OWASP Top 10 compliance
- Sanitize all user inputs at system boundaries
- Do NOT expose internal error details in API responses
- Do NOT log sensitive data (keys, tokens, credentials)

## Compatibility Constraints

- Preserve existing API endpoint behavior unless intentionally changing
- Preserve E2E test assumptions (port isolation, orchestration in spec file)
- Backward-compatible data migrations only
```

### 2.4 Checkpoint

- [ ] `spdd/template/backend-norms.md` created with Rust-specific norms
- [ ] `spdd/template/frontend-norms.md` created with TSRX-specific norms
- [ ] `spdd/template/global-safeguards.md` created with project-wide constraints
- [ ] Templates committed with message: `chore: create reusable SPDD norms and safeguards templates`

---

## Phase 3: Integrate SPDD with Existing Workflow

### 3.1 Update copilot-instructions.md

Add SPDD workflow section to `.github/copilot-instructions.md`:

```markdown
## SPDD Workflow

This project uses Structured Prompt-Driven Development (SPDD) for feature development.

### When to Use SPDD (Full Workflow)

- New features with business logic spanning multiple modules
- Architectural changes or new domain concepts
- Changes to sync/reconciliation/permission logic
- API additions or modifications

### When to Skip SPDD (Lightweight)

- Bug fixes with clear root cause
- Formatting/linting fixes
- Documentation-only changes
- One-off scripts or tooling tweaks
- Hotfixes where speed > governance

### SPDD Commands

- `/spdd-story` — Break large requirements into INVEST stories → `requirements/`
- `/spdd-analysis` — Strategic analysis against codebase → `spdd/analysis/`
- `/spdd-reasons-canvas` — Generate REASONS Canvas spec → `spdd/prompt/`
- `/spdd-generate` — Generate code from Canvas → source files
- `/spdd-prompt-update` — Update Canvas when requirements change (req → prompt → code)
- `/spdd-sync` — Sync code changes back to Canvas (code → prompt)
- `/spdd-code-review` — Review code against Canvas → `spdd/review/`

### SPDD Artifact Directories

- `requirements/` — User stories (business language)
- `spdd/analysis/` — Strategic analysis documents
- `spdd/prompt/` — REASONS Canvas structured prompts (the primary spec artifact)
- `spdd/review/` — Code review reports
- `spdd/template/` — Reusable norms and safeguards templates

### Co-Commit Rule

Always commit prompt changes and code changes together. If you update the prompt, update the code; if you refactor code, sync back to the prompt.

### Relationship with Existing Artifacts

- `todos/` continues for in-flight checklists and phase tracking
- `docs/` continues for durable architecture documentation
- `.github/instructions/` continues for always-on agent instructions
- SPDD prompts in `spdd/prompt/` are the feature-level design contracts
```

### 3.2 Update PR Checklist

Add to the existing "PR Checklist Additions" section in `copilot-instructions.md`:

```markdown
- If a change was developed using SPDD, the PR must include the corresponding REASONS Canvas in `spdd/prompt/` and any analysis in `spdd/analysis/`.
- If code was refactored after generation, `spdd/prompt/` must be updated via `/spdd-sync` before merge.
- For SPDD-tracked features, the PR description should link to the REASONS Canvas file.
```

### 3.3 Update Reference Docs Section

Add to "Reference Docs" in `copilot-instructions.md`:

```markdown
- SPDD workflow and commands: `docs/superpowers/plans/spdd-migration.md` (this file)
- Reusable backend norms: `spdd/template/backend-norms.md`
- Reusable frontend norms: `spdd/template/frontend-norms.md`
- Global safeguards: `spdd/template/global-safeguards.md`
```

### 3.4 Bridge with Superpowers Skills

The existing Superpowers skills complement SPDD:

| Superpowers Skill                | SPDD Relationship                                                           |
| -------------------------------- | --------------------------------------------------------------------------- |
| `brainstorming`                  | Use BEFORE `/spdd-story` — explore intent and requirements                  |
| `writing-plans`                  | Use `/spdd-reasons-canvas` INSTEAD of generic plans for feature work        |
| `executing-plans`                | Use `/spdd-generate` INSTEAD of generic execution for SPDD-tracked features |
| `requesting-code-review`         | Use `/spdd-code-review` for SPDD-tracked features                           |
| `test-driven-development`        | TDD still applies — write tests alongside `/spdd-generate` output           |
| `verification-before-completion` | Run verification checklist AFTER `/spdd-generate`                           |
| `systematic-debugging`           | Still use for runtime bugs; if fix changes behavior → `/spdd-prompt-update` |

### 3.5 Bridge with Todo Workflow

The existing `todos/` workflow and SPDD serve different purposes:

- **SPDD artifacts** (`spdd/prompt/*.md`): Feature-level design contracts — permanent, versioned, living documents
- **Todo files** (`todos/*.md`): In-flight checklists for implementation progress — temporary, deleted when complete

For SPDD-tracked features, the todo file references the REASONS Canvas:

```markdown
# Feature: [Name]

## Context

- REASONS Canvas: `spdd/prompt/GGQPA-XXX-[Feat]-feature-name.md`

## Phase 1: Implementation

- [ ] Generate code via `/spdd-generate`
- [ ] Run verification checklist
- [ ] Fix any issues (prompt-first if logic, code-first if refactoring)

## Phase 2: Review & Sync

- [ ] Run `/spdd-code-review`
- [ ] Address findings
- [ ] Run `/spdd-sync` for any code-side refinements
```

### 3.6 Checkpoint

- [ ] `copilot-instructions.md` updated with SPDD workflow section
- [ ] PR checklist updated with SPDD requirements
- [ ] Reference docs updated with SPDD artifact paths
- [ ] Committed with message: `docs: integrate SPDD workflow into project guidelines`

---

## Phase 4: Create Baseline Canvases for Existing Architecture

To establish the "prompt stays in sync with code" foundation, create REASONS Canvases for the existing major subsystems. These serve as both documentation and the starting point for future enhancements.

### 4.1 Backend: Sync Subsystem Canvas

Run:

```
/spdd-analysis The sync subsystem in packages/backend/src/sync/ handles read-only mirror
synchronization lifecycle including progress tracking, task management, and resumable
sync operations. Analyze the current implementation to create a baseline.
```

Then:

```
/spdd-reasons-canvas @spdd/analysis/[generated-analysis-file].md
```

Expected output: `spdd/prompt/GGQPA-XXX-[Feat]-sync-subsystem-baseline.md`

Key REASONS dimensions to capture:

- **R**: Read-only mirror sync with progress tracking
- **E**: SyncTask, SyncProgress, MirrorEntry, SyncPhase enum
- **S**: sync/ module boundary, relationship to fs/ and mirror_state
- **N**: From `spdd/template/backend-norms.md`
- **S (Safeguards)**: From `spdd/template/global-safeguards.md` + sync-specific constraints

### 4.2 Backend: Ticket & Permissions Canvas

```
/spdd-analysis The ticket and permissions subsystem handles ticket generation (read/write
access), Cedar policy authorization, entitlement management, and peer trust.
Modules: ticket_store, ticket_policy, entitlement_store, trusted_peers, permissions.
```

### 4.3 Backend: Share & Join Canvas

```
/spdd-analysis The share management and join flow subsystem handles share CRUD,
document reading, join-share pipeline (validation → import → sync → trust → consume),
and the handler↔service boundary for these operations.
```

### 4.4 Frontend: UI Shell Canvas

```
/spdd-analysis The frontend UI shell in packages/web/src/client/ handles the main
application layout, theme system (light/dark), tab navigation (Folders, Links, People),
and reactive state management using Ripple/TSRX.
```

### 4.5 Priority Order

1. **Ticket & Permissions** — Most complex business logic, highest SPDD value
2. **Share & Join** — Cross-cutting flow, spans handlers and services
3. **Sync Subsystem** — Core infrastructure, important boundary documentation
4. **Frontend UI Shell** — Lower priority (SPDD is weaker for visual/aesthetic work)

### 4.6 Checkpoint

- [ ] At least 2 baseline REASONS Canvases created and committed
- [ ] Each canvas references the reusable norms/safeguards templates
- [ ] Canvases accurately reflect current implementation (verified by code review)
- [ ] Committed with message: `docs(spdd): create baseline REASONS canvases for existing subsystems`

---

## Phase 5: Establish Naming Conventions & File Lifecycle

### 5.1 SPDD File Naming Convention

Adapted from openspdd's naming convention for this project:

```
# Analysis files
spdd/analysis/{ID}-{TIMESTAMP}-[Analysis]-{description}.md
Example: GGQPA-XXX-202605021200-[Analysis]-ticket-expiry-automation.md

# REASONS Canvas files
spdd/prompt/{ID}-{TIMESTAMP}-[{ACTION}]-{description}.md
Example: GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md
Example: GGQPA-XXX-202605021230-[Fix]-sync-resume-after-disconnect.md

# Review files
spdd/review/{ID}-{TIMESTAMP}-[Review]-{description}.md

# User stories
requirements/[User-story-{N}]{kebab-case-title}.md
```

**ID**: Use GitHub issue number if available (e.g., `GH-42`), otherwise `GGQPA-XXX`.
**TIMESTAMP**: `YYYYMMDDHHmm` format.
**ACTION**: `[Feat]`, `[Fix]`, `[Refactor]`, `[Test]`, `[Docs]`.

### 5.2 File Lifecycle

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

**Retention rules**:

- `spdd/prompt/*.md` — **Permanent**. Evolves with the code. The primary SPDD artifact.
- `spdd/analysis/*.md` — **Permanent**. Strategic context for future reference.
- `spdd/review/*.md` — **Ephemeral**. Delete after findings are addressed and code is merged. (Similar to todo files.)
- `requirements/*.md` — **Permanent**. Business-level stories for traceability.

### 5.3 Git Commit Conventions for SPDD

```
# Analysis phase
docs(spdd): analyze ticket-expiry-automation feature

# Canvas creation
docs(spdd): create REASONS canvas for ticket-expiry-automation

# Code generation (prompt + code together)
feat(tickets): implement ticket expiry automation

  SPDD: spdd/prompt/GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md

# Prompt update (requirement change → prompt → code)
feat(tickets): add configurable expiry duration

  SPDD: updated GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md

# Code refactoring + sync back to prompt
refactor(tickets): extract expiry check into service

  SPDD: synced to GGQPA-XXX-202605021230-[Feat]-ticket-expiry-automation.md
```

### 5.4 Checkpoint

- [ ] Naming convention documented and agreed
- [ ] Lifecycle rules documented
- [ ] Git commit convention documented
- [ ] Committed with message: `docs(spdd): document naming conventions and file lifecycle`

---

## Phase 6: Define Review Workflow

### 6.1 When to Review Prompts vs. Code

```mermaid
flowchart LR
    subgraph "Prompt Review (Design)"
        A["REASONS Canvas created"] --> B["Review: business intent aligned?"]
        B --> C["Review: entities accurate?"]
        C --> D["Review: safeguards complete?"]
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

### 6.2 Review Checklist (from SPDD Core Skills)

**Abstraction First** (during Canvas review):

- [ ] Requirements capture core intent, not feature list
- [ ] Entities reflect real domain (verify with Mermaid diagram)
- [ ] Approach is sound and addresses core problem
- [ ] Structure fits existing module hierarchy
- [ ] Operations are atomic, testable, ordered by dependency
- [ ] Norms encode project standards (not generic best practices)
- [ ] Safeguards define what NOT to do (negative space)

**Alignment** (during Canvas review):

- [ ] Business value clear and stated for specific audience
- [ ] Domain terms consistent with project glossary (UI Terminology table)
- [ ] Acceptance criteria testable with concrete examples
- [ ] Out-of-scope explicitly stated
- [ ] Upstream dependencies identified
- [ ] Legacy constraints acknowledged

**Iterative Review** (after code generation):

- [ ] Prompt and code consistent — no drift
- [ ] Module boundaries respected
- [ ] No magic numbers, long functions, or code smells
- [ ] Imports correct and minimal
- [ ] No hallucinated APIs or invented dependencies
- [ ] Tests added or updated

### 6.3 Checkpoint

- [ ] Review workflow documented with decision flowchart
- [ ] Review checklist captures all three SPDD core skills
- [ ] Committed with message: `docs(spdd): document review workflow and checklists`

---

## Phase 7: Dry-Run on a Real Feature

### 7.1 Pick a Candidate Feature

Choose one from current `todos/` or upcoming work. Good candidates:

- `todos/event-sourcing-adoption.md` — architectural change, high SPDD value
- `todos/backend-memory-budget-testing.md` — focused backend work
- A new feature not yet started

### 7.2 Execute Full SPDD Workflow

1. **(Optional) /spdd-story** — if the feature is large, decompose into stories
2. **/spdd-analysis** — strategic analysis against codebase
3. **Review analysis** — verify domain concepts and strategic direction
4. **/spdd-reasons-canvas** — generate full REASONS Canvas
5. **Review canvas** — verify all 7 dimensions using checklist from Phase 6
6. **/spdd-generate** — generate implementation code
7. **Verify** — run cargo clippy, cargo test, pnpm test
8. **/spdd-code-review** — automated review against canvas
9. **Fix findings** — prompt-first for logic, code-first for style
10. **/spdd-sync** — sync any code-side changes back to canvas
11. **Final regression** — run full test suite
12. **Commit** — prompt + code together

### 7.3 Retrospective

After the dry run, evaluate:

- Time overhead: was the prompt creation phase worth the reduced rework?
- Canvas accuracy: did /spdd-generate produce code aligned with intent?
- Sync reliability: did /spdd-sync keep the canvas accurate?
- Template gaps: do the customized templates need further refinement?

Capture findings in a session note and update templates accordingly.

### 7.4 Checkpoint

- [ ] One feature fully developed using SPDD workflow
- [ ] All SPDD artifacts committed (analysis, canvas, code, review)
- [ ] Retrospective notes captured
- [ ] Template refinements applied if needed

---

## Phase 8: Ongoing Maintenance

### 8.1 Keep Canvases in Sync

After every code change to an SPDD-tracked feature:

- **Behavior change** → `/spdd-prompt-update` first, then `/spdd-generate`
- **Refactoring** → refactor code, then `/spdd-sync`
- **Bug fix** → determine if it's a logic fix (prompt-first) or implementation fix (code-first)

### 8.2 Periodic Canvas Health Check

Monthly (or per-sprint) review:

- Run `/spdd-code-review` on all active canvases to detect drift
- Archive canvases for features that are stable and unlikely to change (move to `spdd/archive/`)
- Update reusable templates when project conventions evolve

### 8.3 Template Evolution

As patterns emerge:

- Extract successful Canvas patterns into `spdd/template/` (e.g., `api-endpoint-template.md`, `sync-feature-template.md`)
- Update `.github/patterns-inventory.md` when new patterns are discovered through SPDD

### 8.4 Future Automation

Potential future enhancements (not in initial migration scope):

- Pre-commit hook: warn if `spdd/prompt/*.md` is modified without corresponding code changes (and vice versa)
- CI check: validate that SPDD-tracked features have up-to-date canvases
- Automated `/spdd-sync` detection on PR creation

---

## Implementation Order Summary

| Phase                       | Effort   | Dependencies | Deliverable                                                  |
| --------------------------- | -------- | ------------ | ------------------------------------------------------------ |
| **0: Tooling**              | ~30 min  | None         | openspdd installed, directories created, templates generated |
| **1: Template Adaptation**  | ~2 hours | Phase 0      | All 7 prompt templates customized for Rust/TSRX              |
| **2: Norms & Safeguards**   | ~1 hour  | Phase 1      | 3 reusable template files in `spdd/template/`                |
| **3: Workflow Integration** | ~1 hour  | Phase 2      | copilot-instructions.md updated, workflow documented         |
| **4: Baseline Canvases**    | ~3 hours | Phase 3      | 2-4 REASONS Canvases for existing subsystems                 |
| **5: Naming & Lifecycle**   | ~30 min  | Phase 3      | Conventions documented                                       |
| **6: Review Workflow**      | ~30 min  | Phase 5      | Review checklist and flowchart documented                    |
| **7: Dry Run**              | ~4 hours | Phase 6      | One feature fully developed with SPDD                        |
| **8: Maintenance**          | Ongoing  | Phase 7      | Canvases stay in sync with code                              |

**Critical path**: 0 → 1 → 2 → 3 → 7 (can skip 4, 5, 6 for first pass and backfill)

---

## Rejected Alternatives

| Alternative                                                 | Why Rejected                                                                                                  |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| **Use openspdd templates as-is**                            | Templates are Java/Spring-oriented; would produce irrelevant Norms and Structure for Rust/TSRX                |
| **Replace existing .instructions.md with SPDD**             | Existing instructions serve always-on agent guidance; SPDD serves feature-level specs. They're complementary. |
| **Create REASONS Canvases for ALL existing features**       | Diminishing returns — only create for subsystems that will actively evolve                                    |
| **Skip baseline canvases**                                  | Without baselines, first enhancement to a subsystem starts from scratch; baselines compound knowledge         |
| **Use Cursor/Claude Code format instead of GitHub Copilot** | Project already uses GitHub Copilot with `.github/copilot-instructions.md` — stay consistent                  |
| **Custom SPDD CLI instead of openspdd**                     | openspdd is maintained, cross-platform, and does the job; no need to reinvent                                 |
| **Mandatory SPDD for all changes**                          | Overkill for hotfixes, docs-only, and script changes — the "When to Skip" criteria prevent over-engineering   |

---

## Appendix A: SPDD Quick Reference Card

```
┌─────────────────────────────────────────────────────┐
│              SPDD Quick Reference                    │
├─────────────────────────────────────────────────────┤
│                                                      │
│  WORKFLOW:                                           │
│  requirement → /spdd-story (optional)                │
│            → /spdd-analysis                          │
│            → /spdd-reasons-canvas                    │
│            → review canvas                           │
│            → /spdd-generate                          │
│            → verify & test                           │
│            → /spdd-code-review                       │
│            → fix (prompt-first or code-first)        │
│            → /spdd-sync                              │
│            → commit (prompt + code together)          │
│                                                      │
│  REASONS CANVAS:                                     │
│  R = Requirements (why)                              │
│  E = Entities (what concepts)                        │
│  A = Approach (what strategy)                        │
│  S = Structure (how organized)                       │
│  O = Operations (exactly how, in order)              │
│  N = Norms (standards to follow)                     │
│  S = Safeguards (what NOT to do)                     │
│                                                      │
│  GOLDEN RULE:                                        │
│  "Fix the prompt first, then update the code"        │
│                                                      │
│  EXCEPTION (refactoring, no behavior change):        │
│  "Refactor code first, then /spdd-sync to prompt"    │
│                                                      │
│  ARTIFACTS:                                          │
│  requirements/    = user stories                     │
│  spdd/analysis/   = strategic analysis               │
│  spdd/prompt/     = REASONS Canvas (primary)         │
│  spdd/review/     = code review reports              │
│  spdd/template/   = reusable norms & safeguards      │
│                                                      │
└─────────────────────────────────────────────────────┘
```

## Appendix B: Adapting REASONS Canvas Entity Diagrams for Rust

Since the vanilla templates use Java class diagrams, here is the mapping for Rust:

| Java Concept          | Rust Equivalent                     | Mermaid Notation                         |
| --------------------- | ----------------------------------- | ---------------------------------------- | ------------------------- |
| `class`               | `struct`                            | `class StructName { ... }`               |
| `interface`           | `trait`                             | `class TraitName { <<trait>> ... }`      |
| `enum`                | `enum`                              | `class EnumName { <<enumeration>> ... }` |
| `extends`             | (not applicable)                    | Use composition or trait impls           |
| `implements`          | `impl Trait for Struct`             | `StructName ..                           | > TraitName : implements` |
| `@Annotation`         | `#[derive(Macro)]`                  | Note in attributes                       |
| Constructor injection | Function parameters                 | Document in Operations                   |
| `@Transactional`      | SQLite connection/transaction scope | Document in Operations                   |
| `Optional<T>`         | `Option<T>`                         | Type in attributes                       |
| `List<T>`             | `Vec<T>`                            | Type in attributes                       |
| `Map<K,V>`            | `HashMap<K,V>` / `BTreeMap<K,V>`    | Type in attributes                       |

## Appendix C: Adapting REASONS Canvas for TSRX Components

| REASONS Dimension  | TSRX Adaptation                                                                       |
| ------------------ | ------------------------------------------------------------------------------------- |
| **E — Entities**   | Component props interface, reactive state shape (`track<T>` types), hook return types |
| **S — Structure**  | Component tree hierarchy, hook dependencies, server proxy routes                      |
| **O — Operations** | Component render logic, event handlers, hook implementations, API calls               |
| **N — Norms**      | `.tsrx` extension, `&[]` destructuring, camelCase events, double quotes, tabs         |
| **S — Safeguards** | No `.value` at call sites, no mixed text+expression, import extension rules           |
