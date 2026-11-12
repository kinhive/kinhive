# Testing Strategy

Kinhive uses a tiered testing approach to balance coverage with execution time. This document outlines the strategy and how to run each tier locally and in CI.

## Contents

- [Test Tiers](#test-tiers)
- [Running Tests Locally](#running-tests-locally)
- [CI/CD Pipeline](#cicd-pipeline)
- [Port Isolation](#port-isolation)
- [Adding New Tests](#adding-new-tests)
- [Performance Tips](#performance-tips)
- [Debugging Failed Tests](#debugging-failed-tests)
- [References](#references)
- [Frontend Testing Patterns](#frontend-testing-patterns)

## Test Tiers

### Tier 0: Unit (Very Fast, ~10–30s)

Pure functions with no I/O or external dependencies. Run before every commit.

**Backend:**

```bash
cargo test -p kinhive-backend --lib
```

Files: `packages/backend/src/**/*.rs` (functions with `#[test]`)

**Frontend:**

```bash
pnpm --filter @kinhive/web test:unit
```

Files: `packages/web/src/**/*.test.ts` (vitest unit tests)

### Tier 1: Integration API (Fast, ~1–2m)

Backend integration tests with in-process HTTP server; no Iroh P2P or real sync. Validates endpoints and error handling.

```bash
cargo test --manifest-path packages/backend/Cargo.toml --test api
```

Files: `packages/backend/tests/api.rs`

Use for:

- Share creation/joining logic
- API error responses
- Permission validation
- Quick turnaround after endpoint changes

### Tier 2: Reconciliation & Filesystem (Medium, ~2–5m)

Real filesystem-based tests with TempDir. Validates diff/reconciliation logic and file operations without P2P.

```bash
cargo test --manifest-path packages/backend/Cargo.toml --test mirror_reconciliation
```

Files: `packages/backend/tests/mirror_reconciliation.rs`

Use for:

- Rename detection
- Collision handling
- Sync progress tracking
- Filesystem semantics

### Tier 3: End-to-End (Slowest, ~5–15m)

Full two-node Iroh sync with real P2P network and browser UI (Playwright). Tests complete workflows.

**Backend + P2P:**

```bash
cargo test --manifest-path packages/backend/Cargo.toml --test e2e_sync
```

Files: `packages/backend/tests/e2e_sync.rs`

**UI + Browser:**

```bash
pnpm test:e2e
```

Files: `test_search_ui.spec.ts`

Use for:

- Full sync workflows (create → publish → join → sync)
- UI interactions (sharing, progress display)
- Browser functionality
- Critical regressions

### Memory Budget Tests (Opt-in, Linux-only)

Validate that key backend operations stay within defined memory budgets at scale. These are `#[ignore]`-d and skipped by normal `cargo test`.

```bash
cargo test --manifest-path packages/backend/Cargo.toml --test memory_budget -- --ignored
```

Files: `packages/backend/tests/memory_budget.rs`

Components covered:

- Reconciler rename buffer (10k files, 20% renames) — peak RSS ≤ 150 MiB
- Reconciler low-memory config — bounded rename buffer
- Mirror state cursor pagination (100k entries) — RSS growth ≤ 20 MiB
- Reconciler from-cursor (10k entries) — RSS growth ≤ 30 MiB

Budget thresholds include 15% tolerance. Budgets are defined as constants in the test file.

**Regression threshold policy:** If peak RSS exceeds the budget constant by any amount, the test fails with a detailed sample report showing RSS at each measurement point. To update budgets after intentional changes, run the tests, capture the new baseline, and update the `*_BUDGET_KIB` / `*_GROWTH_KIB` constants with 15% headroom.

## Running Tests Locally

### Recommended Pre-Push Flow

```bash
# Fast sanity check (2–3m)
 pnpm lint && pnpm format:check && \
  cargo test -p kinhive-backend --lib && \
  pnpm --filter @kinhive/web test:unit && \
  cargo test --manifest-path packages/backend/Cargo.toml --test api && \
  pnpm test:e2e:quick

# Or use this all-in-one command
pnpm test:ci
```

### Per-Component Testing

**Only backend changes:**

```bash
cargo test --manifest-path packages/backend/Cargo.toml
```

**Only web changes:**

```bash
pnpm --filter @kinhive/web test
```

**Specific test file:**

```bash
# Backend
cargo test --manifest-path packages/backend/Cargo.toml e2e_sync --test e2e_sync

# Frontend
pnpm --filter @kinhive/web test:unit -- handleClick  # vitest pattern matching
```

## CI/CD Pipeline

`.github/workflows/ci.yml` provisions five units of work:

1. **Lint And Format** — pull requests only: ESLint, Prettier and `cargo fmt --check`.
2. **Generated Artifacts In Sync** — pull requests only: `check:image-pins` and `check:spec-links` always, plus the regenerated OpenAPI document compared byte for byte (`check:openapi:generated`) when the classifier says the diff reaches the artifact's inputs. The batch owns that check too, so without this gate a stale artifact is caught only after it has been merged.
3. **Quality And Unit Tests** — every default-branch run: clippy, the web bundle, Rust unit and memory-budget tests, and the repository checks (`check:image-pins`, `check:spec-links`).
4. **Heavy Suite** — two legs in one matrix job, so a failure cancels its sibling: `integration` (Rust integration tests, then `pnpm test:ci`) and `docker` (image builds, then the compose e2e).
5. **Docker Image Publish** — default branch only, from the images the `docker` leg built.

Default-branch runs are batched: an external dispatcher fires one `workflow_dispatch` once the branch has been quiet for three hours, so several merges validate in one run instead of one pipeline per push.

### Default-branch batch scoping

A batch provisions the heavy suite only when its diff can affect it. `scripts/ci-changed-scopes.sh` classifies a run's changed paths — for a batch, everything merged since the last successful run on the branch; for a pull request, the diff against its base branch — into four scopes:

| Scope       | Covers                                                                                                                                             | Provisions                     |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| `backend`   | Rust workspace sources, `Cargo.toml`/`Cargo.lock`, `rust-toolchain.toml`, `.cargo/`                                                                | integration leg + images       |
| `web`       | the web package, `tests/`, the root package and lockfiles, node/turbo/ts/Playwright configs                                                        | integration leg + images       |
| `runtime`   | compose files, `compose-e2e.env`, `packages/*/Dockerfile`, `.dockerignore`                                                                         | docker leg only                |
| `generated` | crate manifests and `Cargo.lock`, the committed OpenAPI files, `scripts/generate-openapi*` and the check's own scripts, root package and lockfiles | the pull-request artifact gate |

`generated` is deliberately narrower than `backend`: proving the document stale costs a cold release build of the backend (9m 45s measured on the first pull-request run), so the pull request pays it only where the drift originates — crate metadata, the dependency resolution, the artifacts themselves, the generator and the check — and a source-only change stays with the batch, which runs the same check for the price of its own compile.

The exact globs live in that script, exercised by `scripts/tests/ci-changed-scopes.test.sh`. A batch touching none of the scopes (`docs/`, `specs/`, `spdd/`, `infra/`, `scripts/`, `.github/`, `*.md`) runs Quality And Unit Tests only, and publishes no images because there is no `docker` leg to build them. `gh workflow run ci.yml -f full=true` forces every suite; so does a diff base the classifier cannot resolve.

## Port Isolation

E2E tests and multi-peer dev instances use isolated ports to avoid conflicts:

| Context     | WEB_PORT | BACKEND_STATS_PORT | IROH_DATA_DIR      |
| ----------- | -------- | ------------------ | ------------------ |
| Local dev   | 3000     | 46815              | `.data/iroh`       |
| Test runner | 3001     | 46816              | `.data/iroh-test`  |
| Peer 1      | 3000     | 46815              | `.data/iroh-peer1` |
| Peer 2      | 3002     | 46817              | `.data/iroh-peer2` |

**Important**: Do not mix dev and test ports. The Playwright config does NOT use `webServer` block—test orchestration is responsibility of `test_search_ui.spec.ts`.

**Configurable ports:** the suite reads `E2E_WEB_PORT` (default 3001) and `E2E_PEER_WEB_PORT` (default 3002), so an unrelated listener on either port cannot fail the run — `E2E_WEB_PORT=3101 E2E_PEER_WEB_PORT=3102 pnpm test:e2e:quick`. The backend stats ports stay fixed.

### Tier 4: Compose E2E (Slowest, ~10–20m)

Multi-container Docker Compose tests with two separate Iroh peers communicating over a bridge network. Validates production-like deployment and cross-peer sync.

**Security note:** this rig ships a fixed test-only admin token (`BACKEND_ADMIN_TOKEN:-e2e-admin-token`), so the dev/test rig must never run on a reachable host — local or CI only.

```bash
# Build images and start stack
docker compose up --build -d

# Run compose E2E tests (on host)
COMPOSE_PEER1_URL=http://localhost:13000 \
COMPOSE_PEER2_URL=http://localhost:13002 \
pnpm test:e2e:compose

# Tear down
docker compose down -v
```

Files: `test_search_ui.compose.spec.ts`

**Local workflow:**

1. Ensure Docker is running
2. `docker compose up --build --wait -d` — builds images and waits for healthchecks
3. `pnpm test:e2e:compose` — runs Playwright against the compose stack
4. `docker compose down -v` — tears down containers and volumes

**Port mapping (compose defaults):**

| Service        | Container port | Host port (default) | CI override |
| -------------- | -------------- | ------------------- | ----------- |
| peer-1-web     | 3000           | 13000               | 3000        |
| peer-2-web     | 3002           | 13002               | 3002        |
| peer-1-backend | 46815          | 13815               | —           |
| peer-2-backend | 46817          | 13817               | —           |

Override via env vars: `PEER1_WEB_PORT`, `PEER2_WEB_PORT`, `PEER1_BACKEND_PORT`, `PEER2_BACKEND_PORT`.

**Bind-mount directories:**

- `PEER1_SHARED_DIR` (default: `.data/compose-e2e/peer-1-shared`) → mounted as `/shared` in peer-1-backend
- `PEER2_SYNC_DIR` (default: `.data/compose-e2e/peer-2-sync`) → mounted as `/sync` in peer-2-backend

Playwright writes files directly to these directories; backends pick them up via filesystem watchers.

### Tier 5: Process-Layer Peers (no Docker, ~10s)

Three or more real `kinhive-backend` binaries on free ports, driven through the authenticated HTTP API. This is the process layer the three-peer scenarios need, and the closest local equivalent to a release run: no Docker, no in-process test router.

```bash
# Build the binary once, with the light release profile
CARGO_PROFILE_RELEASE_OPT_LEVEL=0 CARGO_PROFILE_RELEASE_DEBUG=line-tables-only \
  CARGO_PROFILE_RELEASE_LTO=off \
  cargo build --release --manifest-path packages/backend/Cargo.toml --bin kinhive-backend

# Run every process-layer scenario
scripts/e2e-peers.sh run all
```

Files: `scripts/e2e-peers.sh`

| Command                  | What it covers                                                                  |
| ------------------------ | ------------------------------------------------------------------------------- |
| `run transitivity`       | A owns a space, B joins read-only, B's re-share stays at the Read ceiling       |
| `run swarm`              | A publishes, B mirrors, C joins both and downloads through the share stack      |
| `run all`                | both scenarios; sizes the run to the peers they need                            |
| `up` / `status` / `down` | leave N peers running for manual poking, then stop them and verify the teardown |

Each peer gets its own data directory, share/mirror root, HTTP port, Iroh UDP port and admin bearer token under one run root (`<root>/peers/<name>/{data,mirror}`). `down` sends SIGTERM, escalates to SIGKILL after `E2E_PEERS_SHUTDOWN_GRACE`, reports how many processes exited and how many still carry the run root in `/proc/<pid>/environ`, then removes the run root — a non-zero survivor or stray count fails the command. `--keep` keeps the run root for inspection, and `E2E_PEERS_BIN` points the harness at a static musl build to exercise the exact binary a hot-patch deploy ships.

## Adding New Tests

### Backend Integration Test

```rust
#[tokio::test]
async fn test_share_join_creates_mirror() {
    let app = setup_test_app().await;

    // Create share
    let created = app.create_share(some_path).await.unwrap();

    // Join share
    let joined = app.join_share(created.id, other_path).await.unwrap();
    assert!(joined.is_subscribed);
}
```

Place in: `packages/backend/tests/api.rs` or `mirror_reconciliation.rs`

Run: `cargo test --manifest-path packages/backend/Cargo.toml --test api -- test_share_join_creates_mirror`

### Frontend Unit Test

```typescript
import { describe, it, expect } from "vitest";
import { render } from "@testing-library/svelte";
import ShareCard from "../ShareCard.tsrx";

describe("ShareCard", () => {
	it("displays share name", () => {
		const { getByText } = render(ShareCard, {
			props: { share: { id: "1", name: "My Share" } },
		});
		expect(getByText("My Share")).toBeTruthy();
	});
});
```

Place in: `packages/web/src/components/ShareCard.test.ts`

Run: `pnpm --filter @kinhive/web test:unit`

### E2E Scenario

```typescript
test("user can share and sync files", async ({ page }) => {
	await page.goto("http://localhost:3001");

	// Create share
	await page.click('button:has-text("Create Share")');
	await page.fill('input[placeholder="Path"]', "/tmp/share");
	await page.click('button:has-text("Confirm")');

	// Assert share created
	await expect(page).toContainText("My Share");
});
```

Place in: `test_search_ui.spec.ts`

Run: `pnpm test:e2e`

## Performance Tips

- **Tier 0 first**: Always run unit tests before integration
- **Fail fast**: Stop on first error during development (`cargo test --fail-fast`)
- **Parallel**: Tests run in parallel by default (Cargo/vitest)
- **Selective**: Don't run E2E for typo fixes—run Tier 0 instead
- **Watch mode**: `cargo watch -x test` or `pnpm vitest watch` for rapid feedback

## Debugging Failed Tests

### Backend Test Failure

```bash
# Run with debug logging
RUST_LOG=debug cargo test --manifest-path packages/backend/Cargo.toml --test api -- --nocapture

# Run single test, print backtrace
RUST_BACKTRACE=1 cargo test --manifest-path packages/backend/Cargo.toml --test api test_name
```

### Frontend Test Failure

```bash
# Run with more verbose output
pnpm --filter @kinhive/web test:unit --reporter=verbose

# Run single test
pnpm --filter @kinhive/web test:unit -- ComponentName
```

### E2E Test Failure

```bash
# Run with headed browser (see what's happening)
HEADED=1 pnpm test:e2e

# Generate trace for debugging
pnpm test:e2e -- --trace on
```

## References

- Main testing flow: [README.md](../README.md#run-tests)
- End-to-end sync flow diagrams: [docs/e2e-sync-flow-diagram.md](./e2e-sync-flow-diagram.md)
- Backend module guidelines: [packages/backend/README.md](../packages/backend/README.md)
- Component tests roadmap: tracked as story cards in the issue backlog
- TDD workflow: Write failing tests before implementation; use SPDD `/spdd-generate` for test-alongside-code generation

## Frontend Testing Patterns

### What Can Be Tested Today

The vitest setup (`environment: "node"`) supports testing pure TypeScript logic:

| Category    | Example Files                                    | What to Test                             |
| ----------- | ------------------------------------------------ | ---------------------------------------- |
| API clients | `api.test.ts`, `api-rest.test.ts`                | Request/response mapping, error handling |
| Utilities   | `formatters.test.ts`, `polling.test.ts`          | Pure functions, timer behavior           |
| Cache logic | `cacheUtils.test.ts`, `mutationPolicies.test.ts` | Invalidation rules, optimistic updates   |
| Mount utils | `mountUtils.test.ts`                             | Path resolution, filtering               |

### Hook Testing Pattern

Ripple hooks (`useShares`, `useMounts`, etc.) export plain functions that return tracked values. Test the logic by mocking `apiDataClient`:

```typescript
import { describe, it, expect, vi } from "vitest";
import { apiDataClient } from "../api-data.ts";

vi.mock("../api-data.ts");

describe("useShares logic", () => {
	it("handles API errors gracefully", async () => {
		vi.mocked(apiDataClient.listShares).mockRejectedValue(new Error("Network"));
		// Test that error state is set correctly
	});
});
```

### What Cannot Be Tested (Yet)

`.tsrx` component rendering requires DOM + Ripple compiler integration in vitest. The project now uses `ripple@0.3.42` with `@tsrx/` tooling (`&[]` syntax):

- No Ripple vitest plugin for compiling `.tsrx` files during tests yet
- No `@testing-library` adapter for Ripple's lazy destructuring syntax

**Workaround:** Use E2E tests (`test_search_ui.spec.ts`) for component-level coverage until Ripple vitest infrastructure is built.

### Naming Conventions

| Pattern               | Location                                                      |
| --------------------- | ------------------------------------------------------------- |
| `*.test.ts`           | Co-located with source: `src/client/utils/formatters.test.ts` |
| `__tests__/*.test.ts` | Subdirectory: `src/client/utils/__tests__/mountUtils.test.ts` |
| `*.spec.ts`           | Root-level E2E: `test_search_ui.spec.ts`                      |
