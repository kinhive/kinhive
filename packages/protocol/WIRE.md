# Space Protocol Wire Specification

Normative pre-release contract for `kinhive-protocol` on `/kinhive/space/0`.

## Status

This document is normative for what `kinhive-protocol` implements. The ALPN is pre-release. It defines three control requests — `WindowRenew` at position 0, `Head` at position 1 and `KeyRelease` at position 2 — and every other position is reserved for a later release; a variant is never renumbered or reused.

The contract below is append-only where it says so. A peer that implements it can frame, authenticate and verify everything this crate accepts, and can implement the framing from this text alone without depending on `irpc`.

## Planes

The Space protocol has two planes, and the words "capability" and "proof" belong to only one of them.

- **Control plane** — the `/kinhive/space/0` ALPN. Its operations release keys, refresh authority, submit writes, admit a holder to coverage metadata, or expose heads and catalog metadata. Every control stream carries a proof in its first request message, and the proof is verified before any handler body runs or any response byte leaves.
- **Byte plane** — `iroh-blobs`. It moves hash-addressed ciphertext: content blobs and encrypted manifest pages. **The byte plane carries no capability.** "The hash is the capability" applies to this plane only. A fetch is served unless the serving node's own per-request decision refuses it. For an owned Space that decision checks the deny list in the newest head the node holds. For a frozen Space there is no deny list, so the decision is local policy alone.

A capability on the byte plane would put Space, rights, holder and freshness metadata on the hot path and would make every store node depend on control-plane state. It would also give a frozen Space a post-publication verifier role its design removes. Neither artefact defined here is ever presented on the byte plane.

The byte-plane rule is enforced per hash population: a hash referenced only by owned v2 Spaces is served when the serving node's serving toggle is on for a Space referencing it, unless the requester is on that Space's byte-plane deny register in the newest head the node holds (no projected grant is checked); a v1 hash keeps the projected-grant gate described in `specs/authorization.md` § "Blob-Level Authorization". That gate is byte-plane behaviour this crate does not implement.

## Profiles

One protocol in three parts; a conformance claim names the parts it covers.

- **CORE** — the ciphertext plane every profile imports: blobs and manifest pages, the hash-is-capability fetch test, key derivation, the dedup domain inside a Space, verification against a root, and polite refusal. The fetch test is a byte-plane rule; it says nothing about control streams.
- **OWNED** — authority over a mutable Space: head chain and term certificates, grants and their refresh, epochs and key release, the deny hint, purge, write sequencing.
- **FROZEN** — publication once: a genesis root that is the whole history, termless receipts, coverage signalling. No heads, no terms, no epochs, no deny list, no purge.

An implementation may ship CORE plus either profile and still interoperate on the ciphertext plane. A Space's kind is carried in the artefact a peer accepts — never inferred from behaviour — so a client never has to guess what it joined. A Space is born owned or frozen; nothing converts in place.

## ALPN

- Pre-freeze ALPN identifier: `/kinhive/space/0`
- Freeze cut (first release deployed beyond owner-operated hosts): `/kinhive/space/1`

## Framing (`FRAME-1`)

A non-`irpc` peer implements this section from the text.

- **Transport.** One QUIC bidirectional stream pair per request on the `/kinhive/space/0` connection. The client sends the request body; the server sends the response on the return direction of the same stream.
- **Frame layout.** A varint length prefix, then a `postcard` body of exactly that many bytes. The varint is the LEB128 encoding `postcard` uses for every unsigned integer.
- **Ceiling.** A frame declares at most 16 777 216 bytes (16 MiB). A declaration above the ceiling is a protocol violation, and the receiver resets the stream without reading the body.
- **Discriminants.** Request enums are strictly append-only: positional `postcard` discriminants are never reordered or reused on a given ALPN.
- **Decode tolerance.** An unknown discriminant is a decode failure, not a malformed frame. The connection stays open and the failure counts against the separate decode-failure budget, so a peer that adds request types over time does not lose its connection to an older implementation.
- **Proof rule (control streams only).** Every control stream carries its authorization proof in the first request message. The receiver verifies that proof before any handler body runs or any payload byte leaves. The rule does not apply to a byte-plane fetch, because a byte-plane fetch carries no capability.
- **Empty streams.** A stream that ends before its declared frame is complete is malformed.

