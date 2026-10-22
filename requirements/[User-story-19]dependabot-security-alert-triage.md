# User Story 19: Triage and Remediate Dependabot Security Alerts

## Status

- State: Partial
- Readiness: minimatch resolved via bash-language-server 5.8.1 (Story 22 dropped the override); hickory blocked on Iroh upstream; braces (GHSA-vfj7-8cjw-p6xm) has no patched version yet — risk-accepted (dev-only transitive dep)
- Priority: Low (no production-exploitable vulnerabilities; all are transitive dependencies)

## Story

As a maintainer,
I want to track and remediate open Dependabot security alerts,
so that known vulnerabilities in transitive dependencies are addressed or explicitly accepted.

## Current Alerts (as of 2026-05-09)

### npm: minimatch ReDoS (3 alerts, all High severity)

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

### Rust: hickory-proto / hickory-net DoS (2 alerts, Medium + High)

| Alert | CVE | Package       | Summary                                                          |
| ----- | --- | ------------- | ---------------------------------------------------------------- |
| #33   | —   | hickory-net   | NSEC3 unbounded loop on cross-zone responses (patched in 0.26.1) |
| #34   | —   | hickory-proto | O(n²) name compression CPU exhaustion (patched in 0.26.1)        |

**Dependency chain**: `iroh@0.98.2` → `hickory-resolver@0.26.0-beta.4` → `hickory-proto@0.26.0-beta.4` / `hickory-net@0.26.0-beta.4`

**Relevance: Medium (blocked on upstream)**

- Iroh uses hickory for DNS resolution during peer discovery
- Exploitation requires malicious DNS responses — unlikely in normal P2P operation but possible if an attacker controls DNS infrastructure
- The vulnerable version is `0.26.0-beta.4` (pre-release pinned by Iroh); patch is `0.26.1` (stable)
- **Cannot fix directly** — Iroh pins this version. Fix requires Iroh to upgrade hickory
- **Remediation**: Monitor Iroh releases for hickory upgrade. When Iroh updates, bump via Story 2's safe-update process

### npm: braces stack-exhaustion DoS (1 alert, High)

| Alert | GHSA                | Summary                                                              |
| ----- | ------------------- | -------------------------------------------------------------------- |
| #93   | GHSA-vfj7-8cjw-p6xm | DoS via deeply nested patterns (vulnerable `<= 3.0.3`; no patch yet) |

**Dependency chain**: `bash-language-server` (devDependency) → `fast-glob` → `micromatch` → `braces@3.0.3`

**Relevance: Low**

- `braces` is a transitive devDependency — not shipped in production Docker images.
- `first_patched_version` is null (no fix published as of 2026-10-22).
- **Remediation**: none available; wait for an upstream `braces` release, then bump via Story 2's safe-update process.

## Acceptance Criteria

- [x] minimatch alerts resolved (pnpm.overrides in root package.json: `minimatch@<10.2.3` → `>=10.2.3`)
- [ ] hickory alerts tracked; Iroh upstream monitored for fix
- [ ] All resolved alerts dismissed on GitHub with rationale (requires manual GitHub UI action)
- [x] Remaining unresolvable alerts documented with risk acceptance (hickory — blocked on Iroh)

## Phases

### Phase 1: minimatch override (quick)

- Add `pnpm.overrides` entry: `"minimatch": ">=10.2.3"` to root `package.json`
- Verify `pnpm install` resolves cleanly and dev tooling still works
- Dismiss GitHub alerts #35, #36, #37

### Phase 2: hickory monitoring (deferred)

- No direct action possible — blocked on Iroh upstream
- Monitor: [iroh releases](https://github.com/n0-computer/iroh/releases) for hickory dependency bump
- When available, apply via Story 2's Phase 1 safe-update process
- Consider adding `cargo audit` to CI as an early warning

## Scope Out

- Adding `cargo audit` / `pnpm audit` to CI (could be a separate story)
- Upgrading Iroh itself (major version bumps tracked in Story 2)
