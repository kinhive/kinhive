# Opus burndown audit batch — 2026-10-31

**Status:** batch 1, proposals only. No code changed, no story numbers claimed.

## What this is

On 2026-10-31 the remaining Copilot premium quota was spent on twelve bounded
analysis sessions against this repository. Each session got one narrow question,
read the repo read-only, and wrote a report. Six of those reports are published
here; this file is the index and the honest account of what survived checking.

The sessions ran before the process was grounded properly, so the batch is a mix.
Two early reports were written from an older transcript rather than from HEAD and
described problems HEAD had already fixed. They are named below and deliberately
NOT published — quoting them later would re-open solved work.

## Published reports

| Report                                                                                                                    | Question it answers                                                                                          | Evidence strength                                                                      |
| ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| [Cedar and AuthHook security review](burndown-audit-2026-10-31/[Analysis]-cedar-authhook-security-review.md)              | Where can the capability policy be wider than intended, and which emitter call sites bypass strict emission? | Read from HEAD at `6580bf6`; findings carry `file:line` and a proposed test each       |
| [Concurrency: read sync and watchers](burndown-audit-2026-10-31/[Analysis]-concurrency-readsync-and-watchers.md)          | Can two read-sync loops or two watchers overlap for one document, and what happens to them at shutdown?      | Read from HEAD; a patch sketch is proposed separately                                  |
| [Query and index audit of tickets.sqlite3](burndown-audit-2026-10-31/[Analysis]-query-and-index-audit-tickets-sqlite3.md) | Which request paths scan more than they need, and which indexes earn their write cost?                       | Read from HEAD; N+1 shapes proven at `file:line`                                       |
| [Numbered migrations for mirror_state.sqlite3](burndown-audit-2026-10-31/[Analysis]-mirror-state-numbered-migrations.md)  | How does a schema change reach an existing mirror database?                                                  | Read from HEAD through the GitHub API; schema mechanism compared with the ticket store |
| [Dependency and upgrade risk plan](burndown-audit-2026-10-31/[Analysis]-dependency-and-upgrade-risk-plan.md)              | In what order can the dependency surface move, and what gates each step?                                     | Read from HEAD manifests; ordering is a proposal, not a test result                    |
| [Story backlog candidates](burndown-audit-2026-10-31/[Analysis]-story-backlog-candidates.md)                              | Which of the findings are worth a card, and what would each card contain?                                    | Derived from the reports above; numbers not claimed                                    |

## What was discarded, and why

| Report                                                            | Why it is not here                                                                                                                                                                                                                   |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Prod web → backend proxy bug                                      | Already fixed at HEAD. `docker-compose.prod.yml:58` sets a single host, `server.mts:60` validates it with `parseBackendStatsHost`, `server.test.mts:227` covers it, and the Ansible verify step probes `/api/nodeInfo` expecting 401 |
| SIGTERM graceful shutdown                                         | Already implemented. `lib.rs:784-798` selects on SIGINT and SIGTERM. The genuine remainder — no deadline on the serve-task join (`lib.rs:768-774`) or on `handles.close()` (`:777`) — is a separate item, not this report            |
| Startup-ordering test, ALPN wire formats, spec-vs-code rounds 1-2 | Written from the October 25 transcript after the sessions failed to read the tree; anchors could not be checked against HEAD                                                                                                         |
| Ops runbook draft                                                 | Withheld: it quotes deployment specifics that must not enter a repository artifact                                                                                                                                                   |

## How to use this

- Each report ends with what it did NOT cover. Treat that list as the boundary of the claim.
- The backlog report proposes cards only. Story numbers come from
  `scripts/spdd-next-story.sh` when a card is actually created; nothing here claims one.
- Patch sketches are not part of this batch except where a companion PR exists. Every
  sketch needs re-anchoring against HEAD and the repository's own gates before it is applied.

## Limits of the batch

- Twelve sessions of roughly six minutes each: depth is bounded, and anything requiring a
  build, a test run or a deployed host was out of scope by construction.
- The analysis is model-written. Every `file:line` here was re-read against the tree before
  publishing, but a claim can still be wrong in its reasoning while right in its citation —
  treat severity rankings as arguments to check, not as measurements.