## Requests

Every request carries its proof first. The response travels on the return direction of the same stream pair: the varint length prefix, then one `postcard` body.

| Position | Request       | Proof        | Right | Response                                                                                           |
| -------- | ------------- | ------------ | ----- | -------------------------------------------------------------------------------------------------- |
| 0        | `WindowRenew` | owned window | Fetch | the grant's line set at the next cycle, at most 64 windows                                         |
| 1        | `Head`        | owned window | Fetch | the newest signed head this node holds for the window's Space, with its certificate chain, or none |
| 2        | `KeyRelease`  | owned window | Read  | the current key epoch's number and key                                                             |

`WindowRenew` renews the grant line the presented window belongs to. It is served only by a node holding the Space's signing material; every other node maps it to no right and refuses it with `OperationNotImplemented`. Renewal is idempotent per `(grant_id, epoch, cycle)`: presenting cycle `c` returns the set issued at cycle `c+1`, or issues it once.

`Head` returns the newest signed head the serving node holds for the presented window's Space. The owner's node serves it, and any node with serving activated that holds a verified head. A non-owner node verifies the presented window against the revoked grant ids in its newest held head instead of the issuer's deny snapshot; the grant-epoch check is the issuing node's alone.

`KeyRelease` returns the current key epoch's number and key. It is served only by the owner's node, to a window carrying Read. The key is never an older epoch: rotation re-encrypts every current page, so a reader needs only the current key.

## Admission

One accept loop serves one connection. Each turn takes one shared frame permit, reads one request, decides authorization, and releases the permit before any long-lived handler runs.

- **Shared permits.** One fair semaphore is shared by every connection the node serves. `tokio::sync::Semaphore` hands out permits in FIFO order, so a legitimate peer does not wait behind every quiet connection at once. The memory exposure is `permits × 16 MiB`, and the permit count is chosen against that product.
- **One deadline, independent of handler count.** A permit may be held across a wait the peer controls only under a read deadline that does not depend on how many handlers are active. There is no code path that waits without a deadline and no branch on the number of active handlers.
- **Timeout.** When the deadline elapses the read future is dropped, its permit is released, the stream ends, and one strike is recorded.
- **Permit scope.** The permit covers the read, the decode and the authorization decision. A long-lived handler is spawned only after the permit is released, so a running handler never holds a frame permit.
- **Refusal.** A refused request is reset with its error code before the permit is released and before any handler code runs. A refused request reaches no handler and sends no payload byte.
- **Two budgets.** Oversize frames, malformed frames, read-deadline expiries and funnel refusals count against the strike budget. Decode failures count against a separate, larger decode budget. When either budget is exhausted the connection is closed with that budget's error code.
- **Demand-scoped control connections.** A client opens a connection, performs its exchanges and closes it; the server holds no keepalive request and no server-initiated subscription. An idle connection collects one strike per read deadline and closes at the strike limit.

## Error codes

Application error codes start at 16 and are append-only: a value is assigned once and never reused. Every reset or close this protocol issues carries one of them.

| Code | Name                      | Meaning                                                               |
| ---- | ------------------------- | --------------------------------------------------------------------- |
| 16   | `ProofRefused`            | The proof did not verify, or carried no right the operation requires. |
| 17   | `OperationNotImplemented` | No implemented operation consumes the request, so no right admits it. |
| 18   | `StrikeBudgetExhausted`   | The connection reached its strike limit.                              |
| 19   | `DecodeBudgetExhausted`   | The connection reached its decode-failure limit.                      |
| 20   | `ReadDeadlineElapsed`     | A read deadline elapsed.                                              |

## Artefacts

Both artefacts are control-plane objects. Neither is ever presented on the byte plane. Each signed object signs `tag || postcard(body without signature)`, and each kind has its own tag, so a signature made for one kind never verifies as another.

