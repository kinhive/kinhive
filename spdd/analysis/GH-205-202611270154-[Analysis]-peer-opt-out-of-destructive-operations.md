# Analysis: Peer opt-out of propagated destructive operations

| Field    | Value                                                                                                              |
| -------- | ------------------------------------------------------------------------------------------------------------------ |
| ID       | GH-205-202611270154                                                                                                |
| Date     | 2026-11-27                                                                                                         |
| Type     | Analysis — design record only (docs, no code, no `specs/` edits)                                                   |
| Title    | Peer-side policy for destructive operations that reach a peer from another peer                                    |
| Snapshot | `origin/main` @ `0f833603`; every `file:line` below is relative to the repository root and was read at that commit |

## Status

- State: Active
- Readiness: Recommendation recorded (§ 7) — no consent knob on the current tree; one bounded follow-up (retain-on-apply, § 8) proposed for the owner to accept or drop. Accepting this analysis decides between filing § 8 and archiving #205 as analyzed.
- Source: #205

## 1. Premise check

The issue's original problem statement assumed that an owner purge propagates to joiners. It does not, on `origin/main`:

- `specs/space-identity.md` SPACE-007: "A removal or purge is local to the peer that invoked it: it does not notify other peers and does not delete data on them."
- `packages/backend/src/services/share_service/lifecycle.rs:126` (`remove_share`) emits only local events (`SyncEvent::AllStopped` at `packages/backend/src/services/share_service/lifecycle.rs:208`), revokes the node's own issued tickets in its own store, and deletes materialized files only under `if purge {` (`packages/backend/src/services/share_service/lifecycle.rs:244`) on the invoking node. Nothing is sent on the wire.

So the question #205 actually asks is narrower and real: **which destructive changes does a peer apply on another peer's behalf today, and should the receiving peer be able to refuse them?**

## 2. Taxonomy — what reaches a peer from another peer today

Each row was confirmed in the tree; prose-only claims were dropped.

| #   | Operation (sender → receiver)                                        | Reaches the receiver? | Applied at                                                                                                                                                                                                                                                 | Destroys receiver bytes?                                                                                                                                                       |
| --- | -------------------------------------------------------------------- | --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| D1  | Owner deletes a file; reader mirror applies it                       | Yes                   | `packages/backend/src/reconciler/engine.rs:148` (`push_delete`) plans `ReconciliationAction::Delete`; `packages/backend/src/sync/apply/dispatch.rs:103` calls `root.remove_file`                                                                           | Yes — the mirrored file is unlinked                                                                                                                                            |
| D2  | Owner edits a file; reader mirror overwrites it                      | Yes                   | `packages/backend/src/sync/apply/dispatch.rs:57` (`WriteMode::Replace`)                                                                                                                                                                                    | Yes — previous content replaced (no local version kept)                                                                                                                        |
| D3  | Owner renames a file; reader mirror moves it                         | Yes                   | `packages/backend/src/sync/apply/dispatch.rs:67` (`Rename`), fallback write at `packages/backend/src/sync/apply/dispatch.rs:85`                                                                                                                            | No bytes lost, but the old path disappears                                                                                                                                     |
| D4  | Write joiner deletes/edits; the **owner's source directory** applies | Yes                   | `packages/backend/src/services/share_service/sync_registration.rs:183` (`start_bidirectional_sync`) runs the same mirror apply on any writable root; only `packages/backend/src/services/share_service/sync_registration.rs:242` (read-only root) skips it | Yes — the owner's original files, the highest-value bytes in the system                                                                                                        |
| D5  | Downstream peer sends `delete` over a re-share write edge            | Yes                   | `packages/backend/src/protocol/reshare_write.rs:171` (`process`) → `packages/backend/src/services/reshare_service.rs:254` (`apply_downstream_write`), `Delete` arm `packages/backend/src/services/reshare_service.rs:299`                                  | Yes — in the re-sharer's own mirror domain (AUTH-035), then republished upstream via `packages/backend/src/services/reshare_service.rs:328` when the upstream root is writable |
| D6  | Downstream peer sends `put` over a re-share write edge               | Yes                   | `Put` arm `packages/backend/src/services/reshare_service.rs:338`                                                                                                                                                                                           | Yes — replace, same as D2                                                                                                                                                      |
| N1  | Selection change (`.kinhive-select`)                                 | No — local            | SYNC-012: excluded paths keep the file, `ReconciliationAction::Forget` drops rows without files, no tombstone                                                                                                                                              | No                                                                                                                                                                             |
| N2  | Revocation, grant lapse, entitlement expiry                          | Stops sync only       | `packages/backend/src/services/share_service/sync_registration.rs:156` (`is_share_still_authorized` → loop breaks); P-CAP-15; `specs/personas.md` "Revocation is not deletion"                                                                             | No — mirrored bytes stay                                                                                                                                                       |
| N3  | `shareRemove` / purge                                                | No — local            | SPACE-007/011; `packages/backend/src/services/share_service/lifecycle.rs:244`                                                                                                                                                                              | Only on the invoking node                                                                                                                                                      |
| N4  | Blob reclamation, mirror free                                        | No — local            | SPACE-009/010 (`packages/backend/src/services/blob_reclaim.rs:82`); `packages/backend/src/services/mirror_free.rs:4` ("Freeing is a local disk decision")                                                                                                  | Only on the invoking node                                                                                                                                                      |

