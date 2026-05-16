# SPDD Analysis: Trust Announcement Acknowledgment Strategy

- **ID**: GGQPA-008
- **Date**: 2026-05-16
- **Scope**: `packages/backend/src/protocol/trust_announce.rs`
- **Category**: Protocol reliability, trust announcement delivery guarantees
- **Trigger**: Refactor suggestion — current fire-and-forget protocol has no delivery confirmation

## Problem Statement

The trust announcement protocol (`/kinhive/trust-announce/1`) is currently fire-and-forget:

1. Granter connects to grantee on the trust-announce ALPN
2. Granter sends `TrustAnnouncement` JSON payload
3. Grantee processes and stores trust events locally
4. **No ACK sent back** — granter has no idea if the announcement was received, processed, or rejected

This raises the question: **Should the protocol require an acknowledgment?**

## Current Protocol Flow

```mermaid
sequenceDiagram
    participant G as Granter
    participant E as Grantee
    G->>E: connect(trust-announce ALPN)
    G->>E: send(TrustAnnouncement JSON)
    G->>E: finish(send stream)
    Note over G: Assumes success
    Note over E: Processes, emits events
    E-->>G: (connection closes)
```

## Analysis: Should Trust Announcements Require ACK?

### Option A: Keep Fire-and-Forget (Status Quo)

**Pros:**

- Simplest implementation — no protocol versioning needed
- No round-trip latency on the hot path
- Announcements are **idempotent** — sending the same announcement twice produces the same state
- Trust state is eventually consistent: if announcement fails, next connection/sync cycle will retry
- Granter controls their grants locally regardless of whether grantee has received the announcement

**Cons:**

- Granter doesn't know if grantee is aware of new trust capabilities
- If announcement consistently fails (e.g., malformed payload, version mismatch), granter has no feedback
- Debugging trust propagation issues is harder without delivery confirmation
- Grantee can't tell granter about processing errors (e.g., storage full)

**When this is fine:**