`postcard` encodes a struct as its fields in declaration order, with no field names and no struct-level tag or length. Encoding and decoding therefore depend on field order, so a signed artefact carries its whole field set from its first release: adding a field later requires a new version.

### Device certificate

A certificate binds a device key to a Space anchor `K`. Only `K` issues it.

| Field        | Type          | Notes                                               |
| ------------ | ------------- | --------------------------------------------------- |
| `tag`        | bounded bytes | Always `kinhive/owner-device/v1` (23 bytes).        |
| `anchor`     | 32 bytes      | The Space id, which is `K`'s public key.            |
| `device`     | 32 bytes      | The device's public key.                            |
| `nonce`      | bounded bytes | The ceremony nonce, at most 32 bytes.               |
| `possession` | 64 bytes      | The device's signature over the possession message. |
| `signature`  | 64 bytes      | `K`'s signature over the certificate body.          |

The **possession message** is `kinhive/owner-device/v1 || postcard((anchor, device, nonce))`, signed by the device key. Verifying a certificate checks the tag, `K`'s signature over the body and the possession signature in that order.

### Owned capability window

A window is finite, bound to one holder, belongs to a grant line, and carries the grant's id and epoch.

| Field           | Type               | Notes                                                       |
| --------------- | ------------------ | ----------------------------------------------------------- |
| `version`       | `u8`               | Always 1.                                                   |
| `anchor`        | 32 bytes           | The Space id, which is `K`'s public key.                    |
| `certificate`   | device certificate | The device that issued this window.                         |
| `holder`        | 32 bytes           | The peer this window is bound to.                           |
| `rights`        | one byte           | A valid window rights set (see § Rights).                   |
| `write_scope`   | optional entry set | The entries Write may touch; present exactly when Write is. |
| `not_before`    | `u64` seconds      | First valid second, inclusive.                              |
| `expiry`        | `u64` seconds      | First invalid second, exclusive.                            |
| `capability_id` | 16 bytes           | The identifier of this window.                              |
| `line_id`       | 16 bytes           | The grant line this window belongs to.                      |
| `grant_id`      | 16 bytes           | The grant this window was issued under.                     |
| `cycle`         | `u64`              | Zero for the first window of a line.                        |
| `epoch`         | `u64`              | The grant's epoch at issuance; zero until a path bumps it.  |
| `predecessor`   | optional 16 bytes  | The previous cycle's capability id.                         |
| `extension`     | optional extension | Present when a line resumes after dormancy.                 |
| `signature`     | 64 bytes           | The certified device's signature over the body.             |

An **extension** carries `expired_cycle` (`u64`), `holder_nonce` (bounded bytes, at most 32) and `holder_signature` (64 bytes). The holder signs `kinhive/window-extension/v1 || postcard((line_id, expired_cycle, holder_nonce))`.

The **write scope** is a tagged set of at most 64 entries occupying at most 4 096 postcard bytes. A plain entry carries a canonical path prefix of at most 1 024 bytes; a hashed entry carries a `u16` depth and a 32-byte chain hash, and is required for a path longer than a plain entry may be. A canonical path is valid UTF-8 with no NUL byte, at most 256 components of at most 1 020 bytes each, joined by a single `/`, with no leading, trailing or doubled separator and no `.` or `..` component. The chain starts at `h_0 = BLAKE3-256("kinhive/write-scope/v1")` and continues `h_i = BLAKE3-256(h_{i-1} ‖ len(component_i) ‖ component_i)`, where `len` is a `u32` little-endian. `h_0` is fixed, so the same path hashes to the same value in every Space and a hashed entry is not confidential. A hashed entry at depth `i` covers exactly the subtree at the path whose chain reaches `h_i`; the whole Space is the single hashed entry at depth zero (`h_0`), and a depth-zero entry carrying any other hash is malformed. A plain entry matches on component boundaries only, so `docs` covers `docs/a` and not `docsx`. A path that is not canonical is covered by nothing.