Two observations change the shape of the problem:

1. **D1–D3 are the product contract of a read mirror**, not an accident: § Capability Levels says owner-side deletes, edits and renames propagate, and `specs/personas.md` states "A mirror is not a backup. Deletes propagate." Reader-local extra files are already protected by § Local Mirror File Conflict Rule (SPACE-001..003).
2. **The rows where a peer can destroy bytes it does not own are D4, D5 and D6** — a writer acting on the owner's source tree or on a re-sharer's domain. Revoking that writer does not stop D5/D6: `reshare_write::process` authorises on the edge alone (`packages/backend/src/protocol/reshare_write.rs:178`, `write_edge_toward`), and no revocation path removes an edge (AUTH-037 keeps upstream revocation from cascading; the issuer-revokes-its-own-grantee case has no route).

```mermaid
flowchart LR
  subgraph Sender
    O[Owner / writer edits or deletes]
  end
  O -->|iroh-docs entry| ML[Mirror loop<br/>sync_read_mirror_once]
  ML --> PL[plan_reconciliation]
  PL --> AA[apply_action<br/>D1 D2 D3 D4]
  W[Downstream peer] -->|reshare write ALPN| RP[reshare_write::process]
  RP --> AD[apply_downstream_write<br/>D5 D6]
  AD --> UP[propagate_upstream_*]
  AA --> FS[(Receiver filesystem)]
  AD --> FS
  FS --> WA[Watcher full_scan / events]
  WA -->|republish| DOC[(Space document)]
```

## 3. Where a decline decision could be enforced

| Path                        | Gate function                                                                                                                                | Would a filter there STOP the operation or HIDE it?                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Event ingestion (doc layer) | iroh-docs replication; no application hook before an entry lands                                                                             | Neither — the entry is in the replica as soon as the peer syncs. A filter here would mean forking the document, i.e. leaving the Space.                                                                                                                                                                                                                                                                                                                                                               |
| Mirror loop / reconciler    | `packages/backend/src/sync/apply/dispatch.rs:13` (`apply_action`) — single funnel for D1–D4                                                  | Stops the filesystem effect, but the document still says the file is gone. On a **read-only** joiner the kept file becomes a reader-local extra (stable). On a **writable** root the watcher republishes it: `full_scan` starts from an empty `file_states` map at every watcher start (`packages/backend/src/fs/watcher.rs:459` onward) and `ingest_file` writes the doc entry unconditionally (`packages/backend/src/fs/scan.rs:172`) — the decline turns into a resurrection pushed to every peer. |
| Startup re-materialisation  | `packages/backend/src/startup.rs:344`–`packages/backend/src/startup.rs:378` restart read-sync / bidirectional loops for every persisted root | Not a separate destructive path: re-materialisation replays the same `apply_action` plan, so a filter at `apply_action` covers it. A filter only in the live loop and not on restart would be undone on the next boot — the false-safety case the issue warns about.                                                                                                                                                                                                                                  |
| Re-share write-forward      | `packages/backend/src/services/reshare_service.rs:254` (`apply_downstream_write`)                                                            | Stops D5/D6 completely — the op never enters the re-sharer's domain or the upstream document. This is the one path where refusing is clean, because the receiver is the authority over its own domain.                                                                                                                                                                                                                                                                                                |

