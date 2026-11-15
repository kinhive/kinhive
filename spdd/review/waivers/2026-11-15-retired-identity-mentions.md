## 2026-11-15 — chore(identity): drop the retired project name from live docs and templates

- Scope: `.devcontainer/README.md` (the EACCES example and the manual `chown` recovery line),
  `infra/roles/kinhive/templates/env.j2` and `infra/roles/proxy/templates/Caddyfile.j2` (first-line
  `# Managed by Ansible (…)` header), this entry.
- Why lightweight: text-only correction of a product name left behind by the rename. Four lines
  change and no code, compose file, spec, API or rendered-output byte changes: both templates render
  identically to `origin/main` apart from the header comment (verified by rendering the old and new
  source with the same context and diffing line by line).
- Risk check: `git grep -in 'kinhive\|kinhive\|shinv1' -- .devcontainer/ infra/` exits 1 (no
  matches) and `prettier --check .devcontainer/README.md` exits 0. The devcontainer volumes are
  already `kinhive-*`, so `/workspaces/kinhive/...` is the path the example describes. Historical
  references stay untouched by design: `AGENTS.md` keeps the legacy name searchable,
  `kinhive-review-2026-10` is an external audit identifier, and the `spdd/` artifacts are dated
  citations.
- Follow-up: none. The issue moves to `state:implemented` with `verify:tooling`; a Verify card owns
  `state:done`.
