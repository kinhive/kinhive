## 2026-10-30 — docs(specs): Night 3 conformance audit truth fixes + Stories 106-109

- Scope: specs/space-identity.md, specs/ticket-lifecycle.md, specs/sync-reconciliation.md, specs/authorization.md, specs/ui-components.md, specs/watcher-behavior.md, packages/backend/src/fs/README.md, requirements/[User-story-106..109]*.md, requirements/README.md (regenerated), spdd/review/lightweight-waiver.md (this entry).
- Why lightweight: Docs-only — spec text corrected to the current code (removal cascade, constraint wire shape, polling interval, progress field names, UI hook join format, dead heading refs, stale notes) and four Defined/Blocked story cards; no code change.
- Risk check: Every corrected statement was checked against the code path cited in the audit report (tracker task); `check-spec-ids.sh` unchanged (AUTH-014 still uncited, Story 107).
- Follow-up: Stories 106-108 ready; Story 109 awaits the owner's variant pick.
