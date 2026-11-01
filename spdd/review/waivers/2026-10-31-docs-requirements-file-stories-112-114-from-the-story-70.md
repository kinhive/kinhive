## 2026-10-31 — docs(requirements): file Stories 112-114 from the Story 70 findings

- Scope: requirements/[User-story-112]provider-attribution-on-the-share-path.md, requirements/[User-story-113]one-invite-admits-many-peers.md, requirements/[User-story-114]revocation-cascades-to-reshared-access.md, requirements/[User-story-70]three-peer-scenario-tests.md (Findings now name the card that tracks each item), requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Requirements-only cards answering the owner's PR #122 review question about follow-up stories. Each records a measured finding from the three-peer scenarios and the decision it needs; no code, API, schema or policy change, and `specs/` is untouched.
- Risk check: Zero runtime impact. The two new statement-level decisions are marked as needing an owner pick (provider attribution direction, invite claim bound), so no implementation can start off an unapproved card; Stories 54, 57, 79 and 13 are cross-referenced so the overlapping scope stays visible.
- Follow-up: none.
