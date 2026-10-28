# Analysis — Native iroh-blobs performance + revocable non-secret write authorization

GGQPA-XXX-202610251423; input: Story 79 (Candidate A). Question: keep the NATIVE
iroh-blobs performance while making write authorization revocable, outside the
namespace-secret model (Write = key possession). Story 79 not yet implemented
(master `3b956d9`).

## §1 Code facts (project-shaping)

- **F1 — Revocable CONTENT authorization already exists.** `blob_auth.rs` intercepts
  iroh-blobs requests via `EventSender` (`RequestMode::Intercept`), replying
  `AbortReason::Permission` — deny-by-default, per hash, per peer
  (`blob_auth.rs:17-26, 334-381, 450-477`; `lib.rs:465-477`
  `BlobsProtocol::new(.., Some(event_sender))`). The pattern exists; it is missing
  for write.
- **F2 — Write has no alternative today.** The only `issue_ticket` in production is
  `create_invite` with a fixed `"Read"` (`invite_service.rs:39-41`); the joiner's
  capability comes from the ticket (`join_pipeline.rs:253-255`);
  `issue_ticket(.., "Write")` = `doc.share(ShareMode::Write)` = **secret export**
  (`share_service.rs:1115-1129`). Iroh: `InsertError::ReadOnly` +
  `secret_key()` → `ReadOnly` (`iroh-docs-0.99.0 sync.rs:657, 199-205`). Revoking a
  Write grantee = namespace rotation = no revocability.
- **F3 — New content is un-fetchable outside the registry.** `authorize_blob_access`
  denies hashes outside the manifests (`DenyUnknownHash`); the watcher registers new
  hashes in `BlobShareIndex` after `set_bytes` (`watcher.rs:270-274`). A write op MUST
  register `(share, hash)` before fetch, else the transfer fails.
- **F4 — `blob_auth` guards per HASH, not per share.** A grant in any share referencing
  the hash allows access (`blob_auth.rs:246-261`); the protocol carries only the hash,
  so the same content in two shares is accessible to a grantee of just one. Share
  isolation = lookup `(share, hash)`.
- **F5 — The content path is already app-mediated on both sides.** `get_bytes_multi_source`
  (store → `providers_for` → `filter_trusted_providers` → race `remote().execute_get`;
  `multi_source_download.rs:21-56, 224-260`) + content-announce (`can_announce_to`,
  `content_announce.rs:16-19`). "Native performance" = keep these, do not add transfer.
  Also `DownloadPolicy` (`store.rs:64-75`) limits auto-download to `file:` — unused.
- **F6 — Mirror conflicts already exist.** `record_conflict` / `ConflictKind` /
  `resolve_conflict` (`share_service.rs:1335, 460-499`) + `apply_batch` — a replacement
  for entry LWW when writes arrive as operations.

## §2 Design

**2.1 Decoupling.** "Native iroh-blobs performance" = dedup by hash in `FsStore`
(`get_bytes(hash)`), P2P QUIC/relay transfer (`GetRequest::blob`), provider racing on
the app side, and automatic content delivery alongside entry replication
(`ContentStatus` / `ContentReady`) — none of which depends on the secret (that governs
iroh-docs entries). The write model lives on the doc layer; performance on the blob
layer.

**2.2 (a) Content stays addressable and shared.** Still ONLY iroh-blobs under hash;
`file:` / `meta:file:` = manifest `relPath→hash`. A write operation carries
`{spaceId, relPath, op, contentHash, meta}`, not bytes. Order (watcher pattern):
(1) register `(share, hash)` in `BlobShareIndex` (`watcher.rs:270-274`); (2) fetch via
`multi_source_download`; (3) `apply_batch` + `mirror_state` + conflict; (4) publish via
the convergence node's per-space author (`resolve_space_author`,
`share_service.rs:888-900`), replicating natively. Cross-share dedup unchanged; new
files: `content_provider_registry.register` for the writer
(`content_provider_registry.rs:57-75`).

**2.3 (b) Write authorization = a write edge in the event store.** `GrantCreated{Write}`
/ `GrantRevoked` accounted like peer grants (AUTH-007, § "Peer Revocation"); revocation
= edge removal + cascade (`ticket_store` + `peer_reducer`), effective immediately in the
handler. Evaluated per request: deny-by-default, deadline-aware, Cedar
(`evaluate_entitlement_validity`, `share_service.rs:614-627`). Why this works and the
secret does not: the secret is a standalone capability, un-recallable once leaked; an
operation is a REQUEST the receiver can reject, and the sender's identity comes from
QUIC/TLS (`EndpointId`, `specs/authorization.md` § "Peer Identity"). Side effect: entries
are signed by the convergence node's per-space author; the writer's authorship moves to
provenance (`meta:file:` + `mirror_state`).

**2.4 (c) Enforcement.** E1: a new operations ALPN at `IrohRouter::builder().accept(..)`
next to `CONTENT_ANNOUNCE_ALPN` (`lib.rs:476-497`) — deny BEFORE write to disk (AUTH-010),
the single decision point; E2: `blob_auth::authorize_blob_access` + an edge for new hashes
(today `DenyUnknownHash`); E3: pre-cyclic `is_share_still_authorized`
(`share_service.rs:678`); E4: `peer_service::enforce_authorization_once` + the
`auth_enforcement_interval` loop. `doc.set_bytes` only at the convergence node (`ReadOnly`
never occurs).

**2.5 Variants.**

- **W1 (recommended) — unified operation model.** Every write is an operation to the node
  holding the secret (the owner for the space, the re-sharer for children = Story 79,
  `propagates_upstream` = "holds the secret"). Zero secrets outside the owner, full
  revocation. Cost: no write convergence while the owner is offline (queue + retry),
  attribution in provenance.
- **W2 — operations transitive only, direct write by secret.** Less work, no revocability.
- **W3 — write lanes per writer.** Distributed convergence; cost: path duplication.
- **W4 — shared writer secret.** Rejected.

## Design decisions (for Story 79)

- **D1** — Content only in iroh-blobs (hash-addressed); an operation carries the hash; a
  new hash is registered in `BlobShareIndex` before fetch.
- **D2** — Write authorization is an event-store edge (deny-by-default, Cedar,
  deadline-aware), not a secret; `issue_ticket("Write")` / `ShareMode::Write` to be retired.
- **D3** — Enforcement E1–E4 above.
- **D4** — Variant W1; Story 79 is a special case of this model.

## Open question for the owner

With the secret model gone, which variant and which trade-offs are acceptable?

1. **W1** — unified operation model (recommended): full revocation; cost: no write
   convergence while the owner is offline + attribution in provenance.
2. **W2** — operations transitive-only (Story 79), direct write by secret: less work, no
   revocability.
3. **W3** — write lanes per writer: distributed convergence, but path duplication.
