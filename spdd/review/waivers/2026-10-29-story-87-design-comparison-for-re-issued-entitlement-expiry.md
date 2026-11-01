## 2026-10-29 — Story 87: design comparison for re-issued entitlement expiry

- Scope: requirements/[User-story-87]reissued-entitlement-expiry-projection.md
- Why lightweight: Requirements-only — the design comparison and recommendation for the two fix variants, recorded on the story card at the owner's request. No runtime code changes and no variant chosen.
- Risk check: Zero runtime impact. Pure documentation; the failing repro tests pin the defect behavior and are held back with the fix so no red tests land on master.
- Follow-up: The owner picks the variant (A per-entitlement window vs B ticket window reset on re-issue); implementation follows as a full-SPDD change and unblocks Story 13 AC2.
