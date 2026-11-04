## 2026-11-04 — fix(announce): scope content announcements to the announced Space

- Scope: `packages/backend/src/domain/trust_reducer.rs` (`can_announce_to_space`,
  `has_space_grant`, the announcement exception on `effective_caps`),
  `packages/backend/src/protocol/content_announce.rs` (`eligible_announce_targets`,
  `holds_space_grant`, the receiving-side gate in `ContentAnnounceHandler`),
  `packages/backend/src/store/projection_cache.rs` (`list_trust_grants_to`),
  `packages/backend/src/lib.rs` and `packages/backend/tests/common/test_download_cluster.rs`
  (handler wiring), `packages/backend/tests/multi_source_download.rs`
  (`wildcard_announce_never_reaches_non_member`),
  `packages/backend/tests/multi_peer_download.rs` (`announcement_for_unjoined_space_is_ignored`,
  `wildcard_grant_does_not_admit_foreign_announcements`),
  `specs/sync-reconciliation.md` (FETCH-003), `specs/authorization.md` (§ "Wildcard Trust").
- Why lightweight: hardening fix for a latent trust-scoping defect, not a feature. Announcements
  were selected and accepted through the wildcard-inclusive capability view, so a `"*"` grant would
  have admitted a peer to every Space's announcements. The policy outcome for every shipped flow is
  unchanged — no product path creates a `"*"` grant — and the change moves which grant a lookup
  reads. No new protocol surface, API, schema, event or wire variant.
- Risk check: both halves fail closed. The sender no longer advertises `(space, hashes)` to a peer
  whose only announce capability is a wildcard grant, and the receiver drops an announcement for a
  Space it holds no grant in (either direction) instead of registering the sender as a provider; a
  trust-store error drops the announcement rather than registering it. Cost on the receive path is
  two trust-cache reads per announcement — a prefix range over `trust_state_cache` for the outgoing
  direction and a suffix match for the inbound one — against none before, on a table that holds one
  row per (granter, grantee) stream; announcements are batched per Space and the registry is rebuilt
  from projected grants every sync cycle. The positive path is asserted in the same tests: a peer
  holding the grant for the announced Space still receives it, and the receiver still registers it.
- Gates: `cargo fmt --all --check`; `cargo clippy --tests -- -D warnings`;
  `cargo nextest run --lib --test multi_source_download --test multi_peer_download` (213/213);
  full `pnpm test:backend` (535 passed, 10 skipped); `pnpm check:spec-links`; `prettier --check` on
  both amended specs.
- Follow-up: F1 (cross-namespace metadata disclosure) stays a separate defect; `Serve` as an
  explicit opt-in (P-CAP-14) belongs to the manifest-protocol work.