- Trust announcements are supplementary metadata — the grantee can still function without them (they just won't discover the granter until the next announcement)
- The system is invitation-only with small peer counts — announcements are infrequent

### Option B: Simple ACK Response

Add a response frame after processing:

```mermaid
sequenceDiagram
    participant G as Granter
    participant E as Grantee
    G->>E: connect(trust-announce ALPN)
    G->>E: send(TrustAnnouncement JSON)
    G->>E: finish(send stream)
    E->>G: send(TrustAnnounceResponse JSON)
    E->>G: finish(response stream)
    Note over G: Knows announcement was processed
```

```rust
#[derive(Serialize, Deserialize)]
struct TrustAnnounceResponse {
    status: AnnounceStatus,
    grants_accepted: usize,
    grants_updated: usize,
    grants_revoked: usize,
    error: Option<String>,
}

enum AnnounceStatus {
    Accepted,     // All grants processed successfully
    PartialError, // Some grants failed
    Rejected,     // Announcement rejected entirely
}
```

**Pros:**

- Granter knows the announcement was received and processed
- Error feedback enables debugging (version mismatch, storage issues)
- Processing stats (accepted/updated/revoked) useful for observability
- Minimal protocol complexity — single response frame

**Cons:**

- Adds a round-trip to each announcement
- Granter now needs to handle response errors (retry? ignore? log?)
- Version coupling: response format changes require protocol version bump
- If the granter doesn't care about the response, the round-trip is wasted

**Implementation effort:** Small — the handler already computes `ProcessResult` with `grants_added/updated/revoked`. Just need to serialize it back.

### Option C: ACK with Retry Queue

Add ACK + automatic retry for unacknowledged announcements:

```rust
struct TrustAnnouncementQueue {
    pending: HashMap<NodeId, Vec<QueuedAnnouncement>>,
    max_retries: usize,
    retry_interval: Duration,
}
```

**Pros:**

- Guaranteed delivery (eventually)
- Works well for intermittently connected peers

**Cons:**

- Significant complexity: retry scheduling, persistent queue, backoff
- Memory overhead for queue state
- Requires tracking announcement delivery state per peer
- Over-engineered for current scale (small peer counts, infrequent announcements)

**Verdict:** **Rejected** — too complex for the current trust announcement use case. If delivery guarantees become important, trust state should be pulled (grantee queries granter) rather than pushed with retries.

### Option D: Hybrid — Pull-Based Trust Discovery

Instead of push-based announcements, the grantee periodically queries the granter:

```mermaid
sequenceDiagram
    participant E as Grantee
    participant G as Granter
    E->>G: connect(trust-query ALPN)
    E->>G: "What have you granted me?"
    G->>E: TrustAnnouncement (same payload)
    E->>G: finish
```

**Pros:**

- Grantee controls when they discover new grants (no push notification needed)
- No delivery guarantee problem — grantee gets latest state on each query
- Naturally integrates with sync cycle (query trust before syncing)
- Simpler than push+ACK for the "discovery" use case

**Cons:**

- Adds polling load if many peers
- Grantee needs to know which peers to query (chicken-and-egg with discovery)
- Doesn't work for the "announce new grants immediately" case

**Verdict:** **Interesting for future** but doesn't replace push for immediate grant notification.

## Recommendation

**Option B (Simple ACK)** is the right next step:

1. **Low implementation cost** — `ProcessResult` already exists; serialize it back
2. **Valuable for observability** — granter can log "announced 3 grants, peer accepted 3"
3. **Enables error detection** — version mismatches, storage issues surface immediately
4. **No retry complexity** — granter logs failures but doesn't auto-retry
5. **Protocol remains simple** — single request + single response

### Recommended Implementation

```rust
// In TrustAnnounceHandler::accept():
impl ProtocolHandler for TrustAnnounceHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let (mut send, mut recv) = conn.accept_bi().await?;

        // Read announcement
        let req_bytes = recv.read_to_end(MAX_PAYLOAD_BYTES).await?;
        let response = match serde_json::from_slice::<TrustAnnouncement>(&req_bytes) {
            Ok(announcement) => {
                let result = self.process(&remote_id, announcement).await;
                TrustAnnounceResponse {
                    status: AnnounceStatus::Accepted,
                    grants_accepted: result.grants_added,
                    grants_updated: result.grants_updated,
                    grants_revoked: result.grants_revoked,
                    error: None,
                }
            }
            Err(e) => TrustAnnounceResponse {
                status: AnnounceStatus::Rejected,
                grants_accepted: 0,
                grants_updated: 0,
                grants_revoked: 0,
                error: Some(e.to_string()),
            },
        };

        // Send response
        let resp_bytes = serde_json::to_vec(&response)?;
        send.write_all(&resp_bytes).await?;
        send.finish()?;

        Ok(())
    }
}

// In announce_trust_to_peer():
pub async fn announce_trust_to_peer(...) -> Result<TrustAnnounceResponse> {
    // ... send announcement ...
    // Read response
    let resp_bytes = recv.read_to_end(MAX_PAYLOAD_BYTES).await?;
    let response: TrustAnnounceResponse = serde_json::from_slice(&resp_bytes)?;
    Ok(response)
}
```

### Protocol Version Consideration

Adding a response is a **breaking change** to the wire protocol. Options:

1. **Bump ALPN**: `/kinhive/trust-announce/2` — clean, explicit
2. **Optional response**: Granter attempts to read response with a timeout; if grantee doesn't respond (v1), treat as fire-and-forget — backward compatible but messy

**Recommendation**: Bump ALPN to v2. The protocol is new (Phase 3+4, just implemented), so there are no deployed v1 peers to worry about.

## Decision

Defer to implementation phase. The analysis recommends Option B (Simple ACK) with ALPN version bump to v2. This should be implemented as part of Story 18's next iteration or as a small follow-up task.

## Action Items

- [ ] Update `trust_announce.rs` to send `TrustAnnounceResponse` after processing
- [ ] Update `announce_trust_to_peer()` client to read and return the response
- [ ] Bump ALPN to `/kinhive/trust-announce/2`
- [ ] Add response types: `TrustAnnounceResponse`, `AnnounceStatus`
- [ ] Update integration tests
- [ ] Log response in `announce_trust_to_peer()` caller