Verifying a window checks, in order: the version; that the certificate's anchor equals the window's anchor; the certificate; that the window is signed by the certified device; that the holder equals the authenticated peer; that the current time lies in `[not_before - skew, expiry + skew)`; that the interval is non-empty and at most 31 622 400 seconds; that the line shape holds; that the scope is present exactly when Write is; that an extension's nonce is signed by the holder and names a lower cycle; that none of the grant id, the line id, the capability id and the device key is denied; and that the grant is known and the window carries its current epoch. An unknown grant, an older epoch and a newer epoch are all refused. Verification performs no I/O and reads no clock: the time, the skew allowance and the deny inputs, the grant's current epoch among them, are arguments.

The line shape is: cycle zero carries no predecessor, every later cycle carries one, and an extension's expired cycle is below the window's cycle.

### Term certificate

A term certificate is signed by `K` and names the one device allowed to sequence an owned Space at one term.

| Field        | Type                   | Notes                                                  |
| ------------ | ---------------------- | ------------------------------------------------------ |
| `version`    | `u8`                   | Always 1.                                              |
| `space`      | 32 bytes               | The Space key `K`.                                     |
| `device`     | 32 bytes               | The device allowed to sequence at this term.           |
| `term`       | `u64`                  | The term number; every head carries its term.          |
| `device_set` | optional bounded bytes | Reserved for a later automatic handover; absent today. |
| `signature`  | 64 bytes               | `K`'s signature over the body.                         |

The signing payload is `kinhive/term-certificate/v1 || postcard(body without signature)`.

### Manifest head

A manifest head is one signed record per sequenced change of an owned v2 Space.

| Field           | Type                           | Notes                                                           |
| --------------- | ------------------------------ | --------------------------------------------------------------- |
| `version`       | `u8`                           | Always 1.                                                       |
| `space`         | 32 bytes                       | The Space key `K`.                                              |
| `term`          | `u64`                          | The sequencer's term, from its term certificate.                |
| `key_epoch`     | `u64`                          | The epoch key the snapshot pages are encrypted under.           |
| `seq`           | `u64`                          | Dense sequence number, one per sequenced change.                |
| `root`          | 32 bytes                       | BLAKE3 hash of the snapshot index blob.                         |
| `prev`          | optional 32 bytes              | The previous head's hash; absent exactly for `seq == 0`.        |
| `timestamp`     | `u64` seconds                  | When the head was signed.                                       |
| `envelopes`     | optional 32 bytes              | Hash of the K2 envelope-set blob; absent when K2 is off.        |
| `denied_grants` | bounded list of 16-byte ids    | Revoked grant ids, at most 128 entries.                         |
| `denied_nodes`  | bounded list of 32-byte hashes | Per-Space keyed hashes of denied node ids, at most 128 entries. |
| `signature`     | 64 bytes                       | The certified device's signature over the body.                 |

A signed head travels with its certificate chain: the device certificate, the term certificate and the signature. The signing payload is `kinhive/manifest-head/v1 || postcard(body without signature)`, signed by the certified device. The hash of a head is `BLAKE3(kinhive/manifest-head/v1 || postcard(body without signature))`, which is what the next head's `prev` names. Every head carries its term and the chain is verified against `K`: the term certificate under `K`, the device certificate under `K`, both naming the same device, then the head signature by that device.

Accepting a head keeps the highest valid `(term, seq)`, term first; rejects any head whose term is below the highest term seen; and halts the Space's sync on equivocation: two heads with the same `(term, seq)` and different roots. `denied_nodes` carries `keyed_hash(tag = "kinhive/head-deny-node/v1", K, node id)` = BLAKE3 keyed with `K` over `tag || node id`.

### Manifest pages and snapshot index

A snapshot is a set of pages, one per path bucket and part, with a Merkle root over the page hashes.

| Page field | Type                           | Notes                                                                                                |
| ---------- | ------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `version`  | `u8`                           | Always 1.                                                                                            |
| `bucket`   | `u16`                          | The path bucket: first two bytes of `BLAKE3("kinhive/page-bucket/v1" \|\| path)` reduced modulo 256. |
| `part`     | `u16`                          | The part of the bucket, zero unless the bucket outgrew one page.                                     |
| `storage`  | bounded list of `(hash, size)` | The ciphertext hashes and sizes of the page's live entries, plaintext, at most 2 048 entries.        |
| `meaning`  | bounded bytes                  | The entries, encrypted with AES-256-GCM-SIV.                                                         |

