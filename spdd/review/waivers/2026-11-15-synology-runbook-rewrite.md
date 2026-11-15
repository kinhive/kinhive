## 2026-11-15 — docs(synology): rewrite the NAS runbook against the measured hardware

- Scope: `docs/11-synology-deployment.md` (networking shape, data-volume discovery, docker
  invocation, registry-login prerequisite, `WEB_HOST` per shape, TLS postures, the non-root
  paragraph, the verification checklist, Route A vs Route B), this entry.
- Why lightweight: docs-only rewrite of one guide from a recorded verification verdict. No code,
  Dockerfile, compose file, spec or API change; the runbook's claims are re-anchored to what the
  hardware was measured doing instead of what DSM was expected to do.
- Risk check: the only executable artifacts touched are prose and a compose block a reader copies.
  `prettier --check` and `bash scripts/check-spec-links.sh` both exit 0; the two spec references the
  guide keeps (`specs/watcher-behavior.md` § "Read-Only Source Roots",
  `specs/operator-auth.md` § "Network Binding") resolve to real headings. Every command in the
  checklist was executed on the NAS while writing the guide. No infrastructure identifiers: the
  guide uses `<volume>`, `<nas>`, `<user>`, `<github-user>` placeholders and only compose-default
  ports.
- Follow-up: the backend and web images still run as uid 0 (no `USER` in either Dockerfile); the
  guide states that as fact. Making the images non-root is a product change and stays out of this
  card. Route A (the `Container Manager` project UI) remains unverified on this box.
