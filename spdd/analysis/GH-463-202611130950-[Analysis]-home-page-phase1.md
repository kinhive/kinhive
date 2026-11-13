# Analysis — home page phase 1: attention queue, swarm chip, network view

Story: GH-463. Branch stacks on `main` @ `84c95ba`.

Sources: `spdd/analysis/ui-redesign/redesign-proposal.md` (ITERATE verdict, rollout 1–5 merged),
`<data-dir>/opus-briefs/04-ui-redesign.md` (concepts A–D), `specs/personas.md`
§ "Attention Queue Thresholds", `specs/sync-reconciliation.md` § "Sync Progress Reporting" and
§ "Watcher Restoration on Startup".

## What the owner picked

Concept B's skeleton stays (Story 84 / #198: status line, top-3 folders, this-device details).
Concept D contributes the attention queue above the folder list; Concept A contributes the
per-row swarm chip and a network view one click away. Concept C's matrix stays on the folder and
device pages and is not part of this card.

Phase 1 is constrained to endpoints that already exist. The proposal's §5.1–5.5 API work
(`/api/spaces/overview` and friends) is phase 2, so every number on the home page has to be
derived client-side or not shown at all.

## Decisions this card settles

### D1 — The queue covers every folder, so the sweep is bounded round-robin, not "visible rows"

The card asks for progress and conflicts "for visible rows only, concurrency 4" and, in the same
breath, for a conflict on **any** folder to be visible on the home page without opening it. The
home page renders three folder rows, so polling only those three makes a conflict on folder #7
invisible and breaks the acceptance criterion.

Resolution: the 15 s tier sweeps a bounded set of folders — the rendered rows first, then the
least-recently-checked folders — with concurrency 4. With 20 folders and a cap of six folders per
tick, a full sweep completes in four ticks (60 s) and a conflict surfaces within a minute.

Request budget at 20 folders, worst case:

| Tier                                        | Requests per tick | Interval | Rate             |
| ------------------------------------------- | ----------------- | -------- | ---------------- |
| fast: nodeInfo, peers, activity, sharesList | 4                 | 5 s      | 0.80 req/s       |
| slow: issued + joined invites               | 2                 | 15 s     | 0.13 req/s       |
| slow: sweep, 6 folders × 3 endpoints        | 18                | 15 s     | 1.20 req/s       |
| **total**                                   |                   |          | **≈ 2.13 req/s** |

Under the ~3 req/s bound with headroom. `useMounts` keeps its own 15 s poll (0.07 req/s) because
the share and join forms need it and it is not a home-page concern.

### D2 — `sharePeers` gates the progress call, which removes most 404s

`GET /api/shareSyncProgress` answers 404 when a share has no snapshot, and SYNC-014 says a
snapshot exists only while a share is syncing: stopping a share's sync releases it. A sweep that
called progress for every folder would therefore 404 for every idle folder — and a 404 is logged
as a console error by the browser, which the `ui-smoke` console fixture treats as a failure.

`GET /api/sharePeers` already reports the share's `syncState`, derived from the same snapshot
(`peer_api::share_peers`: `None => Idle`). So the sweep fetches peers first and calls progress
only when the share reports a non-idle state. That is both cheaper and honest: a folder with no
devices has nothing syncing.

### D3 — Stalled means older than the supervisor's own recovery ceiling

`specs/sync-reconciliation.md` § "Watcher Restoration on Startup": a round that reports no
finished exchange within 15 s rebuilds the session, and that rebuild backoff doubles to a 300 s
cap. A snapshot older than 300 s is therefore a stall the backend has already tried to heal —
the threshold is read from the spec, not invented. Terminal phases (`completed`, `error`) are
excluded; `error` gets its own row.

### D4 — The invite row reads `tickets/issued`, not `invites/list`

`GET /api/invites/list` requires a `spaceId`, so covering 20 folders costs 20 requests per poll
and blows the budget in D1. `GET /api/tickets/issued` carries the same lifecycle facts for every
folder in one request — `status`, `createdAt`, `expiresAt`, `shareId` — and the app already polls
it. The row is derived from that.

The card body says "pending invites older than 3 days"; `specs/personas.md` § "Attention Queue
Thresholds", merged after this card was written (#462), says "an invite enters it when it expires
within 48 hours". The spec wins: the queue is a "does anything need me?" surface, and a link that
dies in two days is the thing a user can still act on. An invite with no expiry never enters.

### D5 — The offline-device rule is not implementable in phase 1

`specs/personas.md` also puts an offline device in the queue after 24 h. There is no last-seen
timestamp anywhere in the API — the Opus brief lists "last-seen timestamps" under § 2.3 "What is
not available". That rule waits for phase 2; inventing a client-side "we have not seen it in our
own polls" clock would report this browser's tab lifetime, not the device's.

### D6 — Role is derived from the joined-invite list

The network view's "role" column (shared by me / joined) has no field on `Share`. `JoinedTicketRecord`
carries `shareId`, so a share that appears in `tickets/joined` is a joined folder and everything
else is owned. No new endpoint.

### D7 — The chip aggregates; it does not claim a live connection it cannot see

`SharePeerResponse` has no "connected" boolean. `connectionPath` is `unknown` when the node could
not determine a transport (`infer_connection_path` falls back to `Unknown` when there is neither a
live connection nor remote info), so the chip reads `direct`/`relay` as connected (`●`) and
`unknown` as authorized-but-unconfirmed (`○`). Direction and path aggregate across the folder's
devices: any direct path reports direct, mixed directions report two-way.

## What this card deliberately does not build

- No byte, rate, ETA or ratio column: `SharePeerResponse` carries no counters and the Opus brief
  rejects deriving throughput from item counts (§ 2.3).
- No storage bar and no per-folder size.
- No force-directed graph.
- No new endpoint, no new payload field, no backend change at all.

## Files

| Area             | File                                                                                          |
| ---------------- | --------------------------------------------------------------------------------------------- |
| derivation, pure | `packages/web/src/client/home/attentionQueue.mts`, `home/swarmSummary.mts`                    |
| polling owner    | `packages/web/src/client/home/homeSummaryStore.mts`                                           |
| components       | `components/AttentionQueue.tsrx`, `components/SwarmChip.tsrx`, `components/NetworkView.tsrx`  |
| wiring           | `App.tsrx`, `OverviewTab.tsrx`, `navigation.mts`, `types.mts`, `i18n/{en,pl}.mts`             |
| shared component | `SharePeerList.tsrx` — `onRevoke` becomes optional so the network view can reuse it read-only |
| contract         | `specs/ui-components.md` § "Attention Queue", § "Swarm Chip", § "Network View"                |
