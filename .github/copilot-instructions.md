# Project Guidelines

## Build and Test

- Use `pnpm` only (`pnpm-workspace` monorepo). Do not use `npm` or `yarn`.
- Install dependencies: `pnpm install`
- Primary local run: `pnpm dev:all` (backend + web)
- Optional split runs: `pnpm dev:backend` and `pnpm dev:web`
- Build: `pnpm build`
- Backend tests: `pnpm test:backend` (full suite). Inner-loop: `pnpm test:backend:fast` (unit only, ~1s). Integration only: `pnpm test:backend:integ`. Selective: `pnpm test:backend:related <file>` (auto-selects tests for a changed file).
- Frontend tests: `pnpm test:frontend`
- E2E tests: `pnpm test:e2e`

E2E behavior to preserve:

- `playwright.config.ts` intentionally has no `webServer` block.
- `test_search_ui.spec.ts` is responsible for spawning and cleaning test servers.
- Test ports are isolated from dev ports:
  - Dev: `WEB_PORT=3000`, `BACKEND_STATS_PORT=46815`
  - Test: `WEB_PORT=3001`, `BACKEND_STATS_PORT=46816`

## Architecture

- Monorepo with two primary packages:
  - `packages/backend`: Rust (`axum` + Iroh) service
  - `packages/web`: Ripple frontend + Express proxy (`src/server.mts`)
- Backend boundaries:
  - `src/domain/` for domain types (Space, ticket policy/Cedar engine)
  - `src/handlers/` for thin HTTP adapters (peer_api, shares, tickets, entitlements, join_pipeline)
  - `src/services/` for business logic (peer_service, share_service)
  - `src/store/` for persistence (activity, mirror_state, ticket_store, etc.)
  - `src/protocol/` for non-HTTP protocol handlers (entitlement_claim ALPN)
  - `src/sync/` for read-only mirror sync lifecycle and progress
  - `src/fs/` for filesystem operations/watching
  - `src/reconciler/` for diff/reconciliation logic
- Living specifications in `specs/` describe current expected behavior (tests reference these)

## Conventions

- **Event sourcing is the default backend approach.** All state mutations go through domain events (`emit_strict`), domain reducers (pure functions), and projection caches. See `.github/instructions/backend.instructions.md` for details and exceptions.
- Frontend conventions (Ripple reactivity, `.tsrx` syntax, formatting, linting, accessibility): see `.github/instructions/web.instructions.md`.
- Keep module boundaries clear: sync lifecycle in `sync`, filesystem concerns in `fs`, persistence in `mirror_state`.
- **In `idea/`, a bare _Space_ means both kinds.** An owned Space and a frozen Space behave in opposite ways; a sentence true of only one names that kind (_owned Space_, _frozen Space_), and a file whose statements cannot hold for both says so at the top. `node scripts/check-idea-scope.mjs` flags a generic _Space_ clause that carries owned-kind words; waivers live in `scripts/idea-scope-allow.txt`.
- **Every retry, backoff and reconnect delay carries jitter.** A schedule that is deterministic and shared by peers, devices or tabs retries in lockstep: after an owner restart every joiner of a Space re-dials at the same second, and every node that failed against one provider unparks it at the same instant. Keep the base delay a deterministic function of the attempt count, then randomise the sleep — ±10–25 % around the base or the cap, never below the minimum interval — and leave retry counts, caps and reset points untouched. Reference implementation: `packages/web/src/client/utils/polling.mts` (`jitterRatio` 0.1).

## Protocol Layer Vision

The sharing, trust, and content-retrieval logic is intended to become an **independent protocol layer** extractable as a separate artifact. Design backend changes with clean trait boundaries between protocol concerns (Space identity, directional trust, entitlement lifecycle, provider discovery) and application concerns (UI, file watching, activity logging). See `spdd/analysis/GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`.

## UI Terminology

See `.github/instructions/web.instructions.md` → "UI Terminology" for the full mapping table and writing conventions.

## Library Documentation Lookup (context7)

