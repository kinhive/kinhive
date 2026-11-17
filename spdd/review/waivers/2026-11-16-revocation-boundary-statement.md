## 2026-11-16 — docs(specs) + feat(web): state the revocation boundary and pin it (#503)

- Scope: `specs/authorization.md` (new § "Revocation Boundary" carrying AUTH-042, one cross-reference
  in § "Peer Revocation" and one in § "Per-Share Peer Revocation", Contents entry),
  `specs/invariants.md` (regenerated row), `packages/web/src/client/components/RevokeScopeNote.tsrx`
  (new) rendered from `SharePeerList`, `PeersTab` and `ShareTicketsPanel`, `en.mts` / `pl.mts`
  (`people.revokeScope`), `packages/backend/tests/revocation_transport.rs` (one new test).
- Why lightweight: no product behaviour changes. AUTH-042 states what the shipped gates already do
  (`git diff origin/main -- packages/backend/src/protocol packages/backend/src/startup.rs` is empty;
  there is no trust event on any wire path and no denial channel to add), the UI change is one
  sentence beside an existing control, and the test pins the current outcome — a refused fetch
  recorded as `ContentFetchFailed` plus a surviving trust row on the revoked side — so a future
  change that silently makes revocation bilateral fails it. There is no new module, API shape or
  reconciliation logic to analyse, and the target-protocol answer is already decided in the issue.
- Review follow-up: owner review on the AUTH-042 row noted that "never transmitted" is an
  implementation choice, not a prohibition; the statement and section now say so explicitly and a
  future notice channel is permitted as long as enforcement does not depend on it.
- Risk check: `bash scripts/check-spec-links.sh` exits 0 (193 IDs, 0 findings, index green);
  `cargo nextest run --workspace --test-threads 2` passes (753 tests, the known
  `stalled_sync_round_does_not_wedge_a_joined_space` hang excluded); the web unit suite is green
  (410 tests, i18n parity included) and `pnpm build:web` exits 0.
- Follow-up: none for this card. Inbound rate limiting is #504; the docs-sync admission gate named in
  AUTH-042 has no card yet.