The meaning section's AAD is `kinhive/manifest-page/v1 || version || bucket || part` with a fixed nonce, so the encryption is deterministic: the same entries under the same epoch key produce the same ciphertext and page hash, and a rotated key changes every page hash. A page hash is `BLAKE3` of the encoded page blob. An entry holds the path, its state and the sequence number of the head that last changed it. A present file carries its size, mtime, content key and ciphertext list; an empty file is a present entry with size zero and no ciphertext reference, never a tombstone; a tombstone keeps the removed version's size, content key and ciphertext list so undelete can restore the version.

The snapshot index blob is addressed by the head's `root` and hashes to it:

| Field         | Type                                         | Notes                                    |
| ------------- | -------------------------------------------- | ---------------------------------------- |
| `version`     | `u8`                                         | Always 1.                                |
| `key_epoch`   | `u64`                                        | The epoch the pages are encrypted under. |
| `merkle_root` | 32 bytes                                     | Merkle root over the page hashes.        |
| `pages`       | bounded list of `(bucket, part, hash, size)` | At most 2 048 pages.                     |

Merkle leaves are `BLAKE3(kinhive/page-leaf/v1 || page hash)`; interior nodes are `BLAKE3(kinhive/page-node/v1 || left || right)`; an odd node at any level is carried up unchanged.

### Content chunk framing

File content is encrypted as chunked AES-256-GCM: the ciphertext blob carries a version byte, the plaintext length, the chunk count and one length-prefixed ciphertext per chunk of at most 256 KiB of plaintext. Chunk `i` uses nonce `0^4 || i` (eight bytes big-endian) and AAD `kinhive/content-chunk/v1 || i || chunk_count || plaintext_len` (little-endian), so a reordered, dropped or padded chunk fails. The content key of a version is `BLAKE3_keyed(Space secret, "kinhive/content-key/v1" || plaintext_hash)`. The framing is sequential — each chunk's length prefix sits directly before its ciphertext — so sealing and opening proceed one chunk at a time and never hold the whole content in memory.

### K2 key envelope

For K2, the owner seals an epoch key to a holder's endpoint key.

| Field        | Type          | Notes                                   |
| ------------ | ------------- | --------------------------------------- |
| `version`    | `u8`          | Always 1.                               |
| `lookup`     | 32 bytes      | The holder's envelope lookup hash.      |
| `ephemeral`  | 32 bytes      | The ephemeral X25519 public key.        |
| `nonce`      | 12 bytes      | The AES-256-GCM nonce.                  |
| `ciphertext` | bounded bytes | The sealed epoch key, at most 64 bytes. |

The lookup key is `keyed_hash(tag = "kinhive/envelope-lookup/v1", K, node id)`, distinct from the deny tag. The holder's endpoint key is converted from Ed25519 to X25519; the sealing key is `BLAKE3("kinhive/key-envelope/v1" || shared_secret || lookup || ephemeral || K)`; AES-256-GCM encrypts the epoch key with the lookup key as associated data.

### Frozen receipt

A receipt binds one holder to one publication `(K, R)`. It is termless by type: it has no expiry, no window, no line and no issuance chain, and `K` signs it directly.

| Field        | Type     | Notes                                              |
| ------------ | -------- | -------------------------------------------------- |
| `version`    | `u8`     | Always 1.                                          |
| `space`      | 32 bytes | The publication key `K`.                           |
| `root`       | 32 bytes | The publication root `R`.                          |
| `holder`     | 32 bytes | The holder the receipt names.                      |
| `rights`     | one byte | Fetch always; Read when key material was released. |
| `receipt_id` | 16 bytes | The identifier of this receipt.                    |
| `issued_at`  | `u64`    | The second at which `K` issued the receipt.        |
| `signature`  | 64 bytes | `K`'s signature over the body.                     |

