# Prompt: home page phase 1 — attention queue, swarm chip, network view

## Context

Read `spdd/analysis/GH-463-202611130950-[Analysis]-home-page-phase1.md` first. It records the
seven decisions this canvas implements, including the two places the card body is superseded
(the bounded sweep instead of "visible rows only", and the 48 h invite window from
`specs/personas.md` instead of the body's three days).

Story: GH-463. Branch stacks on `main` @ `84c95ba`. No backend change.

## What to build

1. **`packages/web/src/client/home/attentionQueue.mts`** — pure derivation. Inputs: shares,
   conflicts per share, progress per share, issued invites, `now`. Output: ordered items plus an
   overflow count. Thresholds are exported constants with the spec section that fixes each one in
   the doc comment: `STALL_AFTER_MS` (300 s, the supervisor's rebuild ceiling),
   `INVITE_WINDOW_MS` (48 h), `QUEUE_ROW_LIMIT` (5).

2. **`packages/web/src/client/home/swarmSummary.mts`** — pure derivation from `SharePeer[]` to
   `{devices, connected, direction, path, glyphs}`. Glyphs: `●`/`○` per device (capped, with
   `+N`), `▲`/`▼`/`⇅`/`—` for direction, `⇄`/`↻`/`?` for path.

3. **`packages/web/src/client/home/homeSummaryStore.mts`** — the single owner of home-page
   polling. Fast tier (5 s): nodeInfo, peers, activity, sharesList. Slow tier (15 s): issued and
   joined invites, then a bounded folder sweep (rendered rows first, then least-recently-checked,
   cap `MAX_FOLDERS_PER_TICK = 6`, concurrency 4) fetching peers → progress (only when the share
   reports a non-idle state) → conflicts. Gated on `visibilityState()` and on `setActive()`.
   Exposes `lastSyncedAt`, `degraded`, `orderedShares` (by latest `activity.createdAt` per
   `shareId`) and the derived queue.

4. **`components/AttentionQueue.tsrx`** — renders nothing when the queue is empty. One row per
   item with a 44px action: `Rozwiąż` (conflicts, opens the folder's resolve flow), `Sprawdź`
   (sync error and stall, opens the folder), `Pokaż` (invite, opens the invites tab). At most five
   rows then `+N`. One `role="status"` element whose text changes only with the count.

5. **`components/SwarmChip.tsrx`** — compact per-folder status pill. Glyphs plus an accessible
   label built from the dictionary; never colour alone, never a glyph without text or
   `aria-label`.

6. **`components/NetworkView.tsrx`** — Concept A table: folder, role, devices, direction, sync,
   last activity. Real `<table>` at `md` and above, a list below it. Each row expands
   (`aria-expanded`) into `ShareSyncStatus` plus a read-only `SharePeerList`. No byte or rate
   column.

7. **`components/OverviewTab.tsrx`** — queue above the folder list, chip in each row, the health
   line gains a `Sieć` action, fresh-node state with the two primary actions, degraded banner.

8. **`App.tsrx`, `navigation.mts`, `types.mts`** — the `network` tab, the store wired in place of
   the per-domain polls, mutations kept on the existing hooks with `poll: false`.

9. **`i18n/en.mts` + `i18n/pl.mts`** — every new label, both dictionaries, identical key sets.

10. **`specs/ui-components.md`** — § "Attention Queue" (`ATTN-001…006`), § "Swarm Chip"
    (`SWARM-001…003`), § "Network View" (`NETVIEW-001…003`), each bound to a named test.

## Constraints

- No new endpoint, no new payload field, no backend edit.
- No byte, rate, ETA or ratio anywhere; no storage bar; no force-directed graph.
- "Folder" is the UI noun; "Space"/"ticket" stay inside technical details. `peers.person` is
  "Urządzenie"/"Device".
- 44px tap targets, no horizontal overflow at 390px, `aria-expanded` on expanders, live region
  only on count change.
- Ripple/TSRX idioms per `.github/instructions/web.instructions.md`: `let &[x] = track<T>(v)`,
  hooks return getter objects, no text literal alone on its own line, template literals for mixed
  text and expressions.
- English in code, comments, commits and the PR body; comments state the present.
- `pnpm --filter @kinhive/web test:unit`, `pnpm build:web`, `pnpm check:spec-links` and
  `pnpm test:e2e:ui-smoke` must pass.
