## 2026-11-04 — docs(specs): record the downstream-visibility rule as Not met

- Scope: `specs/authorization.md` (AUTH-031 in § "Re-Share Transitivity", TRUST-005 in § "Trust API
  Contract", TRUST-006 replacing the unnumbered Discovery Rule guarantee),
  `spdd/analysis/GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md` (open question 2
  closed, knowledge gap resolved, ready-for-canvas checklist, linked work items).
- Why lightweight: documentation only — no source, test, API, event or wire change. The three
  statements record an owner decision (2026-11-04: visibility rests only on a grant naming the
  Space, wildcards are retired) and the current status of an invariant the code does not meet
  yet, so there is no implementation contract to author.
- Risk check: the spec gains three IDs and binds no test — AUTH-031, TRUST-005 and TRUST-006 all
  carry **Not met:**, which is the case `scripts/check-spec-ids.sh` exempts from the citation
  gate. AUTH-031 and TRUST-006 assert nothing new about the code; they name the three channels
  that currently carry a downstream peer's identity past the owner (blob requests name no Space,
  docs sync has no per-Space admission gate, one gossip topic per Space whose HyParView forwards
  `Join`). TRUST-005 states the target rule for wildcard removal (#306) and changes no code path.
  FETCH-003, its tests and `can_discover` self-disclosure semantics are untouched.
- Gates: `pnpm check:spec-links` (exit 0) and `pnpm exec prettier --write`/`--check` on both files
  (no reformat needed, check clean).
- Follow-up: #304 (blob requests bind no Space) and #306 (retire wildcard grants) track two
  blockers; docs-sync admission and the shared gossip topic have no story yet. AUTH-031 stays
  Not met until all three close, and no test is to be bound to it before then.