Verifying a receipt checks the version, the `(K, R)` binding and the signature under `K`, and nothing else: no clock, no deny list, no holder check and no freshness. The holder field records consent and coverage; after publication the key material is bearer material, and no verifier role remains to enforce holder binding.

Because a receipt binds `(K, R)`, a second frozen bundle under the same `K` is a different publication, never a new version of the first.

## Rights

Three rights are owner-minted. Catalog visibility and `Store` are not among them.

| Right | Bit | Implies | What it authorizes                                                                        |
| ----- | --- | ------- | ----------------------------------------------------------------------------------------- |
| Fetch | 1   | —       | Learn heads, catalog entries and content hashes from which ciphertext is fetched by hash. |
| Read  | 2   | Fetch   | Receive key material for the ciphertext the holder may fetch.                             |
| Write | 4   | Read    | Submit changes, including tombstones, under the window's write scope.                     |

The only valid window rights sets are `{Fetch}`, `{Fetch, Read}` and `{Fetch, Read, Write}`. The rights field is one bitfield byte, and decoding rejects any other pattern. Read without Fetch and Write without Read are refused rather than inferred, so a verifier never guesses what a combination means. The write scope is present if and only if Write is present.

A receipt accepts only `{Fetch}` and `{Fetch, Read}`. It never carries Write, because a frozen Space never changes.

A right that no implemented operation consumes is refused when a request tries to use it, never silently accepted. A verified right is never stored as session authority beyond the single request it admitted.

- **Discover is not a right.** Catalog visibility is the serving node's policy: an owned Space is listed only by the owner's own nodes, and a holder does not list an owned Space it does not own. A frozen Space may appear as a distinct receipt-free offer keyed by `(K, R)`, which is a local offer and not a grant.
- **Store is not a right.** It is a provider-minted contract over the provider's own disk, minted by the provider to the owner, and it never enters a window.

## Bounds

Every variable-length field is capped, and the cap is checked before the decoder reserves memory for the declared length. All caps below are the crate's constants.

| Field                        | Bound                                                                                                                                            |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Frame body                   | 16 777 216 bytes (16 MiB).                                                                                                                       |
| Certificate `tag`            | 32 bytes.                                                                                                                                        |
| Certificate `nonce`          | 32 bytes.                                                                                                                                        |
| Extension `holder_nonce`     | 32 bytes.                                                                                                                                        |
| Write scope                  | 64 entries, and at most 4 096 bytes of postcard encoding.                                                                                        |
| Plain write-scope entry      | 1 024 bytes.                                                                                                                                     |
| Write-scope path             | 16 384 bytes, at most 256 components of at most 1 020 bytes each.                                                                                |
| Owned window                 | 5 120 bytes, body and signature included.                                                                                                        |
| Capability, line, receipt id | 16 bytes.                                                                                                                                        |
| Space id, device key, holder | 32 bytes.                                                                                                                                        |
| Publication root             | 32 bytes.                                                                                                                                        |
| Signature                    | 64 bytes.                                                                                                                                        |
| Timestamp                    | `u64` seconds since the Unix epoch.                                                                                                              |
| Window interval              | 31 622 400 seconds (twelve months, expressed as 366 days so no calendar count can exceed it).                                                    |
| Manifest head                | 32 768 bytes, certificate chain included.                                                                                                        |
| Head deny register           | 128 entries each (grant ids 16 bytes, node hashes 32 bytes).                                                                                     |
| Term-certificate device set  | 256 bytes.                                                                                                                                       |
| Manifest page                | 2 097 152 bytes encoded; at most 256 entries; meaning plaintext at most 1 048 576 bytes; storage section at most 2 048 references.               |
| Snapshot index               | 131 072 bytes; at most 2 048 pages.                                                                                                              |
| Entry path                   | 16 384 bytes.                                                                                                                                    |
| Entry ciphertext references  | 64 per entry.                                                                                                                                    |
| Content chunk                | 256 KiB of plaintext per chunk; the chunk count is a `u32` with no smaller cap, so a file is bounded by the filesystem its Space is mirrored on. |
| K2 envelope ciphertext       | 64 bytes.                                                                                                                                        |
