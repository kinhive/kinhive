## 2026-11-22 — feat(deploy): hot-patch a stack that is not the read-only production pair

- Scope: `scripts/hot-patch-remote.sh`, `scripts/hot-patch.sh`, `scripts/tests/hot-patch-remote.test.sh`, `docs/10-deployment.md`
- Why lightweight: deploy tooling only — no application code, no spec, no infra. Story #566 spells out the three host-side knobs (`KINHIVE_COMPOSE_FILE`, `KINHIVE_DOCKER`, `KINHIVE_ALLOW_TAG_BASE`) and their edge cases; the new test file pins all five verification cases plus the unchanged digest path against an argv-recording docker stub.
- Risk check: the defaults are unchanged — same compose file name, a bare `docker`, the digest-only base and the same refusal. The tag path exists only under an explicit `KINHIVE_ALLOW_TAG_BASE=1`, refuses `:latest` and requires the image to be present on the host; the hot-patch stays the last writer of `.env` and `deploy-state.json` is untouched.
- Follow-up: none.
