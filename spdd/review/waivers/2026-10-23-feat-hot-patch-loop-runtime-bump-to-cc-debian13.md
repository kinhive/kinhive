## 2026-10-23 — feat: hot-patch loop + runtime bump to cc-debian13

- Scope: packages/backend/Dockerfile, scripts/hot-patch.sh, docs/10-deployment.md
- Why lightweight: Tooling + deploy-iteration change. The new script is a development-only loop (build a static musl binary, docker cp into the running container, restart, verify; CI images stay the source of truth) and the runtime base bump (distroless cc-debian12 to cc-debian13) keeps the container current. No application code changes.
- Risk check: The backend binary links only libc + libgcc (verified with ldd) — both present in cc-debian13. The script is additive and never runs in CI or production deploys; the Ansible playbook path is untouched.
- Follow-up: none.
