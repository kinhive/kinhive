# Project Guidelines

## Build and Test

- Use `pnpm` only (`pnpm-workspace` monorepo). Do not use `npm` or `yarn`.
- Install dependencies: `pnpm install`
- Primary local run: `pnpm dev:all` (backend + web)
- Optional split runs: `pnpm dev:backend` and `pnpm dev:web`
- Build: `pnpm build`
- Backend tests: `pnpm test:backend`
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
  - `src/sync/` for read-only mirror sync lifecycle and progress
  - `src/fs/` for filesystem operations/watching
  - `src/reconciler.rs` for diff/reconciliation logic
  - `src/mirror_state.rs` for SQLite persistence

## Conventions

- Ripple tracked values in `.tsrx` files use lazy destructuring:
  - Component state: `let &[x] = track<T>(value)` — read/write `x` directly.
  - Component props: `export component Foo(&{ a, b }: { a: T; b: U })`
  - Hook consumers: `const &{ x, y } = useHook()`
- All frontend files use Prettier for formatting and ESLint for linting (unified toolchain).
- Keep module boundaries clear: sync lifecycle in `sync`, filesystem concerns in `fs`, persistence in `mirror_state`.

## UI Terminology

The frontend uses consumer-friendly language, **not** P2P/library jargon.
Backend API names remain unchanged — mapping happens only in the frontend.

| Internal / API Term    | User-Facing Label      | Context                       |
| ---------------------- | ---------------------- | ----------------------------- |
| Share (noun)           | Shared Folder / Folder | Tab: "Folders"                |
| Ticket                 | Link / Invite Link     | Tab: "Links"                  |
| Generate Read Ticket   | Get view-only link     | ShareDetails action           |
| Generate Write Ticket  | Get edit link          | ShareDetails action           |
| Join via Ticket        | Add Shared Folder      | Header button / modal title   |
| Peers                  | People                 | Tab: "People"                 |
| Node Health            | Device Status          | OverviewTab heading           |
| Node Id                | Device ID              | OverviewTab label             |
| Issued Tickets         | Active Links           | TicketsTab section            |
| Joined Tickets         | Shared with me         | TicketsTab section            |
| Overview               | Status                 | Tab: "Status"                 |
| Mounts                 | Storage                | Tab: "Storage"                |
| Revoke (peer)          | Remove access          | PeersTab button               |
| Revoke (ticket)        | Disable                | TicketsTab button             |
| Capability: Read/Write | Access: View/Edit      | ShareDetails, IssueTicketForm |

When adding new UI text, follow these conventions:

- Prefer verbs users understand: "Create", "Add", "Remove", "Disable" over "Issue", "Revoke", "Join".
- Never expose "ticket", "peer", "node", "entitlement", or "mount" in user-facing strings.
- Use "folder" (not "share") when referring to the thing being shared.
- Use "link" (not "ticket") when referring to the sharing mechanism.
- Use "people" (not "peers") when referring to connected users/devices.
- Prefer integration-style backend tests with real filesystem semantics (`TempDir`) over mocked-only flows when practical.
- Formatting: `pnpm format` (Prettier). Linting: `pnpm lint` (ESLint). Both run on commit via lint-staged.
- For complex tasks, maintain phase-based checklist files in `todos/` and remove them once fully complete (see `todos/README.md`).
- Do not defer or ignore pre-existing breakages encountered during work. If a dependency/tooling issue blocks task completion, own and fix it (or implement a concrete workaround in-repo) in the same change set.
- For backend Rust edits, run `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings` before marking the task complete.
- Backend Rust verification checklist:
  - `cargo fmt --manifest-path packages/backend/Cargo.toml --all --check`
  - `cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings`
  - `cargo test --manifest-path packages/backend/Cargo.toml`
- When creating or substantially updating architecture/process documentation, include Mermaid diagrams whenever they improve clarity (flows, state transitions, or component interactions).
- After completing any task that edits files, include a short "Refactor Suggestions" section in the final response with concrete follow-up improvements for the touched areas.
- When edits are large (multi-file, major UI/API reshape, or behavioral changes), include prioritized refactor suggestions and testing hardening suggestions by default.
- In final reports, include both what changed and why it was chosen.
- For complex choices, include rejected alternatives briefly.
- Proactively propose updates, additions, or removals for README and other docs when behavior, APIs, or workflows change.
- Be aware of available Superpowers skills and use them when relevant and available in the environment.

## PR Checklist Additions

- If a change introduces or institutionalizes a new recurring implementation pattern, update `.github/patterns-inventory.md` in the same PR.

## Terminal Auto-Approve

- After a terminal command is manually approved by the user, propose adding a matching pattern to `chat.tools.terminal.autoApprove` in `.vscode/settings.json` if it is likely to be repeated (build, test, lint, dev-server commands).
- Use regex patterns with `matchCommandLine: true` for parameterised commands; use simple string keys for general tool names.
- Never propose auto-approving destructive commands (`rm -rf`, `git push --force`, `docker system prune`, etc.).

## Pitfalls

- Do not wait for `pnpm dev:*` commands to terminate; they are long-running servers.
- Avoid dev/test port mixing when running local servers and Playwright together.
- Do not add a Playwright `webServer` section unless test orchestration strategy is intentionally changed.

## Reference Docs

- Project quick start and command overview: `README.md`
- Contributor playbook and structure rules: `docs/05-project-structure-and-guidelines.md`
- Backend architecture details: `packages/backend/README.md`
- Security model and trust assumptions: `docs/03-connection-security.md`
- OpenAPI frontend discovery workflow: `docs/06-openapi-frontend-discovery.md`
- Todo workflow template and lifecycle: `todos/README.md`
- Design docs (future-facing): `docs/01-content-sharing.md`, `docs/02-backup-space.md`