- **Always use context7 MCP before relying on model knowledge** for library/framework APIs, configuration, and usage patterns — model training data may be outdated.
- **Workflow**: First `resolve-library-id` to find the library, then `get-library-docs` to fetch current documentation.
- **When to use**: checking current API signatures, looking up configuration options, verifying breaking changes between versions, resolving ambiguity about correct usage.
- **When NOT to use**: for internal/proprietary code or questions about this codebase (use search tools instead).

- Prefer integration-style backend tests with real filesystem semantics (`TempDir`) over mocked-only flows when practical.
- Formatting: `pnpm format` (Prettier). Linting: `pnpm lint` (ESLint). Both run on commit via lefthook (`stage_fixed: true`).
- For complex tasks, track work as `type:story` GitHub issues and design contracts in `spdd/prompt/`. See `docs/spdd-workflow-reference.md`.
- Do not defer or ignore pre-existing breakages encountered during work. If a dependency/tooling issue blocks task completion, own and fix it (or implement a concrete workaround in-repo) in the same change set.
- For backend Rust edits, run `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings` before marking the task complete.
- Backend Rust verification checklist:
  - `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`
  - `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings`
  - `cargo test --manifest-path packages/backend/Cargo.toml` (or `pnpm test:backend`; inner-loop: `pnpm test:backend:fast` for unit only; `pnpm test:backend:related <file>` for selective integration tests)
- When creating or substantially updating architecture/process documentation, include Mermaid diagrams where they make the flow, state or interaction easier to follow (the author decides); see `docs/spdd-workflow-reference.md` § Visuals.
- After completing any task that edits files, include a short "Refactor Suggestions" section in the final response with concrete follow-up improvements for the touched areas.
- When edits are large (multi-file, major UI/API reshape, or behavioral changes), include prioritized refactor suggestions and testing hardening suggestions by default.
- In final reports, include both what changed and why it was chosen.
- For complex choices, include rejected alternatives briefly.
- Proactively propose updates, additions, or removals for README and other docs when behavior, APIs, or workflows change.
- Use SPDD workflow (`/spdd-*` commands) for feature development; see SPDD Workflow section below.

## SPDD Workflow

This project uses Structured Prompt-Driven Development (SPDD) for feature development. Prompts are first-class delivery artifacts — versioned, reviewed, and kept in sync with code. See `docs/spdd-workflow-reference.md` for the canonical workflow (naming, lifecycle, review, archive, classification, and audit rules). Any change to SPDD docs, hooks, or always-on instructions must go through the [`docs/spdd-guideline-audit-checklist.md`](../docs/spdd-guideline-audit-checklist.md).

### SPDD Commands

- `/spdd-story` — Break large requirements into INVEST stories → one `type:story` issue
- `/spdd-analysis` — Strategic analysis against codebase → `spdd/analysis/`
- `/spdd-reasons-canvas` — Generate REASONS Canvas spec → `spdd/prompt/`
- `/spdd-generate` — Generate code from Canvas → source files
- `/spdd-prompt-update` — Update Canvas when requirements change (req → prompt → code)
- `/spdd-sync` — Sync code changes back to Canvas (code → prompt)
- `/spdd-code-review` — Review code against Canvas → `spdd/review/`

### Core Rules

- **Co-commit**: Always commit prompt changes and code changes together.
- **Prompt-first for logic**: When reality diverges, fix the prompt first — then update the code.
- **Code-first for refactoring**: Refactor code, then `/spdd-sync` back to prompt.

### Agent Execution Gates (Mandatory)

Before making edits, the agent must do all of the following:

- Load and follow all instruction files whose `applyTo` matches touched paths.
- Classify the task as `SPDD full` or `SPDD lightweight` and state the reason.
- For `SPDD full`, stage `spdd/analysis/` and `spdd/prompt/` when planning artifacts change and put `Story: #<issue>` in the commit message.
- For `SPDD lightweight`, stage a new entry file under `spdd/review/waivers/`.

Enforcement in this repository:

