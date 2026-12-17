## 2026-12-17 — docs: add SECURITY.md with vulnerability reporting policy

- Scope: `.github/SECURITY.md`
- Why lightweight: docs-only file giving the public repository a security policy that points at GitHub private vulnerability reporting; no product code, spec or API touched.
- Risk check: no links or addresses beyond the public GitHub advisories form; supported-version and scope wording match how the project is distributed (main branch and images built from it).
- Follow-up: enable private vulnerability reporting in repository settings (owner action).
