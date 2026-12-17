# Contributing to Kinhive

Thanks for your interest in improving Kinhive. This guide covers the practical steps; the repository's working rules live in `AGENTS.md` and the SPDD reference in `docs/spdd-workflow-reference.md`.

## Before you start

- Open an issue (or comment on an existing story card) before a large change so the approach can be agreed first. Small fixes and documentation improvements can go straight to a pull request.
- For security problems, do not open a public issue: follow `.github/SECURITY.md` and use GitHub private vulnerability reporting.

## Development setup

### Recommended: dev container

The repository ships a VS Code Dev Container under `.devcontainer/` with Node 26, pnpm, Rust, Docker-outside-of-Docker, Playwright and the language servers preinstalled, so you do not need to match host toolchains by hand.

- VS Code: install the **Dev Containers** extension, open the repository, and run **Dev Containers: Reopen in Container**.
- CLI: `devcontainer up --workspace-folder .`, then `devcontainer exec --workspace-folder . pnpm dev:all`.
- On first create, `.devcontainer/post-create.sh` installs dependencies and Playwright; ports `3000` (web), `3002` (web peer 2), `46815` (backend) and `46817` (backend peer 2) are forwarded automatically.
- Details and troubleshooting: `.devcontainer/README.md`.

### Local setup

Prerequisites (details in `README.md` § Quick Start):

- Node.js 26 (`.nvmrc`)
- pnpm 12.16.1 (`package.json` `packageManager`)
- Rust stable (`rust-toolchain.toml`)
- Docker only for the compose multi-peer tests

```bash
pnpm install
pnpm dev:all
```

Useful checks:

```bash
pnpm test:backend:fast   # Rust unit tests, fast
pnpm test:frontend:unit  # web unit tests
pnpm lint                # eslint
pnpm format:check        # prettier
pnpm check:docs-parity   # README.md / README.pl.md and numbered docs pairing
```

Git hooks are managed by lefthook and installed by `pnpm install` (`prepare` script); do not bypass them with `--no-verify`. Commits in this repository carry SPDD trailers:

```
SPDD: lightweight
SPDD-Reason: <short reason>
Instructions-Read: <files you read>
```

A lightweight change (bug fix, documentation, dependency, tooling) also stages a dated entry in `spdd/review/waivers/` — copy `spdd/template/lightweight-waiver-entry.md` to `YYYY-MM-DD-<kebab-title>.md` and fill in Scope / Why lightweight / Risk check / Follow-up. New features and cross-module changes use the full flow described in `docs/spdd-workflow-reference.md`; a maintainer can point you to the right story card.

## Contributor License Agreement

Before your first pull request can be merged, sign `CLA.md` by commenting on the pull request:

> I have read the CLA Document and I hereby sign the CLA.

The CLA lets the project keep the code open source (relicensing is limited to OSI-approved licenses, never proprietary) while you keep copyright in your contribution. Add "including my previous contributions" if you want the signature to cover earlier contributions too. If you contribute on behalf of an employer, an authorised representative must confirm the agreement in writing on the pull request (or by email to the Maintainers).

## Pull requests

- Branch from `main` and keep the change focused; use the pull request template and fill in what you tested.
- Update both language versions when you change the README (`README.md` and `README.pl.md`) — `pnpm check:docs-parity` checks the pairing.
- CI runs on every pull request: lint, generated artifacts, CodeQL, and the test suites. Required checks must pass before merge.
- Explain what you deliberately left out and why.

## License

By contributing, you agree that your contributions are licensed under the project's terms: `AGPL-3.0-only` for the application and `MIT OR Apache-2.0` for `packages/protocol` (`kinhive-protocol`), subject to the CLA in `CLA.md`.
