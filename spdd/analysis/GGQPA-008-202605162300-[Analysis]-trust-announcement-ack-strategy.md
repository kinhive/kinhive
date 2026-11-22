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

**Selected: Option B (Simple ACK)** with the following implementation strategy:

- ALPN bump to `/kinhive/trust-announce/2`
- Retry with exponential backoff on failure, capped so that retries happen at least once every 6 hours, indefinitely
- No retry queue persistence needed — announcements are idempotent, so restart re-derives from local state

See Addendum 1 below for the trust-knowledge piggyback extension.

## Action Items

- [ ] Update `trust_announce.rs` to send `TrustAnnounceResponse` after processing
- [ ] Update `announce_trust_to_peer()` client to read and return the response
- [ ] Bump ALPN to `/kinhive/trust-announce/2`
- [ ] Add response types: `TrustAnnounceResponse`, `AnnounceStatus`
- [ ] Implement retry with exponential backoff (capped at 6 hours)
- [ ] Update integration tests
- [ ] Log response in `announce_trust_to_peer()` caller

---

## Addendum 1: Trust Knowledge Piggyback via ETag/Last-Modified Headers

**Date**: 2026-05-16  
**Trigger**: Design discussion — can we reduce stale trust windows by piggybacking trust version info on existing protocol traffic?

### Problem

With Option B, the granter retries announcements on failure (exponential backoff, up to 6h cap). But there's a gap: **between retries, the grantee may be operating with stale trust knowledge.** If the granter changed trust grants 5 minutes after a successful announcement, the grantee won't learn about it until the next announcement trigger (which may only happen on future trust mutations or the next connection event).

**Idea**: Include a lightweight trust "version stamp" (analogous to HTTP `ETag` or `Last-Modified`) in other protocol requests, so the callee can detect staleness and trigger a re-announcement proactively.

### How It Would Work

Each peer maintains a **trust version counter** — a monotonically increasing integer bumped on every trust mutation (grant, update, revoke). This is cheap to maintain (single `AtomicU64` or last event sequence number).

When Peer A makes any protocol request to Peer B (e.g., blob fetch, content announcement, sync handshake), it includes:

```
X-Trust-Version: <version_A_has_from_B>
```

Peer B compares with its actual current trust version for Peer A. If `actual > received`, Peer B knows Peer A has stale trust knowledge and can:

1. Include updated trust info in the response (inline), OR
2. Trigger a side-channel re-announcement on the trust-announce ALPN

### Solution Options

#### Solution 1: Inline Trust Update in Response

The callee includes a `TrustUpdate` field in any protocol response when it detects the caller's trust knowledge is stale.

```rust
// Generic response envelope for all protocols
#[derive(Serialize, Deserialize)]
struct ProtocolResponse<T> {
    payload: T,
    trust_update: Option<TrustAnnouncement>,  // Present when caller's trust is stale
}

// Caller includes version in request
#[derive(Serialize, Deserialize)]
struct ProtocolRequest<T> {
    payload: T,
    trust_version: Option<u64>,  // Version of trust state caller has from responder
}
```

**Pros:**

- Zero extra round-trips — piggybacks on existing traffic
- Caller gets updated trust immediately, in-band
- Works even if the trust-announce ALPN connection would fail
- Simpler than maintaining a separate side channel
- Natural fit for request-response protocols

**Cons:**

- Couples trust propagation to other protocols — every protocol handler needs to understand trust updates
- Increases response payload size (trust announcements can be multi-KB with many spaces)
- Breaks separation of concerns — content protocols carry trust metadata
- Requires a generic response envelope, changing all existing protocol wire formats
- If no other protocol traffic occurs, stale trust persists (same as no piggyback)

#### Solution 2: Side-Channel Re-Announcement Trigger

The callee, upon detecting stale trust, spawns a fire-and-forget re-announcement on the dedicated trust-announce ALPN. The original request/response is unchanged.

```rust
// In any protocol handler's accept():
impl ProtocolHandler for SomeHandler {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let remote_id = conn.remote_id();

        // Parse request, check trust version header
        if let Some(their_version) = request.trust_version {
            let our_version = self.trust_store.current_version_for(&remote_id).await;
            if our_version > their_version {
                // Spawn side-channel re-announcement (non-blocking)
                let state = self.state.clone();
                let peer = remote_id.to_string();
                tokio::spawn(async move {
                    announce_trust_to_peer(&state, &peer).await;
                });
            }
        }

        // Handle request normally — no changes to response format
        // ...
    }
}
```

**Pros:**