Consequence: any opt-out that covers D1–D4 must live at `apply_action` **and** must decide what the watcher does with the declined file. Without the second half the "opt-out" on a writable root is an undo button for the whole Space.

## 4. Consent models compared

| Model                                                                  | Cost                                                                                                          | Divergence between peers                                                                                                            | Covers D1–D6?                                                                             |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| A. Per-space allow / ask / deny                                        | Policy row, UI, a pending-ops store for `ask`, watcher suppression for declined paths                         | High: on `deny` the receiver permanently disagrees on contents; on a writable root it must also suppress its own republish          | Only with both `apply_action` and `apply_downstream_write` gated plus watcher suppression |
| B. Per-operation-class opt-out (delete / overwrite / rename)           | Same as A, finer; a rename must be split into delete + create to be declined consistently                     | Same as A, per class; declining a rename alone leaves two names for one file                                                        | Same as A                                                                                 |
| C. Confirm-on-apply with hold queue                                    | Persistent queue, notifications, expiry rule, UI to resolve; mirror loop must skip held paths every 3 s cycle | Temporary while held; permanent if the user never answers — the queue grows without bound unless entries expire into allow or deny  | Same as A; adds an unbounded-growth question that needs a pruning rule                    |
| D. Decline but keep a local copy                                       | Cheapest on a read-only joiner: the kept file is a reader-local extra (SPACE-001 already handles it)          | On read mirrors: contents differ, but the receiver is simply ahead of nothing — no republish. On writable roots: resurrection (§ 3) | Read mirror only; unsafe on D4/D5 without watcher suppression                             |
| E. Sender-side capability-scoped destructive rights (Story 13/33)      | Moves the decision to the grant: a writer may put but not delete. Today's tickets carry Read/Write only       | None — every peer applies the same ops                                                                                              | Covers D4–D6 at the source; does nothing for D1–D3 (the owner always may delete)          |
| F. Retain-on-apply (apply, but keep the old bytes locally recoverable) | A local retention record + restore action; no wire change                                                     | None — the mirror matches the Space; the retained copy is outside the shared namespace                                              | All six, because it does not decline anything                                             |

F is not in the issue's list; it is added because it is the only model that removes the data-loss risk without creating divergence, and it does not fight the mirror contract.

```mermaid
flowchart TB
  op[Remote destructive op arrives] --> q{Model}
  q -->|A/B/C/D decline| keep[File kept, doc says gone]
  keep --> ro{Root writable?}
  ro -->|no| extra[Reader-local extra — stable divergence]
  ro -->|yes| resurrect[Watcher republishes — undoes the op for everyone]
  q -->|E| sender[Op never authorised — no divergence]
  q -->|F retain| apply[Op applied — mirror matches] --> ret[Old bytes recoverable locally]
```

## 5. Divergence — what the UI and sync layers do

When a receiver keeps a file the Space says is gone:

- **Sync layer, read-only joiner:** the reconciler has no row for the path after `Forget`/`Delete`; the file is treated as a reader-local extra. If the owner later recreates the same path, SPACE-001..003 refuse to overwrite and raise an error-level conflict (`ConflictKind::IncomingSharedPathBlocked`). The receiver stays wedged on that path until the user resolves it.
- **Sync layer, writable root:** the watcher republishes the file as the receiver's author (§ 3). There is no "declined" state the watcher can see; it would need one.
- **UI:** nothing shows the difference today. `sharesList` reports sync state per Space, not per-path disagreement, and there is no view of "kept locally against the Space". Any decline model needs that view, or the user forgets what they declined.

## 6. Interactions

