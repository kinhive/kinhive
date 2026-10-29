# User Story 19: Triage and Remediate Dependabot Security Alerts

## Status

- State: Partial
- Readiness: minimatch resolved via bash-language-server 5.8.1 (Story 22 dropped the override). All five hickory-family alerts are state `fixed` on GitHub — the dependency left the tree with the Story 67 iroh 1.4.x upgrade (`Cargo.lock` carries no hickory entries; #33/#34 marked fixed 2026-05-10, #79–#81 on 2026-10-21). Two alerts remain open and upstream-blocked with risk acceptance (dev-only transitive deps of `bash-language-server`): braces (GHSA-vfj7-8cjw-p6xm, no patched version as of 2026-10-22) and zod (GHSA-mrhx-c7xc-m3w5, `zod@3.25.76`, vulnerable `< 4.6.6`, first patched version 4.6.6 with no 3.x patch). Close-out left: dismissing the resolved alerts on GitHub (manual UI action).
- Priority: Low (no production-exploitable vulnerabilities; all are transitive dependencies)

## Story

As a maintainer,
I want to track and remediate open Dependabot security alerts,
so that known vulnerabilities in transitive dependencies are addressed or explicitly accepted.

## Current Alerts (as of 2026-10-29)

### npm: minimatch ReDoS (3 alerts, all High severity — resolved)

| Alert | CVE            | Summary                                                  |
| ----- | -------------- | -------------------------------------------------------- |
| #35   | CVE-2026-26996 | ReDoS via repeated wildcards (patched in 10.2.1)         |
| #36   | CVE-2026-27904 | ReDoS via nested `*()` extglobs (patched in 10.2.3)      |
| #37   | CVE-2026-27903 | ReDoS via multiple GLOBSTAR segments (patched in 10.2.3) |

**Dependency chain**: `bash-language-server` (devDependency) → `editorconfig@2.0.1` → `minimatch@10.0.1`

**Relevance: Low**

- `bash-language-server` is a devDependency only — not shipped in production Docker images
- ReDoS requires processing untrusted glob patterns; a language server processes local project files
- The workspace already has `minimatch@10.2.5` for other dependents; only `bash-language-server` pulls the old version
- **Remediation**: Update `bash-language-server` to a version that depends on `minimatch>=10.2.3`, or add `pnpm.overrides` for `minimatch`
- **Resolved**: `bash-language-server` 5.8.1 ships a patched minimatch (Story 22 dropped the temporary override)

### Rust: hickory DoS (5 alerts — resolved)

| Alert | GHSA                | Package          | Summary                                                                         | Status                     |
| ----- | ------------------- | ---------------- | ------------------------------------------------------------------------------- | -------------------------- |
| #33   | GHSA-3v94-mw7p-v465 | hickory-net      | NSEC3 unbounded loop on cross-zone responses                                    | fixed (GitHub, 2026-05-10) |
| #34   | GHSA-q2qq-hmj6-3wpp | hickory-proto    | O(n²) name compression CPU exhaustion                                           | fixed (GitHub, 2026-05-10) |
| #79   | GHSA-5j98-2g5x-46v6 | hickory-resolver | `lookup()`/`lookup_ip()` obscure DNSSEC validation failures                     | fixed (GitHub, 2026-10-21) |
| #80   | GHSA-6w6g-hm98-mhgm | hickory-resolver | Unbounded TC-retry loop in `NameServerPool::try_send` (resource-exhaustion DoS) | fixed (GitHub, 2026-10-21) |
| #81   | GHSA-6f2x-v7q7-m7m5 | hickory-resolver | Follows irrelevant CNAME records                                                | fixed (GitHub, 2026-10-21) |

**Dependency chain (historical)**: `iroh@0.98.2` → `hickory-resolver@0.26.0-beta.4` → `hickory-proto@0.26.0-beta.4` / `hickory-net@0.26.0-beta.4`

**Relevance: none (resolved)**

- The dependency is gone: the Story 67 iroh 1.4.x upgrade removed hickory from the tree entirely —
  `Cargo.lock` carries no hickory entries.
- GitHub reports all five alerts as `fixed` (#33/#34 on 2026-05-10, the hickory-resolver trio on
  2026-10-21).
- No further monitoring needed; nothing to bump.

### npm: braces stack-exhaustion DoS (1 alert, High — open, upstream-blocked)

| Alert | GHSA                | Summary                                                              |
| ----- | ------------------- | -------------------------------------------------------------------- |
| #93   | GHSA-vfj7-8cjw-p6xm | DoS via deeply nested patterns (vulnerable `<= 3.0.3`; no patch yet) |

**Dependency chain**: `bash-language-server` (devDependency) → `fast-glob` → `micromatch` → `braces@3.0.3`

**Relevance: Low**

- `braces` is a transitive devDependency — not shipped in production Docker images.
- `first_patched_version` is null (no fix published as of 2026-10-22).
- **Remediation**: none available; wait for an upstream `braces` release, then bump via Story 2's safe-update process.

### npm: zod memory exhaustion (1 alert, High — open, upstream-blocked)

| Alert | GHSA                | CVE            | Summary                                                                   |
| ----- | ------------------- | -------------- | ------------------------------------------------------------------------- |
| #103  | GHSA-mrhx-c7xc-m3w5 | CVE-2023-54404 | Zod can exhaust memory while validating oversized constrained collections |

**Dependency chain**: `bash-language-server` (devDependency) → `zod@3.25.76`

**Relevance: Low**

- `zod` is a transitive development dependency of `bash-language-server` — not shipped in production Docker images.
- Vulnerable range is `< 4.6.6`; the first patched version is `4.6.6` and no 3.x patch exists, while `bash-language-server` pins the 3.x line — upstream-blocked like `braces`.
- **Remediation**: wait for an upstream `bash-language-server` release carrying a patched zod, then bump via Story 2's safe-update process.

## Acceptance Criteria

- [x] minimatch alerts resolved (originally via `pnpm.overrides`; the override was dropped in Story 22 when `bash-language-server` 5.8.1 brought a patched minimatch)
- [x] hickory alerts resolved — the Story 67 iroh 1.4.x upgrade removed hickory from the tree (`Cargo.lock` has no hickory entries) and GitHub reports all five alerts `fixed`
- [ ] All resolved alerts dismissed on GitHub with rationale (requires manual GitHub UI action)
- [x] Remaining unresolvable alerts documented with risk acceptance (braces and zod — blocked on upstream)

## Phases

### Phase 1: minimatch override (quick)

- Add `pnpm.overrides` entry: `"minimatch": ">=10.2.3"` to root `package.json`
- Verify `pnpm install` resolves cleanly and dev tooling still works
- Dismiss GitHub alerts #35, #36, #37

### Phase 2: hickory monitoring (resolved)

- Resolved by the Story 67 iroh 1.4.x upgrade: hickory left the dependency tree and all five
  hickory-family alerts are `fixed` on GitHub.
- Consider adding `cargo audit` to CI as an early warning

## Scope Out

- Adding `cargo audit` / `pnpm audit` to CI (could be a separate story)
- Upgrading Iroh itself (major version bumps tracked in Story 2)