- Clean separation of concerns — trust stays on the trust channel
- No changes to existing protocol wire formats
- Other protocol handlers need minimal code (just the version check + spawn)
- Trust re-announcement reuses existing announce_trust_to_peer() infrastructure
- The dedicated channel gets the ACK mechanism from Option B

**Cons:**

- Extra connection per triggered re-announcement (one more QUIC stream)
- Race condition: announcement might arrive after the caller has already made decisions based on stale trust
- Callee needs to rate-limit triggers (same stale version from multiple requests shouldn't spawn multiple announcements)
- Slightly delayed update (async side-channel vs. in-band)

#### Solution 3: Hybrid — Version in Header, Trust on Side Channel, Summary in Response

Include trust version in requests AND responses, but only send full trust updates on the side channel. The response includes a `trust_stale: bool` flag so the caller knows an update is coming.

```rust
// Request (any protocol)
struct AnyRequest {
    // ... protocol-specific fields ...
    trust_version: Option<u64>,
}

// Response (any protocol)
struct AnyResponse {
    // ... protocol-specific fields ...
    trust_stale: bool,          // "I've spawned a re-announcement for you"
    current_trust_version: u64, // My current version — for future requests
}
```

**Pros:**

- Caller immediately knows their trust is stale (can delay trust-dependent decisions)
- Full trust update arrives on the dedicated channel (proper separation)
- Response overhead is minimal (two integers)
- The version exchange enables both sides to track staleness

**Cons:**

- Still requires adding header fields to all protocol request/response types
- Caller needs logic to "wait for trust update" before proceeding — adds complexity
- Three-way coordination: request → response (stale flag) → side-channel announcement

### Comparison Matrix

| Criterion                   | Solution 1 (Inline) | Solution 2 (Side-Channel) | Solution 3 (Hybrid)     |
| --------------------------- | ------------------- | ------------------------- | ----------------------- |
| Separation of concerns      | Poor                | Excellent                 | Good                    |
| Protocol coupling           | High                | Low                       | Medium                  |
| Update latency              | Immediate           | Async (ms-seconds)        | Async + awareness       |
| Wire format changes         | All protocols       | Minimal (version header)  | All protocols (smaller) |
| Implementation effort       | Large               | Small-Medium              | Medium                  |
| Works without other traffic | No                  | No                        | No                      |
| Risk of amplification       | None                | Medium (needs rate-limit) | Low                     |

### Recommendation

**Solution 2 (Side-Channel Re-Announcement Trigger)** is the best fit for this system:

1. **Matches existing architecture** — trust already has its own ALPN channel; reuse it
2. **Low coupling** — other protocol handlers add ~10 lines for version check, no wire format changes to their responses
3. **Builds on Option B** — the ACK mechanism from the selected strategy provides delivery confirmation for triggered re-announcements too
4. **Rate-limiting is straightforward** — track `last_triggered_for: HashMap<NodeId, Instant>` with a 30-second cooldown per peer

The trust version can be a simple `u64` derived from the highest event sequence number in the trust stream for that (granter, grantee) pair — already available from the event store.

**Deferred**: Solution 3 could be layered on top later if the async delay from Solution 2 proves problematic in practice.

### Implementation Sketch for Solution 2

```rust
// New field in AppState or TrustAnnounceHandler
struct TrustVersionTracker {
    /// Our current trust version per (granter, grantee) pair
    versions: DashMap<String, u64>,
    /// Rate-limit: last time we triggered a re-announcement per peer
    last_triggered: DashMap<String, Instant>,
}

impl TrustVersionTracker {
    fn bump(&self, stream_id: &str, seq: u64) {
        self.versions.insert(stream_id.to_string(), seq);
    }

    fn current_version(&self, stream_id: &str) -> u64 {
        self.versions.get(stream_id).map(|v| *v).unwrap_or(0)
    }

    fn should_trigger(&self, peer_id: &str) -> bool {
        match self.last_triggered.get(peer_id) {
            Some(t) if t.elapsed() < Duration::from_secs(30) => false,
            _ => true,
        }
    }

    fn mark_triggered(&self, peer_id: &str) {
        self.last_triggered.insert(peer_id.to_string(), Instant::now());
    }
}
```

### Action Items (Addendum 1)

- [ ] Add `trust_version: u64` field to trust state cache (derived from max event seq)
- [ ] Add `TrustVersionTracker` to `AppState` (or extend `TrustAnnounceHandler`)
- [ ] Extend trust-announce request format to include `trust_version` field
- [ ] Add stale-detection + re-announcement trigger to content_announce handler
- [ ] Add rate-limiting (30s cooldown per peer) to prevent announcement storms
- [ ] Create user story for full implementation