- `scripts/hooks/commitmsg-spdd-instruction-gate.sh` blocks source/test commits that carry no `Story: #<issue>` line, no staged analysis/Canvas and no lightweight waiver entry, and requires commit message trailers:
  - `SPDD: full|lightweight`
  - `Instructions-Read: ...`
  - `SPDD-Reason: ...` (required when lightweight)
  - `SPDD-Prompt: <path>` (optional; validated if present)
  - `Behavior-Changed: yes|no` (optional; `yes` advises a specs/ update, `no` judges an advisory lint fire spurious — fires are recorded as `Advisory-Fire:` trailers)

## PR Checklist Additions

- If a change introduces or institutionalizes a new recurring implementation pattern, update `.github/patterns-inventory.md` in the same PR.
- If a change was developed using SPDD, the PR must include the corresponding REASONS Canvas in `spdd/prompt/` and any analysis in `spdd/analysis/`.
- If code was refactored after generation, `spdd/prompt/` must be updated via `/spdd-sync` before merge.
- For SPDD-tracked features, the PR description should link to the REASONS Canvas file.
- If a PR changes observable behavior, the corresponding `specs/` section must be updated in the same PR.
- New tests must include a `Spec:` annotation pointing to the relevant spec section, with the IDs of the statements they prove (e.g., `/// Spec: specs/authorization.md § "Entitlement Claim Flow" [AUTH-001]`). Spec conventions: `docs/spdd-workflow-reference.md` § "Living Spec Conventions".
- A new or reworded statement ID in `specs/` needs its row in `specs/invariants.md`: run `node scripts/check-invariants.mjs --write`, which rewrites the index and inserts the `<!-- invariant: ID -->` marker. `pnpm check:spec-links` fails while either is missing.
- Every story card's issue body MUST keep a `## Status` section with both `State:` and `Readiness:` lines. The machine-readable state lives in the exactly-one `state:*` label (mirrored to the board's `State` field); the `Readiness:` line carries the prose, and names "deferred" items explicitly.
- A card that cannot proceed without the owner's pick carries the `needs:decision` label plus a `## Open questions` section (options, recommendation, what the answer unblocks) directly after `## Status`. Details: `docs/spdd-workflow-reference.md` § "Cards waiting on an owner decision".

## Terminal Auto-Approve

- After a terminal command is manually approved by the user, propose adding a matching pattern to `chat.tools.terminal.autoApprove` in `.vscode/settings.json` if it is likely to be repeated (build, test, lint, dev-server commands).
- Use regex patterns with `matchCommandLine: true` for parameterised commands; use simple string keys for general tool names.
- Never propose auto-approving destructive commands (`rm -rf`, `git push --force`, `docker system prune`, etc.).

## Pitfalls

- Do not wait for `pnpm dev:*` commands to terminate; they are long-running servers.
- Avoid dev/test port mixing when running local servers and Playwright together.
- Do not add a Playwright `webServer` section unless test orchestration strategy is intentionally changed.
- **Never use `--no-verify` with `git commit`.** Pre-commit hooks enforce critical invariants (SPDD gate, formatting, dashboard regen). If hooks fail, fix the root cause.

## Reference Docs

- Project quick start and command overview: `README.md`
- Contributor playbook and structure rules: `docs/05-project-structure-and-guidelines.md`
- Backend architecture details: `packages/backend/README.md`
- Security model and trust assumptions: `spdd/analysis/03-connection-security-design.md`
- OpenAPI frontend discovery workflow: `docs/06-openapi-frontend-discovery.md`
- SPDD workflow reference (naming, lifecycle, review): `docs/spdd-workflow-reference.md`
- Design docs (future-facing): `spdd/analysis/01-content-sharing-design.md`, `spdd/analysis/02-backup-space-design.md`
- SPDD migration record (historical): `docs/spdd-migration.md`
- Reusable backend norms: `spdd/template/backend-norms.md`
- Reusable frontend norms: `spdd/template/frontend-norms.md`
- Global safeguards: `spdd/template/global-safeguards.md`
- Living specifications (current expected behavior): `specs/space-identity.md`, `specs/authorization.md`, `specs/sync-reconciliation.md`, `specs/ticket-lifecycle.md`, `specs/watcher-behavior.md`
