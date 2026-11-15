# Analysis: A device name the operator chooses, local to the observing node

## Status

- State: Active
- Readiness: implemented in the same change; this file records the settled forks and the storage
  shape.
- Source: GH-499.

## Business Input

Every surface that lists a device renders its raw node id. `PeersTab` prints all 64 hex
characters in `font-mono`; `SharePeerList` prints `Urządzenie <first 10>...<last 4>`. Neither is
readable to an operator who has not memorised the id, and the concept is already named twice in
`specs/personas.md` — the naming table's Participant row reads `Urządzenie (nickname: "Laptop
Ani")`, and § "The Participant Is a Device" says "A nickname is a display label on a device".

The field does not exist anywhere in the model: `PeerAccessState` carries `active_grants` and
`whitelisted` only, and neither listing response has a name field. Nothing tracks it — `#172` is
the trust-grant UI, `#160` is project naming, `#211` is peer _groups_.

## Decisions taken

**D1 — The label is local to the observing node and never travels on the wire.** It is what _I_
call that device, stored in my own event log. A self-declared name is a different feature: it needs
a protocol message (the Space ALPN is rung 3 of `#374`, not started) and it is a trust surface — a
peer that names itself "Laptop Ani" is impersonating a device I already trust.

**D2 — One label per device, global, not per share.** `peer_state_cache` is keyed by node id
(`load_peer_access_state` builds `peer:{node_id}`), and a per-share name contradicts the spec's "a
display label on a device". Per-share presentation is out of scope.

**D3 — The label is an event on the existing peer stream, not a new side table.**
`PeerEvent::Labelled { label: Option<String> }` and `PeerAccessState.label: Option<String>` with
`#[serde(default)]`. That gives replay, projection rebuild and compaction for free and needs **no
SQL migration**, because `PeerAccessState` is stored as `state_json` — the column is opaque text.
The `#[serde(default)]` is what makes rows written before this change decode: without it every
existing `peer_state_cache` row fails to deserialize and the node loses its whitelist on restart.

**D4 — A label survives the grant that created the peer.** `list_peers_with_grants` and
`projected_peer_grants_for_share` only enumerate peers with an active grant, so a revoked device
disappears from both listings while its `peer:<node_id>` stream — and therefore its label — stays.
Re-granting the same device restores the name. `AllGrantsRevoked` and `GrantRevoked` therefore copy
the label through rather than resetting it; garbage-collecting labels on revoke would make a
re-grant silently lose the name the operator had already chosen.

**D5 — Unset falls back to the SHORT id, never the full hex.** `PeersTab` is the offender today; it
adopts the same `<first 10>...<last 4>` shape `SharePeerList` already uses. The helper moves to
`utils/formatters.mts` so both components share one definition rather than two copies drifting.

**D6 — Backend ordering stays `peer_id`.** A rename must not reshuffle rows under the cursor
mid-click; the UI renders in API order and sorts nothing.

**D7 — Validation counts characters, not bytes, and refuses control characters.** A 64-character
bound in bytes would cut a Polish name short (each diacritic is two bytes). Control characters are
refused because the value is rendered as text and a newline or tab in a device name breaks the row
layout.

## Shape

```
POST /api/peers/label  { peerId, label: string | null }
        │
        ├─ validate: peer id parses, label trims to 1..=64 chars, no control chars
        │
        └─ emit PeerEvent::Labelled { label } on stream peer:<node_id>
                 │
                 └─ PeerAccessReducer → PeerAccessState { label, ..state }
                          │
                          └─ peer_state_cache.state_json   (no migration)

GET /api/peers        → PeerSessionResponse.displayName  (omitted when None)
GET /api/sharePeers   → SharePeerResponse.displayName    (omitted when None)
```

`skip_serializing_if = "Option::is_none"` on both read fields is what makes "cleared" observable:
the key is absent rather than `null`, so a client distinguishes an unnamed device from an empty
name and the generated zod schema types it `optional()`.

## What this does not do

- No wire-level or self-declared name (`#374` rung 3, a separate trust question).
- No grouping of several devices under one name (`#211`, which needs this field first).
- No per-share labels, no avatars from names, no name in the activity feed. The initials avatar
  `peerInitials` is derived from the id and stays as it is.
- No name in `sharePeers` sorting or in any log line — the label is display state.
- No migration of existing rows: `serde(default)` covers them and the product has no users to
  migrate.
