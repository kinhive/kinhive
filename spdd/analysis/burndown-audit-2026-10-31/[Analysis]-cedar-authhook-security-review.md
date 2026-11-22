# Cedar + AuthHook security review (HEAD of kinhive, packages/backend)

Scope: `cedar/schema.cedarschema.json`, `src/domain/ticket_policy.rs`, `src/auth.rs` (Open vs Strict), call sites of policy evaluation, and the non-strict `emit`/`emit_one` paths. All paths below are relative to `packages/backend/`.

## Findings (ranked)

### 1. HIGH — Open mode (the default) makes revocation non-enforcing at the transport layer

Evidence:

- `src/lib.rs:726-729`: anything other than `IROH_PEER_WHITELIST=strict` → `AuthMode::Open`.
- `src/auth.rs:210-215`: in Open mode every peer on DOCS/BLOBS/GOSSIP ALPNs is accepted; the whitelist and the grant-store check (`auth.rs:228-246`) are skipped entirely.
- Revocation paths only call `disconnect_peer` (`src/handlers/tickets.rs:142`, `src/services/peer_service.rs:133,221,473`), which closes current connections (`auth.rs:128-147`) but nothing prevents an immediate reconnect.
- <!-- prettier-ignore -->
  The iroh-docs ticket capability (namespace id / secret) is retained by the revoked peer, so docs sync resumes after reconnect. The `auth.rs:9-11` claim that iroh-docs is "the real security boundary" doesn't hold for revocation, because iroh-docs can't tell revoked holders apart from valid ones.
  Impact: a revoked or expired grantee keeps read access (and write access, for Write tickets) to the share by reconnecting. Blobs are partly covered by the per-request `check_blob_access` (`src/blob_auth.rs:409-418`). Docs and gossip are not covered.
  Fix direction: in Open mode, still reject peers that have a `revoked` peer state, or that have had grants but none are active now (a denylist rather than an allowlist). Or make the strict grant check the default once `entitlement_claim.rs:321` populates both sides (see #6).
  Tests to add (`tests/auth_hook.rs`):
- `open_mode_rejects_peer_after_revocation`: Open hook + grant store; peer connects OK; revoke the grant and call `disconnect_peer`; the reconnect on DOCS_ALPN must be `Reject{403}`. This fails at HEAD.
- `open_mode_reconnect_after_disconnect_peer_is_blocked_for_revoked_peer` (same scenario on GOSSIP_ALPN).

### 2. MEDIUM — Fail-open when `cedar_policy` is `None` (deny-by-default hole)

Evidence (each skips Cedar and permits when the policy is absent):

- `src/handlers/join_pipeline.rs:110` `if let Some(ref cedar_text) = record.cedar_policy { … }` (ticket join).
- `src/handlers/join_pipeline.rs:179` same for entitlement join.
- `src/protocol/entitlement_claim.rs:230` same for the remote claim (network-reachable path).
- `src/services/peer_service.rs:320-335`: `None` → `all_expired = false` (the grant never expires).
- <!-- prettier-ignore -->
  `src/services/share_service.rs:743-755`: explicit `// No Cedar policy means unconditionally allowed. return true;`. `StoredEntitlement.cedar_policy` is `Option<String>`. The current writers always set `Some` (`share_service.rs:1196`, `projection_cache.rs:584`). However, any row or event replay or migration that lacks it gets unlimited, non-expiring access.
  Fix: treat `None` as deny, or regenerate from constraints. Never treat it as allow.
  Tests to add:
- `join_pipeline_denies_ticket_without_cedar_policy` (record with `cedar_policy: None` → 403).
- `entitlement_claim_denies_when_policy_missing` (`tests/claim_security.rs`).
- `is_share_still_authorized_false_when_policy_missing` (share_service).

### 3. MEDIUM — Remote entitlement claim ignores the ticket-level policy and `ConstraintsUpdated`

Evidence:

- `src/protocol/entitlement_claim.rs:230-246` evaluates only `ent.cedar_policy`. `issued.cedar_policy` is never evaluated on this path (the only `evaluate_join` call is `join_pipeline.rs:125`).
- <!-- prettier-ignore -->
  `src/store/projection_cache.rs:636-646`: `ConstraintsUpdated` regenerates only `ticket.cedar_policy`. Entitlement policies generated at creation (`projection_cache.rs:584-589`, `share_service.rs:1196`) are left stale.
  Impact: lowering a ticket's `MaxUses` (an owner tightening access) isn't enforced against remote claims. Every pre-minted pending entitlement can still be claimed. This is an over-wide permit relative to owner intent.
  Fix: in `EntitlementClaimHandler`, also evaluate `issued.cedar_policy` with `use_count = projected_consumer_count` (skipping it when `already_bound`). Or regenerate or revoke surplus entitlements on `ConstraintsUpdated`.
  Test to add: `remote_claim_respects_lowered_max_uses`. Issue a ticket with max 3 and 3 entitlements, apply `ConstraintsUpdated{new_max_uses: Some(1)}`, claim entitlement #1 from node A (ok), then entitlement #2 from node B. The second claim must be denied.

### 4. LOW — Cedar policy text built by string interpolation (latent injection)

<!-- prettier-ignore -->
Evidence: `src/domain/ticket_policy.rs:202-209, 216-222, 258-265, 270-276` use `format!` with `principal == Kinhive::Ticket::"{ticket_id}"` and `resource == Kinhive::Share::"{share_id}"`. Nothing is escaped. These inputs aren't exploitable at HEAD: `ticket_id` = `ticket-{seq}` (`store/ticket_store.rs:265-267`), entitlement ids are UUIDv4 (`share_service.rs:1195`), and `share_id` is validated via `NamespaceId::from_str` (`share_service.rs:1225`). `projection_cache.rs:642` regenerates from event-sourced `ticket.id`/`share_id`, though, and a value containing `"` followed by `) when { true }; permit(principal,action,resource` would make the permit unconditional for everyone.
Fix: build the policy with `cedar_policy::Policy`/templates and `EntityUid` values, or reject ids that don't match `^[A-Za-z0-9_-]+$` in `generate_*`.
Test to add: `generate_permit_policy_rejects_or_escapes_quote_in_ids`. Use `share_id = "x\") when {true}; permit(principal,action,resource) when {true"`. Evaluating with a _different_ ticket principal must not be `allowed`.

### 5. LOW — Cedar schema does not constrain what the policies can grant

<!-- prettier-ignore -->
Evidence: `cedar/schema.cedarschema.json:1-43`. The schema has a single `Join` action, and principal `Ticket`/`Entitlement` attributes (`mode`, `shareId`, `maxUses`) are never populated: `Entities::empty()` is used at `ticket_policy.rs:376,476`. Policies are never validated against the schema with `Validator` (it's only used for `Request::new` at lines 366/466). A malformed or over-wide stored policy, for example `permit(principal, action, resource);` from a corrupted row, parses and grants every principal. The only scoping is the principal==/resource== equality in the generated text.
Fix: on evaluation, assert the parsed `PolicySet` contains only policies whose principal and resource scopes are `==` the requested UIDs. Also run `cedar_policy::Validator` in strict mode on load.
Test to add: `evaluate_join_rejects_unscoped_policy`. Pass `"permit(principal, action, resource);"` to `evaluate_join`; it must return `allowed == false`.

### 6. LOW — Numeric edge cases in policy generation (fail-closed but surprising)

- `ticket_policy.rs:186`: `MaxUses{max}` with `i64::MAX < max < u64::MAX` emits a literal that overflows Cedar `Long`. The parse error leads to a permanent deny (DoS of the owner's own ticket).
- `ticket_policy.rs:192`: `created_at_timestamp + (*duration_secs as i64)`: `u64 → i64` wraps negative, and the `+` overflow panics in debug builds.
- <!-- prettier-ignore -->
  `ticket_policy.rs:59-61`: unparsable constraints fall back to single-use. Unknown variants become `[]` only if the JSON is valid, and an empty constraint set becomes an unconditional permit (`ticket_policy.rs:198-200`, test at 554-568). The `#[non_exhaustive]` "skip unknown" design (comment at lines 14-18) means a future _restrictive_ constraint is silently dropped by older nodes. That makes the permit wider.
  Fix: clamp or reject `max > i64::MAX` and `duration_secs > i64::MAX`, use `checked_add`, and fail closed on unknown constraints.
  Tests to add: `max_uses_above_i64_rejected_at_issue`, `expires_after_huge_duration_no_panic`, `unknown_constraint_variant_denies` (deserialize `[{"type":"ip_allowlist",...}]`, expect deny rather than unlimited).

### 7. INFO — Strict-mode documentation is stale; Strict mode has an asymmetric grant check

- `auth.rs:15-17` and `lib.rs:722-725` say the joiner isn't whitelisted by the owner. At HEAD it is: `protocol/entitlement_claim.rs:319-322` calls `self.auth.allow(id)`.
- In Strict mode the grant-store gate (`auth.rs:228-246`) also runs on the _joiner's_ node against the issuer. Since `join_pipeline.rs:282` whitelists the issuer without a local grant, the issuer gets rejected with "no active grants". This is a functional issue, not a hole.
- <!-- prettier-ignore -->
  `blob_auth.rs:395-397` says "AuthHook already validates at connection level". That's false in Open mode. The per-GET check is the only gate there.
  Test to add: `strict_mode_owner_and_joiner_can_sync_bidirectionally` (`tests/auth_hook.rs`, with a grant store attached on both sides).

## Non-strict emit call sites (errors swallowed: `domain/event_emitter.rs:27-49`)

| # | Site | Event | Security relevance |
| --- | --- | --- | --- |
| 1 | `src/services/share_service.rs:662` | `SyncEvent::ProgressUpdated` | None (telemetry) |
| 2 | `src/services/share_service.rs:772` | `SyncEvent::ReadSyncStarted` | Low: audit gap only |
| 3 | `src/services/share_service.rs:864` | `SyncEvent::WatcherStarted` | Low: audit gap only |

<!-- prettier-ignore -->
None of the authz-relevant events (Whitelisted, GrantCreated, EntitlementClaimed, ConsumerBound, revocations, trust) go through non-strict emit. They all use `emit_strict`/`emit_one_strict`: `join_pipeline.rs:277,406,493,522`, `entitlement_claim.rs:312`, `tickets.rs:130,196`, `entitlements.rs:33`, `peer_service.rs:121,211,242,444`, `trust_service.rs:56,97`, `trust_announce.rs:164`, `share_service.rs:978,1338,1425`.
Caveat: `peer_service.rs:444` uses `&& let Err(e) = emit_strict(...)` inside a condition. Verify that the error path aborts the revocation and is not only logged (not reviewed in this pass).
Test to add: `event_emitter_only_sync_events_use_non_strict`. A grep-style unit or CI check asserting `emit(`/`emit_one(` are only used with `SyncEvent::*`.

## Remaining / not covered in this installment

- `check_blob_access` logic in `blob_auth.rs` (the per-request gate that #1 relies on for blobs).
- `peer_service.rs:399-480` revocation ordering (event persisted vs `auth.revoke` vs `disconnect_peer`). `AuthHook::revoke` is called at `peer_service.rs:131,219,471`, `share_service.rs:987`, `tickets.rs:141`, but `rebuild_auth_whitelist_from_peer_state_cache` (`projection_cache.rs:404-426`) re-adds whitelisted peers on restart. Check that revocation clears `whitelisted` in peer state. Suggested test: `strict_mode_revoked_peer_rejected_after_restart`.
- No patch diff produced (review-only deliverable).
