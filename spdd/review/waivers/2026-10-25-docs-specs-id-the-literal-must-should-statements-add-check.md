## 2026-10-25 — docs(specs): ID the literal MUST/SHOULD statements + add check-spec-ids.sh (Story 92 step 1+3)

- Scope: specs/authorization.md, specs/space-identity.md, scripts/check-spec-ids.sh (new)
- Why lightweight: Docs + tooling only (Story 92 migration steps 1 and 3 for the literal-RFC-keyword set). Adds stable IDs to the 5 literal MUST/MUST NOT statements (AUTH-001/002, SPACE-001/002/003) and an audit-only `check-spec-ids.sh` that reports ID coverage. No behavior change — labels only.
- Risk check: `./scripts/check-spec-ids.sh` reports 7/7 literal statements ID'd (5 new + WEBPROXY-001/002), 0 unbound. Block-based detection verified against multi-line statements. Declarative statements remain for the audit walk (Story 92).
