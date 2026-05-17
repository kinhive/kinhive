# REASONS Canvas — Provider Announcement Protocol (Story 14, Stage 5)

**ID:** GGQPA-014-S5  
**Story:** [User-story-14] Multi-Source Sync  
**Stage:** 5 — Provider Announcement Protocol  
**Status:** Active

---

## Requirements

After a peer downloads a blob, it announces content availability to connected
peers that have been granted `can_announce_to` for that space. Receiving peers
register the announcer in their `ContentProviderRegistry` so future downloads
can use them as a source.

### Acceptance Criteria

1. New blob downloads trigger provider announcements to trusted peers.
2. Only peers with `can_announce_to` trust for the space receive announcements.
3. Receiving peers can resolve the new provider within seconds.
4. Announcements are fire-and-forget (non-blocking to the download path).
5. Batch announcements to avoid per-blob connection overhead.

---

## Environment

- **Transport:** iroh QUIC connections with custom ALPN
- **Trust System:** Directional per-space trust with `can_announce_to` capability
- **Registry:** In-memory `ContentProviderRegistry` (Stage 3)
- **Precedent:** `trust_announce.rs` — existing fire-and-forget ALPN protocol

---

## Alternatives Considered

| Option                 | Pros                                                | Cons                                             | Decision     |
| ---------------------- | --------------------------------------------------- | ------------------------------------------------ | ------------ |
| Custom ALPN            | Simple, follows existing pattern, targeted delivery | One connection per peer                          | **Selected** |
| iroh-gossip            | Fan-out built-in, low latency                       | Harder to filter by trust, adds complexity       | Deferred     |
| Piggyback on docs sync | No new protocol                                     | Delayed discovery, couples sync and announcement | Rejected     |

---

## Solution Design

### ALPN: `/kinhive/content-announce/1`

**Message:** `ContentAnnouncement` — a batch of (space_id, content_hash) pairs
the sender now has available. Fire-and-forget: sender writes JSON, finishes
stream, does not wait for response.

### Sender Flow (after blob download)

1. `announce_content_to_peers(state, space_id, content_hashes)` — entry point
2. Query outgoing trust grants: `list_trust_grants_from(our_node_id)`
3. Filter: only peers with `can_announce_to` for the space
4. For each eligible peer: spawn a background task that connects and sends

### Receiver Flow (protocol handler)

1. Accept connection on ALPN
2. Read and deserialize `ContentAnnouncement`
3. For each (space_id, hash): `content_providers.register(space_id, hash, sender_id)`
4. Log and return

### Integration Point

In `share_service.rs`, after a sync cycle downloads blobs via
`get_bytes_multi_source`, batch-announce all remotely-downloaded hashes in a
single `announce_content_to_peers` call (spawned task, fire-and-forget).
`get_bytes_multi_source` returns `(Bytes, bool)` where `bool` indicates
whether the blob was fetched from a remote provider.

---

## Norms

- Event sourcing: N/A — registry is in-memory, rebuilt on restart.
- Fire-and-forget: sender does not block on announcement delivery.
- Trust filtering: strict — only `can_announce_to` grantees receive announcements.
- Batch: send multiple hashes in one message to reduce connection overhead.

---

## Spec Links

- `specs/sync-reconciliation.md` § "Provider Discovery"
- `specs/authorization.md` § "Trust Capabilities"