- **Story 17 (backup Space, #135):** `specs/personas.md` keeps the word "backup" out of the UI "until a backup Space ships". A receiver who wants to refuse deletes is asking for a backup, not a mirror. That requirement belongs to Story 17's Space kind, where retention is the contract, not to a knob on mirrors.
- **Stories 18 and 33 (trust scopes, archived Done / #158):** model E. A destructive-rights scope is a grant property; R8 (`spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`) already lists Story 33 as Cedar-template-driven mint rules. A "put but not delete" right is a template there, not a receiver policy.
- **Story 24 (disconnect on revocation, archived Done):** revocation stops the read loop (N2) but not write-forward (D5/D6). An opt-out does not need to fix that; closing the edge on the issuer's own revocation is the fix, and it is a separate defect.
- **Story 32 (Space invites, archived Done):** an invite is where a receiver could see the destructive rights it is accepting (model E surfaced at join), not where it could set a policy.
- **Story 86 (#200, purge semantics) from the receiving peer's perspective:** an owner purge is local (SPACE-007). The joiner keeps its replica and its mirrored files; the read loop keeps dialling an owner that no longer serves the Space and makes no progress — nothing is deleted. A joiner therefore never needs to opt out of a purge: there is nothing to opt out of. If a future protocol ever makes purge propagate, it becomes a D-class row and gets the same treatment as D1.
- **Candidate D (planned protocol):** R8 places a per-peer reconciler policy beside the reconciler, tombstones in the meaning layer, and removal as a Write op kind. The last point is model E made native: a delete is a separately authorisable operation. A receiver-side policy (A–D) built on today's tree would be re-implemented on D's reconciler, while F is a local retention store that survives the migration unchanged.

## 7. Recommendation

1. **No receiver consent knob (models A–D) on the current tree.** Each one either creates permanent divergence with no UI to see it, or — on any writable root — resurrects the declined file for every peer. The safe variant (D on read-only joiners) protects only against the owner deleting his own content, which the mirror contract says the reader should receive.
2. **Sender-side destructive rights (model E) are the right home for D4–D6** and are already carried by the planned protocol's separate Delete op kind and Story 33's templates. Nothing to add here beyond recording it.
3. **Receiver-wants-to-keep-everything is Story 17**, a backup Space kind; it should be stated there, not here.
4. **One bounded follow-up is warranted: retain-on-apply (model F, § 8).** It is the only model that covers all six destructive rows, creates no divergence, needs no wire change and survives the move to candidate D.

In `specs/` terms the follow-up would add a rule to `specs/space-identity.md` beside § Capability Levels: _a remotely applied delete or replace MUST leave the previous content recoverable on the applying node for a bounded retention window; the retained content is local-only, never published, and expires by a stated rule._ Nothing changes in `specs/authorization.md` or the wire.

If the owner prefers zero further work, the honest alternative is to archive #205 as analyzed: D1–D3 are the mirror contract, D4–D6 are owned by Story 33 / candidate D, and the purge premise is gone.

## 8. Proposed follow-up story (not filed)

**Retain-on-apply: keep the previous bytes of a remotely applied delete or overwrite recoverable.**

- Scope in: `apply_action` (`Delete`, `Update`, `Rename` fallback write) and `apply_downstream_write` (`Delete`, `Put`) record `(space, path, previous content hash, applied_at, origin peer)` before the effect; a node-local list and a restore action that writes the content back as a new local change.
- Mechanism to verify first: SPACE-009 says only a removal reclaims blobs, so the previous content of a mirrored file is normally still in the blob store today. That is incidental, not a guarantee; the story must protect retained hashes explicitly in the reclamation protect set (`packages/backend/src/services/blob_reclaim.rs:82`) rather than rely on it. Files on the owner's source root that were never ingested (local-only names) are out of scope.
- Growth law: one row per applied destructive op; pruned by age and by a total-bytes cap; one remote writer can force churn but not unbounded growth once the cap holds — the cap and window are set from a measurement, not guessed.
- Scope out: any decline, hold queue or per-space policy; any wire change; Story 17's backup semantics.
- Acceptance: a delete applied by D1 and by D5 leaves the content restorable on the receiver; after the window or cap the blob is reclaimed; the retained content is never published by the watcher.

## 9. Not verified

- Whether every mirrored file's previous content is actually still in the blob store after a D2 overwrite on a long-running node (§ 8 makes this its first check).
- Behaviour of the read loop against a purged owner beyond "no progress" — the re-dial cost is covered by GH-575, not re-measured here.
