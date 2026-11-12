## 2026-11-12 — docs(spdd): define `In Progress` as an evidence-held lease

- Scope: `AGENTS.md` (SPDD section, three lines after the `needs:decision` rule), `docs/spdd-workflow-reference.md` § "Story states and transitions" (new subsection `In Progress` is a lease, not a bookmark).
- Why lightweight: process documentation only. The state table already listed `In Progress`; nothing said who sets it, when it is cleared, or what happens to a claim nobody carded, so the label was used for long-running stories and skipped for everything carded by the queue. No code, schema, API or behaviour change.
- Risk check: the only consumers of this text are humans and the queue drainer's prompt (which lives outside the repo, in `<data-dir>/cron/jobs.json`, and was updated in the same change). No test or build reads `AGENTS.md`; `prettier --check` is the only gate that applies to these two files.
- Follow-up: the drainer gate (`<data-dir>/scripts/queue-drainer.py`) implements the lease — `LEASE` output, `LEASE_HOURS = 48`, initiatives exempt — and is covered by `<data-dir>/scripts/tests/test-tracker-drainer-lease.py`. Both live in a private repo, not here.
