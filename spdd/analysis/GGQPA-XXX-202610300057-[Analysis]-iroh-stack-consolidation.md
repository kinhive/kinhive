# [Analysis] Iroh stack consolidation — should Kinhive build its own iroh-based protocol layer?

> **Revision R2 (2026-10-30):** updated in response to the owner's review of the analysis (eight points); see § 9.

| Field                    | Value                                                                                                                                                                                                                                                                                                                                |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| ID                       | GGQPA-XXX-202610300057                                                                                                                                                                                                                                                                                                               |
| Type                     | Strategic decision analysis (conceptual — no code in this change)                                                                                                                                                                                                                                                                    |
| Status                   | Proposed — awaiting owner decision                                                                                                                                                                                                                                                                                                   |
| Date                     | 2026-10-30                                                                                                                                                                                                                                                                                                                           |
| Input                    | `.brief-iroh-analysis.md` (owner brief, repository root)                                                                                                                                                                                                                                                                             |
| Outline                  | The brief names a canonical analysis outline stored outside this repository. It could not be read from this environment, so this document follows the in-repo template `.github/copilot-prompts/spdd-analysis.md` (sections 1–8), with extra subsections for candidate scoring and, since R2, a section on the owner's review (§ 9). |
| Scope                    | iroh-docs, iroh-blobs, iroh-gossip, Cedar, the three app ALPNs (`/kinhive/entitlement-claim/1`, `/kinhive/trust-announce/1`, `/kinhive/content-announce/1`), the entitlement / ticket / grant / trust model, and the owner's future plans P1–P3                                                                             |
| Follow-on classification | **SPDD full** for every phase from Phase 1 on (new protocol, persistence, cross-module logic, spec changes — § 6.13). Phase 0 (dependency patch, tests, doc fixes) can ship as SPDD lightweight.                                                                                                                                     |

> **Decision at a glance**
>
> **Recommendation: Candidate D — a capability-native Space Protocol built directly on iroh 1.x.**
>
> - Replace iroh-docs and iroh-gossip with an owner-sequenced, end-to-end-encrypted Space manifest protocol on its own ALPN.
> - Keep iroh-blobs, but only as a transport for ciphertext.
> - Replace "Read = NamespaceId" and "Write = namespace secret" with owner-minted capabilities. Each capability is bound to one holder and can be attenuated (narrowed). The rights are Discover, Fetch, Serve, Read, Write and Delete, plus an opt-in Mint right for delegated minting and a Store right that the storage provider mints.
> - Make Read mean "receives key material" (key release).
> - Reduce Cedar to an owner-local mint policy that is never on the wire, and delete it at Phase 5 unless Story 33's granular scopes demonstrably need a policy language (§ 6.10).
>
> **Act now, whatever the decision (Phase 0).** The shipped iroh-docs 0.101.0 lets any peer that holds a ticket for one Space enumerate the metadata of every Space on the node. The upstream fix (n0-computer/iroh-docs#117) is merged but not released. Separately, the default `Open` peer mode never stops a revoked peer from reconnecting. Patch, test and change the default before anything else.
>
> **Rejected candidates:**
>
> - **A (keep and consolidate):** content stays plaintext, and authority is a bearer token (whoever holds the NamespaceId has it). It cannot express Fetch-without-Read without a fork, and a NamespaceId, once given out, can be passed on.
> - **B (own protocol, ACL authority, Cedar on the request path):** keeps the invariants but fails P1, and leaks the member list to storage providers.
> - **C (Willow):** the closest model, but there is no usable Rust sync on iroh 1.x today: iroh-willow is pinned to iroh 0.34, and confidential sync is still a Proposal. Meadowcap delegation is also on for every holder and ends only by expiry, whereas D makes delegation an opt-in, chain-revocable Mint right.
>
> D keeps its data shapes Willow-compatible, so switching to C later stays cheap.
>
> **Owner review (R2, § 9):** the candidate choice is unchanged. D absorbs the review as scoped extensions: two per-share re-share modes, an opt-in Mint right, Delete kept separate from Write plus a create-only caveat, a staged path to multi-writer, tiered existence privacy, and a reusable-library design for the protocol crate.

---

## 1. Business Input

### 1.1 Owner question (verbatim from the brief)

> "Looking at the whole way iroh is used (and planned to be used) in the project — does an idea emerge of building an own library (based on iroh) to replace iroh-docs, iroh-blobs, iroh-gossip, maybe also Cedar? Or some other kind of consolidation of them? I feel I keep adding dependencies that only partially fulfil the requirements and adapting them is getting painful. Remember the project's main assumptions: one-way trust and privacy first. Maybe the iroh upgrade unlocked something? Maybe new iroh-based libraries do these jobs better? Do not dodge change by saying 'fewer hours than rebuilding on Y' — the project is private, nobody uses it, AI agents rewrite fast. You may propose disruptive ideas."

### 1.2 Invariants every candidate must preserve (verbatim from the brief)

1. "**One-way (directional) trust.** The owner is the only source of grants and permissions. Permissions must NEVER propagate peer-to-peer. A grant is a local, owner-authored edge; revocation authority stays strictly on the granting side. The normative statements live in `specs/authorization.md` § "Directional Trust Model" (trust is directional, not bilateral) and the deny-by-default rules (AUTH-\*); see also the archived Story 18 and the GGQPA-018 directional-trust canvases under `spdd/prompt/`. NOTE: an older doc index points at `spec/design-principles.md` — that file does not exist in this repo; if the principles deserve their own normative doc, record that as a documentation gap in the analysis."
2. "**Privacy first.** Deny-by-default everywhere; content and metadata always behind entitlements; minimal information leakage to unauthorized peers; no open discovery of content; fail-closed on errors."
3. "Continuous folder sync (Spaces) with invite-based sharing, read-only joins, revocable app-level write edges, event-sourced state (events → reducers → projections), and per-entitlement lifecycle (use count, expiry, revoke cascades)."

The documentation gap is confirmed: `spec/design-principles.md` does not exist (there is no `spec/` directory; the specs live in `specs/`). It is recorded in § 7.6.

### 1.3 Owner preferences and future product plans (verbatim from the brief)

The brief introduces P1–P3 with: "These are not hypotheticals — they are the roadmap, and the architecture decision must make them NATURAL, not bolted on later:"

- **P1** — "**Capability-based access control is the owner's stated preference.** Evaluate capability systems seriously (Meadowcap-style owned/communal capabilities with attenuation and one-way delegation, UCAN-style attenuable tokens, owner-signed cap chains) against the current Cedar + entitlement model and against ring/ACL models. Capabilities must be: owner-mintable, attenuable (delegate a strict subset), non-forgeable by holders, and revocable or lazily-revocable (expiry/epochs). A capability held by a peer MUST NOT become authority for that peer to mint onward authority beyond its own attenuation (one-way trust at the capability layer)."
- **P2** — "**Sharing free disk space** (future): peers contribute spare storage to hold OTHER peers' content — a storage-pooling direction. Implies: storage providers hold OPAQUE content (ciphertext), can store and re-serve bytes with zero read ability, quotas/accounting of contributed space, and availability that survives the content owner going offline (note the link to merged Story 99 — this is its generalization)."
- **P3** — "**"Pull only" rights (backup / optional mirroring)** (future): a peer may FETCH content for backup — and optionally mirror it onward — but CANNOT read (decrypt) it. This splits today's single "Read" notion into at least: **Fetch** (pull ciphertext bytes), **Serve/Mirror** (re-offer those bytes to others), and **Read/Decrypt** (receive the key material). Backup and mirror peers hold ciphertext only; key release is the read capability and is decided by the owner side."

The brief draws these consequences (verbatim):

1. "Content becomes end-to-end encrypted (per-Space content keys or per-blob keys), with key distribution SEPARATED from byte transport. What does this do to the current plaintext-per-entitlement blob model (`blob_auth`, multi-source download, content announce) and to conflict resolution / FS materialization?"
2. "The rights vocabulary becomes capability-shaped: Fetch / Serve / Read / Write / Delete (and who may mint/attenuate each). Map today's entitlement/ticket/grant/trust model onto it explicitly (a mapping table in the analysis)."
3. "Revocation semantics for keys (epoch rotation, lazy revocation, re-encryption costs) must be addressed — compare with prior art: kith (epoch-key rotation, signed membership log), lait (key rotation, lazy revocation)."
4. "Storage providers and backup/mirror peers are THIRD PARTIES in the trust sense: they must not be able to read, and must not be able to grant anything. Privacy-first means they learn minimal metadata (what does "minimal" cost in protocol design?)."
5. "P2/P3 interact with Stories 96–99 and with the availability story: the mirror set IS the availability story's provider set."

Story 99 is still in `Draft` in this repository (`requirements/[User-story-99]availability-after-origin-departure.md`). The brief calls it "merged", which most likely refers to the story document being merged, not the feature being implemented. See § 2.1.

### 1.4 What this analysis must deliver (summary of the brief's required content)

- 2–4 candidates, which must include (a) keep and consolidate, (b) own protocol crate, (c) Willow / Meadowcap, (d) a disruptive option. Each needs a stack diagram, pros and cons, and an assessment of whether it preserves the invariants.
- An explicit decision on Cedar: keep, replace or reduce. This includes Cedar as a policy engine versus capabilities as the object model; pick one.
- Scoring of every candidate against P1/P2/P3. Disqualifier: the candidate cannot express Fetch-without-Read plus third-party ciphertext storage. Also required: a rights-mapping table, and an E2EE key-flow diagram for every candidate that claims P2/P3.
- The fate of iroh-gossip under each candidate, and each candidate's effect on Stories 96–99 and on the revocation / entitlement model.
- One recommendation, a phased migration sketch and a falsification note.
- Risks and gaps, including the items that must be prototyped or measured first.
- A side-by-side comparison diagram, the documentation gap above, and answers to "did the iroh upgrade unlock something?" and "do new iroh-based libraries do the job better?".

The traceability table in § 7.8 maps each requirement to the section that covers it.

### 1.5 Method and conventions

- **Code claims:** cite `path:line` against the working tree at the time of writing. Git history was not consulted and no git operations were run. Line numbers marked `~` are within ±3 lines.
- **Ecosystem claims:** cite a URL (Appendix A).
  - Crate versions and dates come from the crates.io API.
  - The state of upstream repositories comes from read-only GitHub API queries.
- **Unverified items:** statements from the brief that could not be checked independently are marked _(per brief)_ and repeated in § 7.7.
- **Effort:** never used as a reason to keep or reject an option, per the owner's instruction. Effort shows up only as delivery **risk** (§ 7.3).
- **Scoring scale:**
  - **Yes**: natural, or preserved by construction.
  - **Partial**: achievable with additions, or with a stated weakness.
  - **No**: cannot be expressed without replacing the component.
- **Placeholders:** hosts are named `host-a`, `host-b`, `host-c`, …. No real infrastructure data appears in this document.

---

## 2. Linked Work Items

### 2.1 User stories (`requirements/`)

| Story | File                                                       | State / Readiness (excerpt)                                                                                                                                               | Why it matters here                                                                                                                                                                                                                                                          |
| ----- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 17    | `[User-story-17]backup-space-model.md`                     | Draft — "Needs SPDD full cycle"                                                                                                                                           | Origin of P3. Line 17: "Backup provider stores encrypted blobs — cannot read content". Encryption is planned as Phase 3 (line 42), with a per-Space key derived from the Space keypair (line 45) via HKDF (line 71). Today the Space keypair is the iroh-docs namespace key. |
| 18    | `spdd/archive/User-story-18/`                              | Archived (implemented)                                                                                                                                                    | Directional trust (TrustCaps). This is the normative root of Invariant 1.                                                                                                                                                                                                    |
| 33    | `[User-story-33]granular-trust-scope-patterns.md`          | Draft — "Needs design - Cedar-based approach selected, policy templates to define"                                                                                        | The only planned growth path for Cedar. It shapes the Cedar decision (§ 6.10).                                                                                                                                                                                               |
| 70    | `[User-story-70]three-peer-scenario-tests.md`              | Defined — "Ready to implement"                                                                                                                                            | The parity harness that every migration phase must pass (§ 6.13, § 7.5).                                                                                                                                                                                                     |
| 79    | `[User-story-79]transitive-reshare-write-forward.md`       | Draft — "DESIGN UNDECIDED — the owner wants more comparisons before choosing the write model (native iroh-blobs vs app-level write; variants W1/W2/W3; Candidate A vs D)" | The write model. This analysis resolves it in favour of W1 under the recommended candidate (§ 6.5.5).                                                                                                                                                                        |
| 85    | `[User-story-85]restart-stops-live-sync.md`                | Done — "Fix shipped in PR #72"                                                                                                                                            | A lifecycle pain specific to iroh-docs: the live engine keeps its state in memory (§ 4.6).                                                                                                                                                                                   |
| 86    | `[User-story-86]purge-share-end-to-end.md`                 | Defined — "Ready to take"                                                                                                                                                 | Purge semantics. Under E2EE, purge becomes crypto-shredding plus a best-effort delete (§ 6.5.6).                                                                                                                                                                             |
| 88    | `[User-story-88]per-entitlement-revocation-cascade.md`     | Defined — "Ready to take"                                                                                                                                                 | Revocation cascade. It maps onto capability revocation (§ 5.6).                                                                                                                                                                                                              |
| 91    | `[User-story-91]peer-opt-out-of-destructive-operations.md` | Deferred — "Analysis-only, low priority"                                                                                                                                  | Delete semantics on mirrors (§ 6.9).                                                                                                                                                                                                                                         |
| 96    | `[User-story-96]iroh-relay-configuration.md`               | Draft — "Outline only — needs owner prioritization, then a design pass on startup validation and the residual n0 discovery dependency"                                    | Relays and discovery are a metadata channel for the privacy invariant (§ 6.5.8, § 6.9).                                                                                                                                                                                      |
| 97    | `[User-story-97]peer-groups-as-grant-targets.md`           | Draft — "Outline only — three design decisions are open (group scope, interaction with Story 88, permission vocabulary)"                                                  | The "permission vocabulary" decision is settled by § 5.5. Groups become mint target sets.                                                                                                                                                                                    |
| 98    | `[User-story-98]accessible-content-catalog.md`             | Draft — "protocol placement (new ALPN vs extension of the entitlement-claim exchange) and the operator-facing variant are open"                                           | The Discover right and the catalog. In D the Space ALPN settles protocol placement (§ 6.9).                                                                                                                                                                                  |
| 99    | `[User-story-99]availability-after-origin-departure.md`    | Draft — "the availability vs purge/retention tension is the main open design question ... alongside Stories 86 and 91"                                                    | P2 generalises this story. The mirror set is its provider set (brief consequence 5).                                                                                                                                                                                         |

### 2.2 Prior analyses (`spdd/analysis/`)

| Analysis                                                                          | Relevance                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `01-content-sharing-design.md`, `02-backup-space-design.md`                       | Future-facing design documents. `02` is marked "Design document — not yet implemented" and already plans quotas for backup spaces. P2/P3 generalise it.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `03-connection-security-design.md`                                                | Security model and trust assumptions. Line 235 states "Unknown peers are **always rejected**". The default `Open` mode contradicts this (§ 4.5, § 4.7).                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `GGQPA-XXX-202605031500-[Analysis]-project-assessment-and-trusted-peer-design.md` | Already names P3 as a constraint that must not be blocked. Line 16: "Encrypted storage where host can't read files (pull-only entitlement) — must not be blocked". Line 281: "Backup host can only serve blobs, not read them". Line 289: "Encrypted blobs have different hashes than plaintext → backup dedup needs either convergent encryption or an indirection layer". Line 290: "Provider abstraction must be pluggable ... Currently tightly coupled to iroh-docs". Line 291: a new Cedar action "Store" is needed, distinct from "Read", because the Cedar schema only has "Join". |
| `GGQPA-XXX-202605091500-[Analysis]-bilateral-trust-and-sharing-primitives.md`     | The Protocol Layer Vision (lines 201–244): the protocol layer "should be extracted as an independent artifact". Lines 77–82: invites are always read-only and write is a separate `can_author`. Line 265: "a storage provider is just a peer with `can_sync_from: true` trust and content availability, without authorship". D implements this vision.                                                                                                                                                                                                                                     |
| `GGQPA-XXX-202605030950-[Analysis]-backend-crate-splitting-postponed.md`          | Postponed crate splitting until one of these occurs: a second binary or library consumer, compile-time pressure, or ownership. A protocol crate meets the "library consumer" condition (§ 6.13, Phase 1).                                                                                                                                                                                                                                                                                                                                                                                  |
| `GGQPA-XXX-202605030930-[Analysis]-early-connection-auth-roadmap.md`              | Records that `after_handshake` auth is defence in depth only ("endpoint already responded") and recommends an `IncomingFilter` allowlist. This is relevant to the requester-visibility residue (§ 6.5.8).                                                                                                                                                                                                                                                                                                                                                                                  |
| `GGQPA-XXX-202605041000-[Analysis]-ticket-re-sharing-without-revocation.md`       | Ticket re-issue friction (409 on Claimed/Revoked/Expired). The 409-on-revoked path still exists (`share_service.rs` ~1285). Capability mint records remove the "one ticket per doc, mode and node" coupling.                                                                                                                                                                                                                                                                                                                                                                               |
| `GGQPA-XXX-202605041100-[Analysis]-ticket-revoke-sync-stop-impact.md`             | Earlier finding: revocation stops sync for the whole document because sync tasks were keyed by `NamespaceId`, not by peer. This is another symptom of authority keyed on namespaces rather than holders. Not re-verified against current code; listed for context.                                                                                                                                                                                                                                                                                                                         |
| `GGQPA-XXX-202610232337-[Analysis]-upgrade-iroh-family-to-1-4-x.md`               | The upgrade that brought iroh 1.4.1, iroh-blobs 0.103.1, iroh-docs 0.101.0 and iroh-gossip 0.101.0. Input to § 6.11.                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `GGQPA-XXX-202610251130-[Analysis]-transitive-reshare-privacy.md`                 | Candidate D (reshare through a namespace owned by B) for Story 79. Superseded in scope by this analysis's capability model.                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `GGQPA-XXX-202610251423-[Analysis]-native-blobs-revocable-auth.md`                | The W1 write model (app-level write submitted to the owner). It is the write path adopted in § 6.5.5.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `GGQPA-XXX-202610251439-[Analysis]-story79-revocable-write-model-redesign.md`     | V1, Write = possession of the namespace secret, is shown to be unrevocable. Confirmed here as finding F4.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

### 2.3 Canvases, specs, instructions

- **Canvases:**
  - Directional trust: `spdd/prompt/GGQPA-018-202605091800-[Canvas]-directional-trust-phase1.md`, `GGQPA-018-202605112000-[Canvas]-directional-trust-phase2.md` and `GGQPA-018-202605162200-[Canvas]-directional-trust-phase3-4.md`.
  - Multi-source retrieval: `GGQPA-014-S4-202605162300-[Canvas]-multi-source-blob-retrieval.md`, `GGQPA-014-S5-202605170100-[Canvas]-provider-announcement-protocol.md` and `GGQPA-014-S6-202605170100-[Canvas]-download-scheduling.md`.
  - The live-sync defect: `GGQPA-024-202610281200-[Defect]-live-sync-after-restart.md`.
- **Living specs:**
  - `specs/authorization.md`;
  - `specs/sync-reconciliation.md`;
  - `specs/space-identity.md`;
  - `specs/ticket-lifecycle.md`;
  - `specs/watcher-behavior.md` (not affected beyond materialisation).
- **Instructions read:** `.github/copilot-instructions.md`, `.github/instructions/backend.instructions.md` (event sourcing is the default; boundaries for `fs` / `sync` / `reconciler` / `mirror_state`) and `.github/instructions/services.instructions.md` (thin handlers, business logic in services).

---

## 3. Project Fingerprint

| Aspect          | Observation                                                                                                                                                                                                                         | Evidence                                                                            |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Product         | Kinhive. Repository `kinhive`, a pnpm monorepo: a Rust backend plus a Ripple/TSRX web app with an Express proxy.                                                                                                          | `README.md`, `.github/copilot-instructions.md`                                      |
| Backend crate   | `backend-rs` 0.1.0, edition 2024, plus the `health-probe` binary                                                                                                                                                                    | `packages/backend/Cargo.toml:2-4`, `:37-39`                                         |
| iroh family     | iroh 1.4.1, iroh-blobs 0.103.1, iroh-docs 0.101.0, iroh-gossip 0.101.0                                                                                                                                                              | `packages/backend/Cargo.toml:16`, `:18`, `:19`, `:20`                               |
| Policy engine   | cedar-policy, requirement "4.9", resolved to 4.14.0 in `Cargo.lock` (also the latest on crates.io)                                                                                                                                  | `packages/backend/Cargo.toml:23`, `Cargo.lock`                                      |
| Other core deps | axum 0.8.8, rusqlite 0.39, tokio 1.50                                                                                                                                                                                               | `packages/backend/Cargo.toml`                                                       |
| State model     | Event sourcing: `emit_strict` → pure reducers → projection caches. Cedar policy text is regenerated from typed constraints.                                                                                                         | `.github/instructions/backend.instructions.md`, `src/store/projection_cache.rs:642` |
| Cryptography    | No encryption primitive anywhere in backend sources or manifests (searched for aead, chacha, hkdf, x25519, encrypt). Content is plaintext at rest and to every peer that passes the gates. Transport is protected only by QUIC/TLS. | search over `packages/backend/src`, `packages/backend/Cargo.toml`                   |
| Tests           | 35 integration test files in `packages/backend/tests/`. Counts include common helpers: 9 reference `iroh_docs`, 6 `iroh_blobs`, 3 `iroh_gossip`.                                                                                    | `packages/backend/tests/*.rs`                                                       |
| Build pressure  | The root manifest notes OOM risk in small containers caused by heavy crates (iroh, cedar-policy-core).                                                                                                                              | `Cargo.toml:7-18`                                                                   |
| Sync cadence    | Mirror sync loop every 3 s                                                                                                                                                                                                          | `packages/backend/src/config.rs:149`                                                |
| Boundaries      | `domain/`, `handlers/`, `services/`, `store/`, `protocol/`, `sync/`, `fs/`, `reconciler.rs`                                                                                                                                         | `.github/copilot-instructions.md` → Architecture                                    |

---

## 4. Relevant Codebase Surface

### 4.1 Usage map — what each dependency actually does for Kinhive

Paths are relative to `packages/backend/src/`.

| Component                         | Source files that use it                                                                                                                                                                                                                                 | Role in Kinhive                                                                                                                                                                                                                                                                                                                                                                                                           | Gate in front of it                                                                             |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| iroh-docs 0.101.0                 | 11 files: `auth.rs`, `domain/space.rs`, `fs/watcher.rs`, `handlers/join_pipeline.rs`, `handlers/peer_api.rs`, `handlers/tickets.rs`, `lib.rs`, `services/invite_service.rs`, `services/peer_service.rs`, `services/share_service.rs`, `sync/progress.rs` | Several roles. **Space identity**: `Space.id: iroh_docs::NamespaceId` (`domain/space.rs:24`). **Metadata replica**: path → hash entries. **Capability model**: Read = NamespaceId, Write = namespace secret. **DocTicket**, built by the joiner at redemption (`services/invite_service.rs:120-123`). **Live sync engine**. **Per-Space authors** (`share_service.rs:1016`). The persistent store is opened at `lib.rs:429`. | AuthHook, which defaults to `Open`, then iroh-docs' own `accept_request`                        |
| iroh-blobs 0.103.1                | 5 files: `auth.rs`, `blob_auth.rs`, `lib.rs`, `services/share_service.rs`, `sync/multi_source_download.rs`                                                                                                                                               | One `FsStore` shared by every Space (`lib.rs:424`). Content transfer and multi-source download (`share_service.rs:481`). Rebuild of the blob-share index (`share_service.rs:115`, called at `lib.rs:553`).                                                                                                                                                                                                                   | AuthHook, then `blob_auth`, which intercepts each request per hash (`blob_auth.rs:367-376`)     |
| iroh-gossip 0.101.0               | 2 files: `auth.rs`, `lib.rs`                                                                                                                                                                                                                             | Only a dependency of docs live sync (`Gossip::builder` at `lib.rs:427`, router accept at `lib.rs:484`). Kinhive subscribes to no gossip topic of its own.                                                                                                                                                                                                                                                                 | AuthHook                                                                                        |
| cedar-policy 4.14.0               | 1 file: `domain/ticket_policy.rs`                                                                                                                                                                                                                        | Ticket join constraints `MaxUses` and `ExpiresAfter`, evaluated for the single action `Join` (`ticket_policy.rs:24-35`). The policy text is **derived** from typed constraints (`store/projection_cache.rs:642`). The `Issued` event stores it as `cedar_policy: Option<String>` (`domain/ticket_reducer.rs:45`).                                                                                                            | None. Evaluation is local.                                                                      |
| `/kinhive/entitlement-claim/1` | `protocol/entitlement_claim.rs:49`                                                                                                                                                                                                                       | Invite redemption: claim → entitlement → PeerGrant. The capability is taken from `issued.mode` (~249).                                                                                                                                                                                                                                                                                                                       | Not managed by AuthHook (`auth.rs:40`). The handler validates claims itself.                    |
| `/kinhive/trust-announce/1`    | `protocol/trust_announce.rs:22`                                                                                                                                                                                                                          | Announces directional trust edges (TrustCaps)                                                                                                                                                                                                                                                                                                                                                                                | Not managed by AuthHook                                                                         |
| `/kinhive/content-announce/1`  | `protocol/content_announce.rs:20`                                                                                                                                                                                                                        | Feeds provider hints into the in-memory ContentProviderRegistry. Consumers filter providers by `can_sync_from` (`sync/multi_source_download.rs:85-101`).                                                                                                                                                                                                                                                                     | Not managed by AuthHook. Announcements are self-asserted: nothing checks the announcer's grant. |

The router accepts six ALPNs (`lib.rs:480-498`): the three iroh protocols (gossip at 484, docs at 485, then blobs) and the three app ALPNs. At startup the node:

- re-registers joined docs (`lib.rs:541`);
- re-registers **every local Space** (`lib.rs:546` → `share_service.rs:158`);
- rebuilds the blob index (`lib.rs:553`).

The doc comment on `resume_local_doc_syncs` (`share_service.rs:150-157`) explains why: "The iroh-docs live engine tracks syncing spaces in memory only ... Re-registering each space ... keeps incoming sync requests ... acceptable". As a result, **every Space on a node is always in the docs sync set**.

### 4.2 Current stack

```mermaid
flowchart TB
  subgraph APP["Kinhive backend - application layer"]
    HTTP["HTTP API - axum handlers"]
    SVC["Services - share, invite, peer"]
    ES["Event store - reducers - projections"]
    CEDAR["Cedar - Join action only"]
    WATCH["FS watcher and reconciler"]
    LOOP["Mirror sync loop every 3 s"]
  end
  subgraph APPALPN["App ALPNs - bypass AuthHook"]
    CLAIM["entitlement-claim 1"]
    TRUST["trust-announce 1"]
    ANNOUNCE["content-announce 1 - self-asserted"]
    REG["ContentProviderRegistry - in memory"]
  end
  subgraph GATES["Gates bolted around the crates"]
    HOOK["AuthHook - docs, blobs, gossip ALPNs<br/>Open by default"]
    BAUTH["blob_auth - grant check per hash"]
  end
  subgraph IROHCRATES["iroh protocol crates - versions move in lockstep"]
    DOCS["iroh-docs 0.101.0<br/>Read = NamespaceId<br/>Write = namespace secret"]
    BLOBS["iroh-blobs 0.103.1<br/>one FsStore for all Spaces"]
    GOSSIP["iroh-gossip 0.101.0<br/>used only by docs"]
  end
  EP["iroh 1.4.1 Endpoint - QUIC and TLS - relays"]
  HTTP --> SVC
  SVC --> ES
  SVC --> CEDAR
  WATCH --> SVC
  SVC --> DOCS
  SVC --> BLOBS
  LOOP --> DOCS
  LOOP --> BLOBS
  DOCS --> GOSSIP
  DOCS --> BLOBS
  CLAIM --> SVC
  TRUST --> ES
  ANNOUNCE --> REG
  REG --> LOOP
  EP --> HOOK
  HOOK --> DOCS
  HOOK --> GOSSIP
  HOOK --> BAUTH
  BAUTH --> BLOBS
  EP --> CLAIM
  EP --> TRUST
  EP --> ANNOUNCE
```

### 4.3 How authority is created and checked today

```mermaid
flowchart LR
  OWNER["Owner host-a<br/>issue_ticket mode Read"]
  INV["SpaceInvite<br/>space_id + entitlement_id + source_nodes"]
  JOINER["Joiner host-b"]
  CLAIMX["entitlement-claim exchange"]
  ENT["Owner records Entitlement<br/>and PeerGrant events"]
  DT["Joiner builds DocTicket locally<br/>Capability Read = NamespaceId"]
  DOCSYNC["iroh-docs sync<br/>admitted for any known namespace"]
  BLOBGET["iroh-blobs get<br/>blob_auth checks a grant per hash"]
  OWNER --> INV
  INV --> JOINER
  JOINER --> CLAIMX
  CLAIMX --> ENT
  JOINER --> DT
  DT --> DOCSYNC
  JOINER --> BLOBGET
  ENT -.->|grant lookup| BLOBGET
  ENT -.->|Strict mode only - any grant on any share| DOCSYNC
```

Facts behind this flow:

- **Only Read is minted.** `issue_ticket(state, space_id, "Read", ...)` at `services/invite_service.rs:41` is the only production mint. The `issue_ticket` helper in the tests ignores the mode and calls `/api/invites/create`.
- **The invite carries no capability object.** `SpaceInvite` holds only `space_id`, `entitlement_id` and `source_nodes` (`domain/space_invite.rs:31-37`). The joiner builds `Capability::Read(NamespaceId::from_str(space_id))` and `DocTicket::new` itself (`services/invite_service.rs:120-123`). **The space id in the invite is the read capability.**
- **The capability is just copied through.** The capability in `GrantCreated` comes from the imported ticket (`handlers/join_pipeline.rs` ~370), and on the claim side it comes from `issued.mode` (`protocol/entitlement_claim.rs` ~249).
- **Write is a label.** `POST /api/peers/grant` (`handlers/peer_api.rs:391-420` → `services/peer_service.rs` ~242) emits `GrantCreated` only and never exports the namespace secret. So a "Write" PeerGrant grants nothing, and **remote write does not exist in production today**.

| Asset                                                         | Wire path                         | Gate                                                                | Granularity                                                         | Revocable today?                                                                                | Evidence                                                                                       |
| ------------------------------------------------------------- | --------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Space metadata: paths, hashes, sizes, timestamps, author keys | docs ALPN                         | AuthHook (`Open` admits everyone) plus knowledge of the NamespaceId | `Open`: none. `Strict`: per node, with any grant on any share.      | **No.** The id is the capability. Knowledge of it cannot be revoked.                            | `auth.rs:198-252`, `lib.rs:721-728`, `services/invite_service.rs:120-123`                      |
| Write authority                                               | docs ALPN                         | Possession of the namespace secret                                  | Per Space                                                           | **No.** A secret cannot be recalled. This is latent only because no production path exports it. | `services/share_service.rs:1245-1252`; `specs/space-identity.md` § Capability Levels (line 97) |
| Content bytes                                                 | blobs ALPN                        | `blob_auth`: Allow / DenyUnknownHash / DenyNoGrant / DenyStoreError | Per hash. A grant on **any** share that contains the hash suffices. | **Yes.** Removing the grant flips the decision.                                                 | `blob_auth.rs` ~290-333                                                                        |
| Live-sync notifications                                       | gossip ALPN                       | AuthHook                                                            | Per node                                                            | Same as docs                                                                                    | `auth.rs:40`                                                                                   |
| Entitlement claims                                            | `/kinhive/entitlement-claim/1` | Ticket state machine plus Cedar `Join`                              | Per ticket                                                          | Yes                                                                                             | `protocol/entitlement_claim.rs`, `domain/ticket_policy.rs`                                     |
| Trust edges                                                   | `/kinhive/trust-announce/1`    | Handler-level checks                                                | Per edge                                                            | Yes, by the owner locally                                                                       | `protocol/trust_announce.rs:22`; `specs/authorization.md` § Directional Trust Model            |
| Provider hints                                                | `/kinhive/content-announce/1`  | None (self-asserted)                                                | None                                                                | Not applicable                                                                                  | `protocol/content_announce.rs:20`                                                              |

### 4.4 Corrections and clarifications to the brief's premises

| Brief premise or repository statement                                                                                                                     | Reality in the working tree                                                                                                                                                                                                 | Evidence                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| The brief refers to `max_sync_rounds` and `SyncStuckDetector`.                                                                                            | Neither identifier exists anywhere in the repository. Reasoning that depends on them is treated as unverified (§ 7.7).                                                                                                      | Repository-wide search                                          |
| An older doc index points at `spec/design-principles.md` (noted by the brief).                                                                            | Confirmed missing. There is no `spec/` directory, and the principles are spread across specs and analyses. Recorded as a documentation gap.                                                                                 | § 7.6                                                           |
| Invariant 3 lists "revocable app-level write edges".                                                                                                      | No production path grants remote write. Only Read is minted, and a Write PeerGrant is a label. The invariant therefore describes a **target**, and every candidate must supply a revocable write path.                      | `services/invite_service.rs:41`, `handlers/peer_api.rs:391-420` |
| Code comment: "iroh-docs' own capability validation is the real security boundary" (`lib.rs:721-728`; the log says "capability validation by iroh-docs"). | False for reads. Read = NamespaceId is a bearer token. The docs accept path admits any authenticated peer for any namespace in the sync set (n0-computer/iroh-docs#117), and every local Space is in that set.              | `lib.rs:721-728`, `services/share_service.rs:150-158`           |
| `specs/sync-reconciliation.md:196` "Trust Filtering (Future — Stage 4)"                                                                                   | Already implemented: `filter_trusted_providers` checks `can_sync_from`.                                                                                                                                                     | `sync/multi_source_download.rs:85-101`                          |
| `specs/authorization.md` Ticket Revocation Cascade: "Iroh 0.98.x limitation (no per-peer connection close API)"                                           | Stale. The project runs iroh 1.4.1 and closes connections per peer (`disconnect_peer`, `auth.rs:128`, called from `services/peer_service.rs` ~133, ~221, ~473). The remaining gap is reconnection, not closing (§ 4.5, F2). | `auth.rs:128-187`                                               |

### 4.5 Security findings that bear on the decision

These findings come from reading the code and the upstream pull requests. None of them was reproduced at runtime in this analysis (no code changes allowed); Phase 0 turns each into a test (§ 6.13).

| ID  | Severity                            | Finding                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Evidence                                                                                                                                                                                                                                                                                                                                    |
| --- | ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F1  | High (upstream, **unreleased fix**) | **Cross-namespace metadata disclosure in iroh-docs 0.101.0.** All namespaces share one records table, and the bounds of a remote `RangeItem` are not clamped to the session's namespace. The upstream fix describes the impact as "a peer holding a legitimate ticket for **one** document can read **every** document on the node — namespace ids, author keys, full record keys, timestamps, content lengths, content hashes and both signatures".<br/><br/>In Kinhive the record keys are relative file paths (TB-DOC-KEY), so one Space's invitee learns the file tree of every Space on the node. It also learns every per-Space author key, which defeats the privacy model of `specs/space-identity.md` (line 73), and every NamespaceId, which by F2 is a read capability.<br/><br/>Content bytes stay protected by `blob_auth` (`DenyNoGrant`). Leaked hashes do allow confirming a guessed file (inference).                                                                                                                       | n0-computer/iroh-docs#117 (merged 2026-08-19), plus #119 (bounds API). The latest release is still v0.101.0 (2026-06-15). The issue is already public (holon-technologies/iroh#24). Main `8cfeacb` still declares 0.101.0 with `iroh = "1"`, `iroh-blobs = "0.103"` and `iroh-gossip = "0.101.0"`, so a git patch is dependency-compatible. |
| F2  | High (design)                       | **Read = NamespaceId is an unrevocable bearer capability, and the default mode admits everyone.**<br/><br/>The default is `Open`; `Strict` mode requires `IROH_PEER_WHITELIST=strict` (`lib.rs:721-728`). Every local Space is in the docs sync set (`share_service.rs:150-158`). The docs accept path checks no per-namespace allowlist (#117 text: `accept_request` "admits any authenticated peer for any namespace in the local sync set"). Even `Strict` is a per-node check: whitelist plus at least one grant on any share (`auth.rs:198-252`).<br/><br/>Consequences:<ul><li>A revoked peer, or anyone holding a forwarded invite, keeps metadata read access for as long as it knows the id. In `Strict` mode the same holds while the peer has any other grant on the node.</li><li>`disconnect_peer` (`auth.rs:128`) closes current connections but cannot prevent reconnection in `Open` mode.</li><li>This violates Invariant 1 (the granting side cannot revoke) and Invariant 2 (metadata is not behind entitlements).</li></ul> | `lib.rs:721-728`, `auth.rs:40`, `auth.rs:198-252`, `services/share_service.rs:150-158`, `services/invite_service.rs:120-123`; n0-computer/iroh-docs#117 description                                                                                                                                                                         |
| F3  | Medium (upstream, unreleased fix)   | **Remotely triggered panic.** Record identifiers shorter than expected panic the docs actor thread, which has no `catch_unwind`. Any peer admitted to docs can cause a denial of service.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Noted in n0-computer/iroh-docs#117 and fixed by #118 (merged 2026-08-19, unreleased)                                                                                                                                                                                                                                                        |
| F4  | Medium (latent)                     | **Write = namespace secret is permanent.** Once exported, the secret can never be recalled; the only remedy is a new namespace. The mirror reads `Query::single_latest_per_key()` with no author filter (`share_service.rs:298`), so any secret holder can overwrite any path. iroh-docs accepts timestamps up to 10 minutes in the future (`MAX_TIMESTAMP_FUTURE_SHIFT`), which lets a writer pre-empt last-writer-wins. Latent today only because no production path exports the secret (§ 4.3).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | `services/share_service.rs:298`, `:1245-1252`; iroh-docs `src/sync.rs:48`; `GGQPA-XXX-202610251439-[Analysis]-story79-revocable-write-model-redesign.md`                                                                                                                                                                                    |
| F5  | Low                                 | **Self-asserted provider announcements.** `content-announce` does not check the announcer's grants. Consumers keep only providers with `can_sync_from` trust (`multi_source_download.rs:85-101`), and BLAKE3 verification keeps integrity, so the impact is limited to download steering and wasted attempts.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | `protocol/content_announce.rs:20`, `sync/multi_source_download.rs:85-101`                                                                                                                                                                                                                                                                   |
| F6  | Informational                       | **Stale security assumptions in authoritative places** (§ 4.7). Contributors and agents reason from premises that are false today.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | `lib.rs:721-728`, `spdd/analysis/03-connection-security-design.md:235`, `specs/authorization.md` (revocation note)                                                                                                                                                                                                                          |

The F1 + F2 exposure path (expected from the code and the upstream description; not reproduced here):

```mermaid
sequenceDiagram
  participant PEER as Peer host-x with a ticket for Space A only
  participant NODE as Node host-a running iroh-docs 0.101.0
  participant GATE as blob_auth on host-a
  PEER->>NODE: Sync session for Space A - legitimate
  PEER->>NODE: RangeItem with bounds spanning the whole records table and have_local false
  NODE-->>PEER: Differences for every namespace - ids, author keys, paths, timestamps, lengths, hashes
  Note over PEER: Now knows the NamespaceId of Space B without any grant
  PEER->>NODE: New sync session for Space B through the normal accept path
  NODE-->>PEER: Complete metadata of Space B because Read is the id
  PEER->>GATE: Request a blob of Space B by hash
  GATE-->>PEER: DenyNoGrant - content bytes stay protected
```

### 4.6 Pain map — "dependencies that only partially fulfil the requirements"

| #   | Pain                                         | Root cause                                                                                                                                                                                                                           | Evidence                                                                                                       | Which candidates remove it                                |
| --- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| 1   | Write cannot be revoked                      | The iroh-docs capability model (Write = secret)                                                                                                                                                                                      | F4; Story 79 analyses                                                                                          | B, D. C2 only bounds it in time.                          |
| 2   | Metadata read cannot be revoked              | Read = NamespaceId, a bearer token                                                                                                                                                                                                   | F2                                                                                                             | B, D. A+ partially (needs a fork). C2 partially (expiry). |
| 3   | Versions move in lockstep                    | iroh-docs pins iroh-blobs 0.103 and iroh-gossip 0.101. iroh-blobs 0.104.0 (released 2026-10-28) cannot be adopted until docs moves.                                                                                                  | crates.io; iroh-docs main `Cargo.toml`                                                                         | B, C2, D. Only iroh and iroh-blobs remain.                |
| 4   | Gossip is carried only because docs needs it | docs live sync depends on gossip                                                                                                                                                                                                     | `lib.rs:427`, `lib.rs:484`                                                                                     | B, C2, D                                                  |
| 5   | Live-sync lifecycle surprises                | The docs live engine keeps state in memory. A restart stopped live sync (Story 85), and the fix is to re-register every Space (§ 4.1).                                                                                               | Story 85; `spdd/prompt/GGQPA-024-202610281200-[Defect]-live-sync-after-restart.md`; `share_service.rs:150-158` | B, C2, D. The app owns the session lifecycle.             |
| 6   | Gates are bolted around crates               | docs has no per-peer or per-namespace authorization. AuthHook works per node. `blob_auth` intercepts through `EventMask` and depends on upstream mask semantics that needed a fix (n0-computer/iroh-blobs#270, released in 0.103.1). | `auth.rs:198-252`, `blob_auth.rs:367-376`                                                                      | B, D. The protocol itself is the gate.                    |
| 7   | Blob authorization is per hash across shares | One `FsStore`; access is allowed if the hash belongs to **any** share the peer has a grant on                                                                                                                                        | `blob_auth.rs` ~321                                                                                            | D (per Space and hash, bound to the session's capability) |
| 8   | Last-writer-wins without an author filter    | The docs query plus a reconciler built on timestamps                                                                                                                                                                                 | `share_service.rs:298`, `specs/sync-reconciliation.md` § Reconciliation (line 63)                              | B, D (the owner sequences)                                |
| 9   | Zero-byte sentinel                           | iroh-blobs rejects empty blobs, so a `\x00` sentinel stands in                                                                                                                                                                       | `specs/sync-reconciliation.md` § Zero-Byte (line 99)                                                           | B, D. The manifest records empty files with no blob.      |
| 10  | The domain is coupled to the iroh-docs type  | `Space.id: iroh_docs::NamespaceId`                                                                                                                                                                                                   | `domain/space.rs:24`                                                                                           | Any candidate after a protocol-crate boundary (Phase 1)   |
| 11  | No E2EE, so P2/P3 are impossible             | No crate encrypts and there is no crypto code in the backend                                                                                                                                                                         | § 3                                                                                                            | A+ (overlay), B, C2, D                                    |

### 4.7 Documentation drift found during verification

| Location                                                            | Statement                                                                                                                                                                                                                                     | Reality                                                                                                                  |
| ------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `packages/backend/src/lib.rs:721-728`                               | "Default is open because the ticket-join flow only populates one side of the whitelist, which would block the owner from accepting the joiner's reverse sync connection. iroh-docs' own capability validation is the real security boundary." | Not a boundary for reads (F1, F2)                                                                                        |
| `spdd/analysis/03-connection-security-design.md:235`                | "Unknown peers are **always rejected**"                                                                                                                                                                                                       | `Open` is the default. `specs/authorization.md` § Whitelist Enforcement also says "Unmanaged ALPNs always pass through". |
| `specs/authorization.md` § Ticket Revocation Cascade                | "Iroh 0.98.x limitation (no per-peer connection close API)"                                                                                                                                                                                   | iroh 1.4.1 is in use and `disconnect_peer` exists                                                                        |
| `specs/sync-reconciliation.md:196`                                  | "Trust Filtering (Future — Stage 4)"                                                                                                                                                                                                          | Implemented (`multi_source_download.rs:85-101`)                                                                          |
| `specs/ticket-lifecycle.md` § Ticket Issuance                       | Issuance via `doc.share(Read)`                                                                                                                                                                                                                | The joiner builds the DocTicket at redemption from `space_id` (`invite_service.rs:120-123`)                              |
| `specs/space-identity.md` § Privacy Model (line 73)                 | Per-Space authors prevent cross-space correlation                                                                                                                                                                                             | Defeated by F1 until the docs patch ships                                                                                |
| `docs/e2e-sync-flow-diagram.md` lines 50, 158, 358 and 62, 267, 472 | ALPN `entitlement-claim:0`; a 6 s sync interval                                                                                                                                                                                               | `/kinhive/entitlement-claim/1` (`entitlement_claim.rs:49`); 3 s (`config.rs:149`)                                     |
| Older doc index → `spec/design-principles.md`                       | Normative design principles                                                                                                                                                                                                                   | The file does not exist (§ 7.6)                                                                                          |

---

## 5. Domain Concepts

### 5.1 Reuse — concepts that survive every candidate

- **Space**: a folder shared as one unit. The product concept stays the same. Only its identity changes, from `iroh_docs::NamespaceId` to a Space root public key under B, C and D.
- **The event-sourcing pipeline** (`emit_strict` → reducers → projections). New events are added (§ 6.5.6); nothing in it is replaced.
- **The entitlement lifecycle**: use count, expiry and revocation cascade (Story 88). Under D it becomes the lifecycle of a mint record.
- **Directional trust** (Story 18, TrustCaps). The owner-local edge remains the source of truth; capabilities are its wire representation.
- **Path safety TB-DOC-KEY** (DOC-KEY-001..012, `specs/sync-reconciliation.md:74-97`). Applied to decrypted paths before materialisation.
- **The `blob_auth` decision vocabulary** (`Allow`, `DenyUnknownHash`, `DenyNoGrant`, `DenyStoreError`).
- **Multi-source download and provider scheduling** (GGQPA-014 S4–S6).
- **The FS watcher and reconciler.** Materialisation is unchanged; only the source of state changes.
- **The iroh Endpoint, `EndpointHooks` and relay configuration** (Story 96).

### 5.2 Extend — existing concepts that gain meaning

| Existing concept                                                         | Extension                                                                                                                                                 |
| ------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `TicketConstraint` (`MaxUses`, `ExpiresAfter`; `ticket_policy.rs:24-35`) | Becomes the caveats on a mint rule. The source already contains a comment anticipating a "pull-only" variant, which is P3.                                |
| `ShareMode` {Read, Write}                                                | Becomes a set of rights (§ 5.5)                                                                                                                           |
| `PeerGrant.capability`                                                   | A set of rights plus the ids of the capabilities minted under the grant                                                                                   |
| TrustCaps `can_sync_from`, `can_discover`, `can_announce_to`             | Map to Serve, Discover and subscription (§ 5.6)                                                                                                           |
| ContentProviderRegistry                                                  | Keyed by (Space, hash). An entry is accepted only with a Serve capability proof.                                                                          |
| Entitlement                                                              | A mint authorization record: which capabilities were minted, to which holder, under which constraints. A revocation cascade revokes those capability ids. |

### 5.3 Introduce — new concepts (needed under D; partially under B and C)

| Concept                           | Definition                                                                                                                                                                                                                                                                                                                   |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Capability (cap)                  | An owner-rooted, holder-bound, attenuable token, signed by an owner key or (opt-in) by a holder with Mint. Fields: version, space anchor, issuer, holder NodeId, rights, path scope, not-before and expiry, optional create-only caveat, cap id, parent cap id and chain, signature. Caveats are fixed; there is no Datalog. |
| Right                             | One of Fetch, Serve, Read, Write, Delete, Discover, Mint (minted by the owner, or by a Mint holder as a subset of its own) or Store (minted by a provider) (§ 5.5)                                                                                                                                                           |
| Holder                            | The NodeId a capability is bound to. It must equal the TLS-authenticated peer of the session that presents the capability.                                                                                                                                                                                                   |
| Space root key / owner device key | The root key is the long-term Space identity and signing root, kept on owner devices only. Device keys are certified by the root key and sign capabilities and heads.                                                                                                                                                        |
| Epoch and epoch key               | The symmetric key that encrypts the manifest for one epoch. It rotates when a Read holder is revoked.                                                                                                                                                                                                                        |
| Content key                       | The key of one file version, used for chunked AEAD encryption. It is stored inside the encrypted manifest entry.                                                                                                                                                                                                             |
| Manifest                          | The Space's state: a paged, encrypted, Merkle-rooted snapshot. Its **signed head** is {space, epoch, seq, root, prev, timestamp}.                                                                                                                                                                                            |
| WriteOp                           | A signed write request bound to the base sequence the writer last saw. The owner sequences it.                                                                                                                                                                                                                               |
| Storage contract                  | A Store capability minted by a provider: quota, duration and audit terms over the provider's own disk.                                                                                                                                                                                                                       |
| Deny list                         | Revoked capability ids. Every verifier the owner controls checks it, against the capability and every ancestor in its chain (P-CAP-13).                                                                                                                                                                                      |
| Revocation notice                 | An optional signed list of revoked capability ids that the owner pushes to third-party verifiers.                                                                                                                                                                                                                            |
| Possession audit                  | The owner, or a delegate it trusts, requests random verified byte ranges to check that a provider still holds the ciphertext.                                                                                                                                                                                                |
| Key release                       | Delivery of a wrapped epoch key to a Read holder, over a session bound to that holder.                                                                                                                                                                                                                                       |
| Re-share mode                     | Chosen per share by a re-sharer: **isolated** (default; the re-sharer shares its own Space and reveals nothing about the origin) or **delegated mint** (opt-in; a Mint holder mints on the origin Space, origin-revealing by design) (§ 6.5.13).                                                                             |
| Knock token                       | A rotating token that a connecting peer must present before the node answers at all. Without it the node stays silent. At tier T2 it derives from a live Fetch or Serve capability (§ 6.5.12).                                                                                                                               |

### 5.4 Proposed business rules (not normative until promoted into `specs/`)

| ID       | Rule                                                                                                                                                                                                                                                                                                                                                         |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| P-CAP-01 | Authority originates only at owner keys (the Space root, or a device key chained to it). Only an owner key, or the holder of an owner-rooted Mint capability (P-CAP-04), may bind a capability to a new holder.                                                                                                                                              |
| P-CAP-02 | A capability is valid only when its holder presents it, i.e. the holder NodeId equals the authenticated TLS peer of the session.                                                                                                                                                                                                                             |
| P-CAP-03 | Attenuation is monotone. A derived capability's rights, path scope and validity window are subsets of its parent's.                                                                                                                                                                                                                                          |
| P-CAP-04 | Non-owner holders cannot mint onward authority, even attenuated, unless they hold the Mint right. Mint is off by default and granted per grant by an owner key (ambiguity A1, resolved in R2). A Mint holder mints only capabilities whose rights, path scope and validity window are subsets of its own (P-CAP-03); delegation never amplifies.             |
| P-CAP-05 | Read is the only right that causes key release. Fetch, Serve, Store and Mint never receive key material.                                                                                                                                                                                                                                                     |
| P-CAP-06 | Capabilities held by third parties (Fetch, Serve) have a finite expiry and are renewed by the owner. Revoking them means not renewing them, plus a deny-list entry wherever the owner verifies.                                                                                                                                                              |
| P-CAP-07 | Revoking a Read holder rotates the epoch for future state (lazy revocation). Eagerly re-encrypting past content is an explicit, separate owner action.                                                                                                                                                                                                       |
| P-CAP-08 | Every verification failure is a denial without payload (fail-closed). A peer cannot tell "unknown Space" apart from "not authorised".                                                                                                                                                                                                                        |
| P-CAP-09 | The Space ALPN decides before it sends any payload: no head, no manifest page and no blob byte goes out before the decision.                                                                                                                                                                                                                                 |
| P-CAP-10 | A provider mints a Store capability over its own disk. It lets the owner place bytes there and grants no right over the Space.                                                                                                                                                                                                                               |
| P-CAP-11 | The owner checks a writer's capability when sequencing a write, not when the write was created, so revocation applies at once to new operations.                                                                                                                                                                                                             |
| P-CAP-12 | Mint rules (policy) live on the owner and are never transmitted. A delegated minter's own rules stay local to it in the same way; only the minted capabilities travel.                                                                                                                                                                                       |
| P-CAP-13 | Every minted capability records its parent capability id and its issuer. Revoking a capability revokes everything minted under it (deny-list chain revocation): a verifier rejects a capability when it or any ancestor in its chain is on the deny list. An issuer may revoke the capabilities it minted; the owner may revoke any capability in the Space. |

### 5.5 Rights vocabulary (P1 + P3)

| Right    | Meaning                                                                                                                                                                            | Implies                                               | Minted by                                                       | Typical holder                                     | Receives keys?                                                                                                                                                       | Nearest concept today                           |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- | --------------------------------------------------------------- | -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| Fetch    | Pull the Space's ciphertext blobs and encrypted manifest pages                                                                                                                     | —                                                     | Owner                                                           | Backup peer, reader                                | No                                                                                                                                                                   | Read, which today also delivers plaintext       |
| Serve    | Re-offer held ciphertext to other capability holders and announce as a provider                                                                                                    | Fetch                                                 | Owner                                                           | Mirror, storage provider                           | No                                                                                                                                                                   | `can_sync_from` trust plus content-announce     |
| Read     | Key release: receive epoch keys and decrypt                                                                                                                                        | Fetch                                                 | Owner                                                           | Reader                                             | **Yes**                                                                                                                                                              | Read                                            |
| Write    | Submit WriteOps within a path scope. Inside that scope Write is destructive (it can overwrite with empty content); an optional create-only caveat limits it to new paths (§ 6.5.5) | —                                                     | Owner                                                           | Collaborator                                       | Not necessarily. Without Read, the writer seals the operation and a fresh content key to the owner (a "drop box"). Whether to allow this is a product decision (A8). | The Write label; the namespace secret           |
| Delete   | Submit tombstones within a path scope. A tombstone removes the entry from the snapshot; it is not a write of empty content (§ 6.5.5)                                               | — (granted together with Write by default; separable) | Owner                                                           | Collaborator; cleanup role (Delete without Write)  | No                                                                                                                                                                   | Part of Write                                   |
| Store    | Place bytes on a provider's disk, up to a quota and for a duration                                                                                                                 | —                                                     | **Provider**, over its own disk                                 | Owner                                              | No                                                                                                                                                                   | None. `02-backup-space-design.md` plans quotas. |
| Discover | See that a Space exists and ask for access (catalog)                                                                                                                               | —                                                     | Owner                                                           | Trusted peer                                       | No                                                                                                                                                                   | `can_discover`                                  |
| Mint     | Mint capabilities for new holders, each a subset of this capability's rights, path scope and validity window (delegated minting)                                                   | —                                                     | Owner; or a Mint holder, as a subset. Off by default (P-CAP-04) | HA cluster member; delegating re-sharer (§ 6.5.13) | No. Minting is not key release.                                                                                                                                      | None. Only the owner issues tickets (§ 4.3).    |

Mint is the only way Space authority passes beyond an owner key, and it only ever narrows. Every minted capability names its parent, so revoking a Mint capability revokes everything minted under it (P-CAP-13). Mint is not attached to grants for third parties such as storage providers and backup or mirror peers (Fetch or Serve only), because brief consequence 4 says they must not be able to grant anything.

```mermaid
flowchart LR
  OWNER["Owner keys<br/>Space root and devices"]
  PROVIDER["Storage provider<br/>owns its disk"]
  FETCH["Fetch<br/>pull ciphertext"]
  SERVE["Serve<br/>re-offer ciphertext"]
  READ["Read<br/>key release"]
  WRITE["Write<br/>path-scoped ops"]
  DELETE["Delete<br/>tombstones"]
  DISCOVER["Discover<br/>catalog entry"]
  STORE["Store<br/>quota on provider disk"]
  MINT["Mint<br/>delegated minting"]
  SUBSET["Capabilities for new holders<br/>each right, scope and window<br/>a subset of the minting capability"]
  OWNER -->|mints| FETCH
  OWNER -->|mints| SERVE
  OWNER -->|mints| READ
  OWNER -->|mints| WRITE
  OWNER -->|mints| DELETE
  OWNER -->|mints| DISCOVER
  OWNER -->|mints, off by default| MINT
  PROVIDER -->|mints to the owner| STORE
  SERVE -.->|implies| FETCH
  READ -.->|implies| FETCH
  MINT -.->|its holder mints| SUBSET
```

### 5.6 Mapping today's model onto each candidate

A = keep and consolidate; A+ = A with an E2EE overlay and a forked per-namespace gate; B = own protocol with ACL authority; C2 = Willow data model and Meadowcap with Kinhive's own sync; D = capability-native Space Protocol (recommended).

| Today                                                                                | A / A+                                                                                                           | B                                                             | C2                                                       | D                                                                                                                   |
| ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | -------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Invite (`space_id`, `entitlement_id`, `source_nodes`)                                | Unchanged. A+ adds a wrapped key for Read joiners.                                                               | Claim adds an ACL entry                                       | Claim issues a Meadowcap capability                      | A one-time mint authorisation, claimed on the Space ALPN. The capability is minted to the claimant's NodeId.        |
| Ticket (`Issued`: constraints, expiry, max uses)                                     | Unchanged                                                                                                        | ACL template                                                  | Capability template                                      | Mint authorisation (rights plus caveats)                                                                            |
| Entitlement                                                                          | Unchanged                                                                                                        | ACL membership record                                         | Record of issued capabilities                            | Mint record plus bound capability ids. A cascade revokes them.                                                      |
| PeerGrant Read                                                                       | NamespaceId bearer, plus a key in A+                                                                             | ACL Read entry                                                | Read capability plus a payload key delivered out of band | {Fetch, Read}                                                                                                       |
| PeerGrant Write                                                                      | Namespace secret (unrevocable)                                                                                   | ACL Write entry; owner-sequenced W1                           | Write capability, bounded in time                        | {Fetch, Read, Write}, plus Delete if granted; W1                                                                    |
| TrustCaps `can_sync_from`                                                            | Unchanged trust edge                                                                                             | ACL Serve entry replicated to the provider                    | Provider holds a read capability without the payload key | Serve (implies Fetch)                                                                                               |
| `can_discover`                                                                       | Unchanged                                                                                                        | ACL Discover entry                                            | Outside Willow's scope                                   | Discover                                                                                                            |
| `can_announce_to`                                                                    | Unchanged                                                                                                        | Subscription ACL                                              | Outside Willow's scope                                   | Subscription: the owner pushes heads to holders                                                                     |
| Wildcard `*` trust                                                                   | Unchanged                                                                                                        | ACL wildcard                                                  | No equivalent                                            | An owner-local auto-mint rule. There is never a bearer wildcard on the wire.                                        |
| Namespace secret                                                                     | Kept                                                                                                             | Eliminated (owner signing key)                                | Owned-namespace keypair                                  | Eliminated. The Space root key never leaves owner devices.                                                          |
| NamespaceId acting as Read                                                           | Kept (bearer)                                                                                                    | Eliminated                                                    | Eliminated                                               | Eliminated                                                                                                          |
| Peer whitelist (AuthHook)                                                            | Kept; A+ makes `Strict` the default                                                                              | Derived from the ACL                                          | Derived from capabilities                                | Derived from live capabilities; a coarse pre-filter only                                                            |
| `blob_auth` per hash                                                                 | Kept                                                                                                             | Per (Space, hash) via the ACL                                 | Per payload via capabilities                             | Per (Space, hash), bound to the session's capability. Ciphertext only.                                              |
| content-announce                                                                     | Kept                                                                                                             | Checked against the ACL                                       | Handled inside Willow sync                               | The announcement must prove a Serve capability                                                                      |
| trust-announce                                                                       | Kept                                                                                                             | Replaced by ACL replication                                   | Not needed                                               | Retired                                                                                                             |
| Cedar (`Join` only)                                                                  | Kept                                                                                                             | Engine on the request path (Join, Fetch, Read, Write)         | Removed, or kept as mint policy                          | Reduced to an owner-local mint policy. Deleted at Phase 5 by default (§ 6.10).                                      |
| Story 97 groups                                                                      | Grant targets                                                                                                    | ACL groups                                                    | Capability recipients                                    | Mint target sets                                                                                                    |
| Story 98 catalog                                                                     | New ALPN                                                                                                         | ACL-filtered catalog                                          | No equivalent                                            | Derived from Discover capabilities on the Space ALPN                                                                |
| Story 99 availability                                                                | Providers holding plaintext                                                                                      | Providers with a replicated ACL                               | Willow replicas                                          | Serve plus Store plus a retention policy                                                                            |
| Story 17 backup                                                                      | Not expressible (plaintext); A+ bearer-only                                                                      | ACL Fetch plus Store                                          | Read capability without the payload key                  | {Fetch, Serve} plus Store, never Read                                                                               |
| `space_authors` (per-Space author ids)                                               | Kept                                                                                                             | Removed                                                       | Per-Space user keys                                      | Removed. Writers are identified by NodeId and capability id.                                                        |
| Re-share by a joiner — isolated (Story 79; undecided today)                          | B re-publishes into a B-owned namespace (the transitive-reshare analysis's Candidate D); content stays plaintext | B shares its own Space with its own ACL                       | B shares its own owned namespace                         | Isolated re-share: B shares its own Space `S_B`, re-keyed and re-encrypted. Nothing about A is revealed (§ 6.5.13). |
| Re-share by a joiner — delegated (not possible today; only the owner issues tickets) | Only by passing on the bearer NamespaceId                                                                        | An ACL delegation entry, which is still a replicated decision | Native Meadowcap delegation, open to every holder        | Opt-in Mint right on `S_A`, chain-revocable and origin-revealing by design (§ 6.5.13)                               |

---

## 6. Strategic Approach

### 6.1 Decision frame

Not in question:

- **The iroh 1.x Endpoint** (QUIC, TLS identity = NodeId, relays, hooks) stays in every candidate.
- **The BLAKE3-verified streaming of iroh-blobs** is a good fit for ciphertext and for possession audits.

Two choices separate the candidates:

1. **Where authority lives.**
   - A **bearer identifier**: knowing the NamespaceId is the right (today).
   - A **server-side ACL**: whoever serves looks the requester up.
   - A **holder-bound capability**: the requester proves an owner-signed right bound to its own NodeId.
2. **Where encryption lives.**
   - None (today).
   - An overlay on a protocol that does not know about it.
   - Native: the protocol separates storage of ciphertext from release of keys.

P1 requires the third authority model. P2 and P3 require native encryption with key release kept separate from byte transport. The candidates below are therefore judged mainly on these two choices. Effort is listed only as delivery risk.

### 6.2 Candidate A — Keep and consolidate (with variant A+)

**Shape.**

- Keep iroh-docs, iroh-blobs and iroh-gossip.
- Patch iroh-docs to the fixed `main`.
- Make `Strict` the default.
- Wrap all gates in a `kinhive-net` facade crate.
- Add a per-namespace docs gate. 0.101.0 offers no per-namespace authorisation hook, so this needs either a fork or a wrapper that parses the docs wire protocol before handing the connection to docs.
- Pure A has no revocable write: the only native write path is exporting the secret. A+ bolts W1 (application-level, applied by the owner) on top of docs, but docs' own write path still exists for anyone who holds the secret.

**A+** adds an E2EE overlay:

- file content is encrypted before it is inserted into blobs;
- paths are encrypted deterministically before they become docs keys (otherwise last-writer-wins on keys stops working);
- keys reach Read holders over an app ALPN after a grant check.

```mermaid
flowchart TB
  subgraph AAPP["Kinhive app - services and events unchanged"]
    ASVC["Services and event store"]
    ACEDAR["Cedar - Join only"]
    AE2EE["E2EE overlay - A+ only<br/>deterministic path encryption<br/>content encrypted before insert"]
  end
  subgraph AFACADE["kinhive-net facade crate"]
    AHOOK["AuthHook - Strict by default"]
    AGATE["Per-namespace docs gate<br/>fork or wire interposition"]
    ABAUTH["blob_auth - per hash"]
  end
  subgraph ACRATES["Patched iroh crates - still lockstep"]
    ADOCS["iroh-docs git patch<br/>Read = NamespaceId<br/>Write = namespace secret"]
    AGOSSIP["iroh-gossip - kept for docs"]
    ABLOBS["iroh-blobs 0.103"]
  end
  AEP["iroh 1.x Endpoint"]
  ASVC --> AE2EE
  ASVC --> ACEDAR
  AE2EE --> ADOCS
  AE2EE --> ABLOBS
  AEP --> AHOOK
  AHOOK --> AGATE
  AHOOK --> ABAUTH
  AGATE --> ADOCS
  ABAUTH --> ABLOBS
  ADOCS --> AGOSSIP
  ADOCS --> ABLOBS
```

Key flow under A+ — the only variant of A that can claim P3:

```mermaid
sequenceDiagram
  participant OWN as Owner host-a
  participant RDR as Reader host-d
  participant BAK as Backup peer host-b
  participant OTHER as Unrelated peer host-c
  OWN->>RDR: Invite with space_id
  OWN->>RDR: Wrapped content key over an app ALPN after a grant check
  OWN->>BAK: Invite with space_id and a blob grant but no key
  BAK->>OWN: Docs sync of the encrypted entries
  OWN-->>BAK: Encrypted paths with plaintext timestamps, sizes, hashes and author keys
  BAK->>OWN: Fetch ciphertext blobs
  OWN-->>BAK: Ciphertext - Fetch without Read works for bytes
  BAK->>OTHER: Passes the NamespaceId on
  OTHER->>OWN: Docs sync using only the id
  OWN-->>OTHER: Encrypted entries and plaintext metadata in Open mode
  Note over OWN,OTHER: Strict mode plus a forked gate closes this on host-a only. Every other replica must re-implement the same ACL.
```

**Pros**

- The least new protocol code.
- The sync engine stays maintained upstream.
- F1 and F3 have a patch path today.
- Pure A needs no cryptography.

**Cons**

- Authority stays bearer-shaped: Read = id, Write = secret.
- There is no attenuation and no holder binding.
- Write can be revoked only by moving to a new namespace.
- The metadata exposure is structural. Even after the F1 patch, every docs replica serves anyone who knows the id, and a replica operated by a third party cannot verify who is entitled.
- The per-namespace gate is a fork. That means owning protocol code without owning the protocol.
- Versions stay in lockstep; iroh-blobs 0.104 is blocked.
- Gossip stays.
- Under A+, timestamps, sizes, hashes and author keys remain in plaintext.

**Invariants**

| Invariant | A / A+               | Why                                                                                |
| --------- | -------------------- | ---------------------------------------------------------------------------------- |
| Inv1      | Partial              | Grants are owner-authored, but a bearer id lets holders pass authority on.         |
| Inv2      | No (A); Partial (A+) | Metadata sits behind the id, not behind entitlements; the A+ fixes stop at host-a. |
| Inv3      | Partial              | Sync works, but there is no revocable write without W1 and a new namespace.        |

**Future fit**

| Plan | A   | A+      | Why                                                                        |
| ---- | --- | ------- | -------------------------------------------------------------------------- |
| P1   | No  | No      | Bearer authority cannot meet P1.                                           |
| P2   | No  | Partial | Opaque bytes yes; provider-side authorisation and quotas would be bespoke. |
| P3   | No  | Partial | Only in bearer form.                                                       |

**Gossip:** kept. **Cedar:** kept as is.

**Verdict.**

- **Pure A is disqualified**: plaintext cannot express Fetch-without-Read.
- **A+ passes the disqualifier only in bearer form** and fails Inv1 and P1, so it is rejected.
- Its Phase-0 elements (patch, `Strict` default, tests) are adopted regardless (§ 6.13).

### 6.3 Candidate B — Own Space protocol crate with ACL authority (Cedar on the request path)

**Shape.**

- Replace iroh-docs and iroh-gossip with Kinhive's own Space protocol on its own ALPN: an owner-signed manifest log with heads, subscription and push, and snapshot fetch.
- Authority is an owner-maintained ACL of members and roles, evaluated by Cedar on every request (`Join`, `Fetch`, `Read`, `Write`).
- Content is E2EE, and the owner releases keys after a Cedar `Read` decision.
- Writes follow W1.
- iroh-blobs carries ciphertext.
- Third-party providers that serve on the owner's behalf need the ACL, so the owner replicates a signed copy to them.

```mermaid
flowchart TB
  subgraph BAPP["Kinhive app"]
    BSVC["Services and event store"]
    BWATCH["FS watcher and reconciler"]
  end
  subgraph BPROTO["Own Space protocol crate"]
    BMAN["Manifest log and signed heads"]
    BSUB["Subscription and snapshot fetch"]
    BACL["ACL gate - signed ACL replicated to providers"]
    BKEY["Key release - ACL checked"]
    BWRITE["W1 writes - owner sequenced"]
  end
  BCEDAR["Cedar on every request<br/>Join, Fetch, Read, Write"]
  BBLOBS["iroh-blobs - ciphertext only"]
  BEP["iroh 1.x Endpoint"]
  BWATCH --> BSVC
  BSVC --> BMAN
  BMAN --> BSUB
  BSUB --> BACL
  BKEY --> BACL
  BWRITE --> BACL
  BACL --> BCEDAR
  BSUB --> BBLOBS
  BEP --> BSUB
  BEP --> BBLOBS
```

Key flow under B:

```mermaid
sequenceDiagram
  participant OWN as Owner host-a
  participant PROV as Provider host-c
  participant RDR as Reader host-b
  OWN->>PROV: Signed ACL replica with members and roles
  OWN->>PROV: Ciphertext blobs and encrypted manifest
  RDR->>OWN: Key request
  OWN->>OWN: Cedar evaluates Read for host-b
  OWN-->>RDR: Wrapped epoch key
  Note over OWN: Owner goes offline
  RDR->>PROV: Fetch request
  PROV->>PROV: Cedar evaluates Fetch against its ACL copy
  PROV-->>RDR: Ciphertext
  Note over PROV: Learns the whole member list and may serve on a stale ACL while the owner is offline
```

**Pros**

- Preserves the invariants: the owner is the single authority, and revocation is an ACL update.
- P3 is natural, because Fetch and Read are separate roles.
- Removes the docs and gossip pains (rows 1–9 of § 4.6).
- Cedar gets a real job, which is the planned direction of Story 33.

**Cons**

- **P1 = No.** Authority is a server-side lookup, not something the holder carries. There is no attenuation and no offline-verifiable delegation.
- **Providers must hold the ACL.**
  - They learn the full member list, a privacy residue.
  - While the owner is offline they serve on a possibly stale copy.
  - Bounding that staleness needs ACL expiry, which is a capability-style TTL by another name.
- **Cedar runs on every serving node**, so the owner's policy set travels to third parties. Cedar is also heavy to build (OOM note at `Cargo.toml:7-18`).
- **Revocation decided on another node takes effect only after the ACL propagates.**

**Invariants**

| Invariant | B       | Why                                          |
| --------- | ------- | -------------------------------------------- |
| Inv1      | Yes     | The owner is the only author of ACL entries. |
| Inv2      | Partial | Providers see members and policy.            |
| Inv3      | Yes     | —                                            |

**Future fit**

| Plan | B       | Why                                                                                                             |
| ---- | ------- | --------------------------------------------------------------------------------------------------------------- |
| P1   | **No**  | Authority is an ACL lookup, not a capability.                                                                   |
| P2   | Partial | Opaque storage and quotas work, but the member list leaks and revocation goes stale while the owner is offline. |
| P3   | Yes     | Fetch and Read are separate roles.                                                                              |

**Gossip:** removed; the Space ALPN does subscription and push. **Cedar:** kept and expanded onto the request path.

**Verdict.** A sound design, and the closest relative of D. It is rejected because it fails the owner's stated P1 preference and is weaker on P2 privacy. Most of its machinery (manifest, subscription, W1, key release) is reused in D.

### 6.4 Candidate C — Willow (iroh-willow, or willow25 with Meadowcap plus Kinhive's own sync)

**Shape.** Adopt the Willow data model and the Meadowcap capability system:

- The Willow data model is **Final**: namespaces, subspaces, paths and timestamps, with newer writes replacing older ones and prefix pruning.
- Meadowcap is **Final** (21.11.2025): owned and communal namespaces, capabilities scoped to areas (subspace, path prefix, time range), read and write split.

There are three ways to get it:

- **C1 — iroh-willow as published.** The `main` manifest of n0-computer/iroh-willow declares version 0.28.0, edition 2021, rust-version 1.77, `iroh = 0.34.0`, and iroh-blobs from the git branch `matheus23/verified-streams`. The repository is not archived. Its last push was on 2026-08-31, and its most recent commits are dependency bumps (2026-04-27, 2026-04-07, 2026-02-10). The crate on crates.io is 0.0.1 (2025-02-07). It cannot link against iroh 1.x without a port.
- **C2 — willow25 plus Kinhive's own sync.** willow25 0.7.9 (2026-08-27) implements the data model and Meadowcap. The Willow Rust page announces storage and the Drop Format "over the coming weeks" and lists no sync. Confidential Sync is still a **Proposal**. Kinhive would write a WGPS-like sync, with or without the confidential extensions, on iroh 1.x.
- **C3 — C2, and also replace iroh-blobs** with Willow payload transfer. Rejected outright. It gains nothing over BLAKE3-verified iroh-blobs and removes the component that P2 possession audits rely on.

```mermaid
flowchart TB
  subgraph CONE["C1 - iroh-willow as published"]
    C1APP["Kinhive app"]
    C1W["iroh-willow 0.28<br/>WGPS and Meadowcap"]
    C1B["iroh-blobs from a git branch"]
    C1I["iroh 0.34 - cannot link with iroh 1.x"]
  end
  subgraph CTWO["C2 - willow25 plus own sync"]
    C2APP["Kinhive app plus own key release and contracts"]
    C2SYNC["Own WGPS-like sync<br/>confidential sync spec is a Proposal"]
    C2W["willow25 0.7<br/>data model and Meadowcap"]
    C2B["iroh-blobs - ciphertext payloads"]
    C2I["iroh 1.x Endpoint"]
  end
  C1APP --> C1W
  C1W --> C1B
  C1W --> C1I
  C2APP --> C2SYNC
  C2SYNC --> C2W
  C2SYNC --> C2B
  C2SYNC --> C2I
```

Key flow under C2, following Willow's encryption guidance (the protocol encrypts nothing itself):

```mermaid
sequenceDiagram
  participant OWN as Owner host-a
  participant RDR as Reader host-b
  participant BAK as Backup peer host-c
  OWN->>RDR: Meadowcap read capability for the Space area
  OWN->>RDR: Path and payload keys delivered out of band
  OWN->>BAK: Meadowcap read capability without any key
  BAK->>OWN: Sync of encrypted entries and payloads
  OWN-->>BAK: Entries with encrypted path components and plaintext timestamps and lengths
  Note over OWN: Owner goes offline
  RDR->>BAK: Sync using its read capability
  BAK-->>RDR: Encrypted entries and payloads
  RDR->>RDR: Decrypt with the out-of-band keys
  Note over OWN,BAK: Revocation is non-renewal of time-limited capabilities. Inference - a write capability can still create entries backdated inside its old time range.
```

**Supporting evidence**

- **Encryption:** the Willow E2E page states "Willow has no built-in mechanisms for encrypting data". It keeps timestamps in plaintext, encrypts paths per component, and notes that peers without keys "can still store and replicate the Entry and its Payload". That is exactly the P2/P3 storage role.
- **Revocation** (Willow, "timestamps, really?"): "Repeatedly handing out capabilities that grant access for a small time span imitates the concept of revoking rights ... you simply do not renew". The backdating consequence in the diagram is this analysis's inference.

**Pros**

- **The best-matching model on paper.**
  - Owned namespaces give a single owner root.
  - Area capabilities (subspace, path prefix, time range) are the attenuation P1 asks for.
  - The read and write split already exists.
  - Untrusted replicas that store ciphertext are an explicit use case.
- **Path shapes already agree.** TB-DOC-KEY v2 defines wire paths as canonical byte-string segments with explicit bounds (DOC-KEY-001, DOC-KEY-003: 1020 bytes per segment, 16 KiB per path, 256 segments; `specs/sync-reconciliation.md:80-86`). Willow paths are sequences of bounded byte-string components. Whether the Willow'25 bounds match was not checked.
- **Upstream alignment.** The iroh team has said it wants to be "explicit, vocal supporters of projects like Automerge, Willow, UCANs" ("Smaller is better").

**Cons**

- **No usable Rust sync on iroh 1.x today.** C1 is pinned to iroh 0.34; C2's sync must be written from scratch.
- **The privacy of sync itself is unsettled.** Confidential Sync is a Proposal, so what a peer learns during reconciliation is not yet defined.
- **Key management is entirely Kinhive's job.** Epochs, key release and contracts must be built either way, so Willow saves only the capability format and the data model.
- **Revocation is time-bounded only.** Meadowcap has no deny-list concept, and write revocation leaves a backdating window (inference).
- **Holders can delegate.** Any Meadowcap holder can extend its capability, attenuated, to another key. P1 permits delegation within the holder's own attenuation. Invariant 1 ("Permissions must NEVER propagate peer-to-peer") does not. Enforcing Invariant 1 needs a Kinhive-specific verifier profile ("every delegation must be signed by an owner key"). Since R2, D has an opt-in Mint right (§ 6.5.2), so delegation as such no longer separates C2 from D. What remains is that Meadowcap delegation is open to every holder and ends only by expiry, while D's Mint is off by default and chain-revocable (§ 9.4).
- **Last-writer-wins by timestamp with prefix pruning** is a destructive semantic (one newer entry at a prefix deletes everything below it). It conflicts with owner-sequenced conflict handling and needs care for Story 91.
- **Timestamps and lengths stay in plaintext** for providers.

**Invariants**

| Invariant | C2      | Why                                                          |
| --------- | ------- | ------------------------------------------------------------ |
| Inv1      | Partial | Holder delegation is native; a verifier profile is needed.   |
| Inv2      | Partial | Confidential sync is a Proposal; timestamps are plaintext.   |
| Inv3      | Partial | Destructive prefix semantics; time-bounded write revocation. |

**Future fit**

| Plan | C2  | Why                                                     |
| ---- | --- | ------------------------------------------------------- |
| P1   | Yes | Meadowcap is a capability system with area attenuation. |
| P2   | Yes | Providers store and replicate ciphertext.               |
| P3   | Yes | A read capability without a key is Fetch-without-Read.  |

**Gossip:** removed. **Cedar:** removed, or kept as an owner-local mint policy.

**Verdict.** Watch and prototype, but do not adopt now. The disqualifying gap is not the model; it is the missing, unproven sync and confidential-sync layer that Kinhive would have to write anyway. That layer is a larger and riskier own-protocol than D's, and it comes with weaker revocation. D deliberately keeps its shapes Willow-compatible:

- byte-segment paths;
- caveats shaped like areas (path prefix plus validity window plus rights);
- Ed25519 identities.

So if willow25 or iroh-willow ships sync on iroh 1.x and Confidential Sync becomes Final (falsification trigger 5, § 6.14), moving to C costs a format migration, not a redesign. Whether Willow'25 uses Ed25519 keys compatible with iroh NodeIds is unverified (§ 7.7).

### 6.5 Candidate D — Capability-native Space Protocol (recommended)

#### 6.5.1 Shape

D is a disruptive option: it changes the identity, authority and encryption model of a Space.

**Components:**

- **A new workspace crate, `kinhive-protocol`**, with no dependency on the app's HTTP or storage layers. It contains:
  - capability minting and verification;
  - the **manifest log** (owner sequencer, signed heads, paged encrypted snapshot);
  - the **key service** (epochs, wrapping, release);
  - a **Space ALPN session** that handles subscribe, head and page fetch, key release, write submission and catalog. Its ALPN name, for example `/kinhive/space/1`, is a proposal.
  - a **blob gate** keyed by (Space, hash) and bound to the session's capability.
- **iroh-blobs** stays as a ciphertext-only transport. Push stays disabled, as today (`blob_auth.rs:367-372`).
- **iroh 1.x Endpoint**: `after_handshake` remains a coarse pre-filter, and `disconnect_peer` enforces revocation immediately.

**Removed:** iroh-docs, iroh-gossip, `/kinhive/trust-announce/1`, `space_authors`, the zero-byte sentinel, and the docs and gossip entries in `IROH_ALPNS`.

```mermaid
flowchart TB
  subgraph DAPP["Kinhive app"]
    DHTTP["HTTP API and services"]
    DES["Event store with capability and epoch events"]
    DPOL["Owner-local mint policy<br/>typed rules or reduced Cedar"]
    DFS["FS watcher, reconciler, TB-DOC-KEY"]
  end
  subgraph DPROTO["kinhive-protocol crate"]
    DCAP["Capability mint and verify<br/>holder-bound and attenuable"]
    DMAN["Manifest log<br/>owner-signed heads and encrypted pages"]
    DKEY["Key service<br/>epochs, wrapping, release"]
    DALPN["Space ALPN session<br/>subscribe, fetch, keys, writes, catalog"]
    DGATE["Blob gate per Space and hash"]
  end
  DBLOBS["iroh-blobs - ciphertext only"]
  DEP["iroh 1.x Endpoint<br/>hooks and per-peer close"]
  DHTTP --> DES
  DHTTP --> DPOL
  DPOL --> DCAP
  DFS --> DMAN
  DMAN --> DKEY
  DALPN --> DCAP
  DALPN --> DMAN
  DALPN --> DKEY
  DGATE --> DCAP
  DGATE --> DBLOBS
  DEP --> DALPN
  DEP --> DGATE
```

**Designed as a reusable library (review point 7).** `kinhive-protocol` is built as a reusable library from day one:

- **Generic core only:** capability mint and verify, the encrypted manifest log with signed heads, the key service and epochs, the session protocol and the blob gate.
- **App policy stays outside the crate:** mint rules (§ 6.10), UI, file watching, the reconciler and activity logging belong to the app. This is the split the Protocol Layer Vision asks for (§ 2.2).
- **Neutral naming in the public API:** "Space" becomes a neutral term such as collection or namespace; Kinhive's product terms stay in the app.
- **Versioned wire formats:** tokens, heads, pages and session messages each carry a version.
- **A standalone spec document** describes the wire protocol independently of the code. It doubles as the vehicle for upstream engagement (§ 6.15).
- **No publication or promotion before a second real consumer exists**, and no stability promises before then. Inside the workspace the split is already justified, because the backend is the crate's library consumer (§ 2.2). Publishing beyond Kinhive waits for the same condition applied outside the project.

#### 6.5.2 Capabilities (P1)

**Token.** A capability carries:

- version;
- space anchor;
- issuer (an owner device key, or a holder with Mint);
- holder (a NodeId);
- rights (a subset of Fetch, Serve, Read, Write, Delete, Discover, Mint);
- path scope (a set of byte-segment prefixes);
- an optional create-only caveat on Write (§ 6.5.5);
- not-before and expiry;
- capability id;
- parent capability id and chain (Space root → device certificate → any Mint links);
- an Ed25519 signature.

The caveats are fixed fields, with no policy language, so verification stays a small set of pure checks.

**Verification.** Run by the owner, or by a provider for Fetch and Serve requests:

1. The chain verifies up to the Space root, and every non-owner issuer in it holds a Mint capability earlier in the same chain.
2. The holder equals the TLS-authenticated NodeId of the current connection.
3. Rights, scope and window are each a subset of the parent's.
4. The capability has not expired (with a stated clock-skew allowance).
5. Neither the capability id nor any ancestor id in its chain is on a deny list the verifier knows (P-CAP-13).

Any failure means deny, with no payload (P-CAP-08, P-CAP-09).

**One-way delegation and the Mint right.**

- Authority originates only at owner keys (P-CAP-01). By default, only owner keys bind new holders.
- A holder may narrow what it presents. That changes nothing for anyone else, because the holder binding stays its own NodeId.
- A holder without Mint cannot produce a capability for a different holder: the verifier rejects any link whose issuer is neither an owner key nor the holder of a Mint capability in the same chain (P-CAP-04).
- **Mint (delegated minting, opt-in).** An owner key may add Mint to a grant (ambiguity A1, resolved in R2). The Mint holder mints capabilities for new holders whose rights, scope and window are subsets of its own (P-CAP-03), so delegation never amplifies. A Mint capability is holder-bound and finite like any other. Each minted capability records its parent id and issuer, so revoking the parent cascades to every descendant (P-CAP-13), and an issuer can revoke its own grants.
- **Invariant 1.** Delegated minting conflicts with the literal wording "Permissions must NEVER propagate peer-to-peer". It keeps the invariant's intent under the restatement proposed for owner sign-off (§ 8, § 9.4): authority originates only at owner keys and is only ever attenuated, delegation never amplifies authority, and revocation authority stays on the granting side. With Mint off, which is the default, authority never propagates peer to peer, exactly as before R2.
- **HA cluster management.** A multi-device owner (root-certified device keys, A4) plus delegated Mint for cluster members is "sharing the ability to mint". Mint records and chain audit keep every delegation attributable: who minted what, to whom, under which parent.
- **Re-sharing.** Delegated minting is the origin-revealing re-share mode. The default isolated re-share needs no Mint at all (§ 6.5.13).

**Format options.**

| Option                     | Status                             | Assessment                                                                                                                                                                                    |
| -------------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Own minimal format         | Recommended                        | Postcard-encoded, fixed caveats                                                                                                                                                               |
| biscuit-auth 6.0.0         | Fallback (falsification trigger 6) | Offline attenuation by appended blocks, Datalog checks, revocation ids. Bearer by default, so holder binding needs a check against the TLS peer, and the whole chain is visible to verifiers. |
| Meadowcap through willow25 | Prototype only                     | —                                                                                                                                                                                             |
| UCAN                       | Rejected                           | The crate `ucan` is at 0.7.0-alpha.1 (2023) and `rs-ucan` is not on crates.io.                                                                                                                |

```mermaid
flowchart LR
  ROOT["Space root key<br/>owner devices only"]
  DEV["Owner device key<br/>certified by the root"]
  CAPB["Capability for host-b<br/>Fetch and Read, path scope, expiry<br/>no Mint"]
  CAPC["Capability for backup host-c<br/>Fetch and Serve, expiry"]
  CAPE["Capability for host-e<br/>Fetch, Read and Mint, expiry"]
  CAPF["Capability for host-f<br/>minted by host-e<br/>a subset of the host-e rights"]
  PRES["Presentation by host-b<br/>optionally narrowed further"]
  VER["Verifier<br/>chain to root, Mint on every non-owner issuer,<br/>holder equals TLS peer, subset, not expired,<br/>no denied ancestor"]
  FORBID["Capability for host-d<br/>signed by host-b"]
  ROOT --> DEV
  DEV --> CAPB
  DEV --> CAPC
  DEV --> CAPE
  CAPE -->|delegated mint| CAPF
  CAPF --> VER
  CAPB --> PRES
  PRES --> VER
  CAPB -.->|holder tries to mint onward| FORBID
  FORBID -.->|rejected - issuer does not hold Mint| VER
```

#### 6.5.3 Manifest protocol — replaces iroh-docs and iroh-gossip

- **The owner sequences.** The active owner device gives each change to a Space the next sequence number and signs a head: {space, epoch, seq, root, prev, timestamp}. This settles conflicts at sequencing time (§ 6.5.5) instead of through timestamp last-writer-wins across authors (pain 8).
- **State is a paged, Merkle-rooted snapshot.** Each entry holds:
  - the path (encrypted);
  - the file metadata;
  - the content hash list;
  - the per-version content key.

  Pages are encrypted with the epoch key using deterministic SIV-style encryption, so a page that did not change keeps the same ciphertext and hash within an epoch. Readers and providers compare Merkle roots and fetch only changed pages. Pages are blobs, so providers store and serve them like content.

- **Deletes are implicit.** An entry is deleted when it is absent from the next snapshot. Tombstone metadata for Story 91 opt-out lives in the decrypted layer.
- **Head acceptance.** Peers accept the highest valid (epoch, seq). Two different signed heads with the same (epoch, seq) are proof of equivocation: sync for that Space halts and the user is alerted.
- **Subscription replaces gossip.**
  - Holders with a live capability keep a stream open on the Space ALPN, and the owner pushes new heads.
  - Providers relay signed heads. They cannot forge heads, but they can withhold them, which is a freshness risk handled through head timestamps and direct owner contact when the owner is online.
  - The 3 s loop (`config.rs:149`) remains a polling fallback.
- **Two layers.**
  - The storage layer is what Fetch and Serve holders see: ciphertext hashes, sizes and signed heads.
  - The meaning layer is what Read holders see after decryption: paths, metadata and content keys.

  This split is what lets P2/P3 parties store and serve without reading.

#### 6.5.4 End-to-end encryption and key distribution (P2, P3)

**Key hierarchy.**

| Key               | What it is                                                        |
| ----------------- | ----------------------------------------------------------------- |
| Space root key    | Ed25519 signing key, kept on owner devices only.                  |
| Owner device keys | Certified by the root key.                                        |
| Epoch key         | Symmetric; encrypts manifest pages for one epoch.                 |
| Content key       | One per file version; stored inside the encrypted manifest entry. |

**Content encryption** uses chunked AEAD with a fixed chunk size. Ciphertext then stays compatible with iroh-blobs' verified range requests, and readers can decrypt partially. This is compatible with Story 17's plan: a per-Space key from the Space keypair (line 45) via HKDF (line 71). The Space keypair becomes the Space root key instead of the docs namespace key.

**Renames and deduplication.**

- A rename or move changes only the manifest; content keys and ciphertext stay as they are.
- Deduplication inside a Space:
  - Keyed-convergent content keys (derived from a Space secret and the plaintext hash) allow it, but reveal equality inside the Space to Read holders.
  - Random keys forbid it.
  - The choice is a prototype item (§ 7.4).
- There is **no deduplication across Spaces**, because cross-Space equality is a leak.
- The manifest maps each path to its content key and ciphertext hashes. It is the "indirection layer" that the trusted-peer analysis anticipated (line 289).

**Key release = Read.**

- **K1:** the owner, when online, releases the wrapped epoch key over a session bound to the holder, after checking the chain, holder, deny list and mint policy.
- **K2:** the owner pre-seals key envelopes for existing Read holders and stores them on providers. This allows epoch catch-up while the owner is offline.
- K1 is the default; K2 is ambiguity A7.

**Effect on today's plaintext blob model** (brief consequence 1):

| Component             | Change                                                                                                                                       |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `blob_auth`           | Authorises per (Space, hash) against the session's Fetch capability instead of "any share grant", and serves ciphertext only.                |
| Multi-source download | Accepts only providers that prove Serve for the Space; verifies BLAKE3 over ciphertext, then decrypts.                                       |
| content-announce      | Must carry the Serve proof, which closes F5.                                                                                                 |
| Conflict resolution   | Moves to the owner's sequencer (§ 6.5.5).                                                                                                    |
| FS materialisation    | Unchanged after decryption: TB-DOC-KEY runs on decrypted paths. Empty files become entries without a blob, so the `\x00` sentinel goes away. |

```mermaid
sequenceDiagram
  participant OWN as Owner host-a
  participant BAK as Backup peer host-c
  participant RDR as Reader host-b
  OWN->>OWN: Encrypt chunks with content keys and manifest pages with the epoch key
  OWN->>BAK: Capability with Fetch and Serve
  BAK->>OWN: Subscribe on the Space ALPN
  OWN-->>BAK: Signed head and ciphertext page index
  BAK->>OWN: Fetch ciphertext pages and blobs
  OWN-->>BAK: Ciphertext only
  OWN->>RDR: Capability with Fetch and Read
  RDR->>OWN: Key request on a session bound to host-b
  OWN->>OWN: Check chain, holder, deny list and mint policy
  OWN-->>RDR: Epoch key wrapped for host-b
  Note over OWN: Owner goes offline
  RDR->>BAK: Fetch request with its capability
  BAK->>BAK: Verify capability chain and holder
  BAK-->>RDR: Ciphertext pages and blobs
  RDR->>RDR: Decrypt, check TB-DOC-KEY, materialize
  Note over BAK: Never holds any key
```

#### 6.5.5 Writes — W1, owner-sequenced (resolves the Story 79 write model)

**The writer:**

1. Holds a Write capability.
2. Encrypts new content with a fresh content key.
3. Submits a signed WriteOp containing:
   - the base sequence it last saw;
   - path operations, encrypted with the epoch key if it also holds Read, or sealed to the owner if it does not (a "drop box", A8);
   - content hashes;
   - the content keys, wrapped for the owner.

**The owner:**

1. Verifies the capability, the deny list, the path scope, the DOC-KEY rules on the decrypted paths, and the base sequence.
2. **Pulls** the ciphertext from the writer. Owner-pull matches today's disabled push.
3. Appends the operation and signs the next head.

A stale base with colliding paths produces a recorded conflict copy, not a silent last-writer-wins.

**Revocation applies at sequencing time** (P-CAP-11), so a revoked writer's queued operations are rejected. While the owner is offline, writes wait in the writer's queue. Offline multi-writer convergence is not part of the default; the staged path below reaches it only if falsification trigger 3 fires.

**Write, Delete and create-only (review point 5).**

- **Write is destructive within its scope.** A Write holder can overwrite any file in its path scope with empty content, so a separate Delete right cannot prevent destruction, and no vocabulary change can. The real protections are:
  - path-scope attenuation: Write only where destruction is acceptable;
  - owner-sequenced history: overwrites are sequenced, conflict copies are kept, and previous content keys stay in the manifest history unless purged;
  - an optional **create-only** caveat on Write: the holder may create new paths but never overwrite or replace existing ones. This is the real drop-box protection.
- **Delete is still not a write of empty content.** At the manifest level, a tombstone removes the entry from the snapshot, while a written-empty entry is a 0-byte file. The two differ in UX, in mirror and retention semantics (Story 91 lets a peer opt out of destructive operations), and in undelete and audit behaviour.
- **Delete therefore stays a separate right, granted together with Write by default.** The separation buys least privilege: Write without Delete, plus create-only, for append-only folders and drop boxes; Delete without Write for cleanup roles. It also gives Story 91 a clean hook. Purge stays an owner-only crypto-shredding action (A3, § 6.5.6).

**Deferred alternative (falsification trigger 3): multi-writer CRDT merge.** This is the approach of automerge-based systems such as kith. W1, owner-sequenced, stays the default for the file tree, and its rationale stands: a CRDT moves conflict policy and the treatment of a revoked writer's past operations to every reader, gives up single-signer heads, and makes E2EE membership rotation much harder. Instead of a flat rejection, the path is staged:

1. **Disjoint-scope multi-writer, now.** Writers whose path scopes do not overlap merge as a plain union; no CRDT is needed. The HA cluster is a multi-device writer (A4) with a leased sequencer per Space.
2. **CRDT mode, behind trigger 3.** If offline multi-writer becomes a product requirement, designated subspaces switch to capability-signed operations (kith-style) that readers merge. Its costs are explicit:
   - a revoked writer's operations **remain merged**, because unmerging is destructive;
   - purge and crypto-shredding (Story 86) become hard, because contributions are entangled in the merged state;
   - merge authority is distributed, which weakens owner-held conflict authority (the Invariant 1 tension);
   - E2EE key rotation on membership change gets much harder.
3. **Hybrid.** The tree stays owner-sequenced, and Automerge-backed collaborative documents become a leaf content type.

Whether multi-writer merge is a product requirement now is ambiguity A12 (default: no). If it is, trigger 3 fires and C2 and kith are re-scored.

```mermaid
sequenceDiagram
  participant WRT as Writer host-b
  participant OWN as Owner host-a
  participant PROV as Provider host-c
  WRT->>WRT: Encrypt new content with a fresh content key
  WRT->>OWN: Signed WriteOp with base seq, path ops and wrapped content keys
  OWN->>OWN: Verify capability, deny list, path scope, DOC-KEY rules and base seq
  OWN->>WRT: Pull ciphertext blobs
  WRT-->>OWN: Ciphertext
  alt Base seq is current or paths do not collide
    OWN->>OWN: Append and sign head seq plus one
    OWN-->>WRT: Accepted with the new head
  else Stale base with colliding paths
    OWN->>OWN: Record a conflict copy and sign the head
    OWN-->>WRT: Accepted as a conflict copy
  end
  OWN->>PROV: Push the signed head
  PROV->>OWN: Fetch new ciphertext pages and blobs
```

#### 6.5.6 Revocation, epochs and purge (brief consequence 3)

**Where the owner verifies** (key release, write sequencing, owner-served fetch):

- `CapabilityRevoked` adds the capability id to the deny list.
- `disconnect_peer` closes the holder's sessions.
- Denial is immediate, and the holder cannot reconnect usefully. This fixes F2.
- **Chain revocation (P-CAP-13).** Revoking a Mint capability revokes every capability minted under it. Verifiers check every ancestor id against the deny list, so one entry covers the whole subtree, and revocation notices to third parties carry the same ids. An issuer can revoke what it minted; the owner can revoke anything in the Space.

**Where third parties verify** (providers serving Fetch):

- Capabilities held by third parties carry a short TTL and are renewed by the owner (P-CAP-06).
- The owner may also attach a signed revocation notice to the next head.
- A provider denies once it has the notice or once the capability expires.
- The TTL value is a prototype decision. It trades renewal traffic against revocation lag.

**Read revocation is lazy**, as in kith (epoch rotation) and lait (lazy revocation, per brief):

- `EpochRotated` creates a new epoch key.
- **Only manifest pages** are re-encrypted.
- Remaining readers get the new key through key release.
- The revoked reader keeps whatever it could already decrypt (unavoidable; see § 7.2) but cannot read anything sequenced after the rotation.
- Eager re-encryption of content is an explicit owner action. It costs a full rewrite plus a re-fetch by providers.

**Purge (Story 86)** becomes crypto-shredding plus best-effort deletion:

- The owner destroys the Space's epoch and content keys.
- It asks providers to delete.
- A provider that refuses keeps ciphertext it can never decrypt.

**Story 88's per-entitlement cascade** revokes the capability ids recorded on the mint record and, through P-CAP-13, everything minted under them.

**New domain events:**

- `CapabilityMinted`
- `CapabilityRenewed`
- `CapabilityRevoked`
- `EpochRotated`
- `StorageContractGranted`
- `StorageContractEnded`

Replay stays safe because tickets' typed constraints are already in events. The `cedar_policy` field of `Issued` (`ticket_reducer.rs:45`) becomes historical.

```mermaid
sequenceDiagram
  participant OWN as Owner host-a
  participant OLD as Revoked reader host-d
  participant RDR as Remaining reader host-b
  participant PROV as Provider host-c
  OWN->>OWN: CapabilityRevoked event and deny-list entry
  OWN->>OLD: Close all sessions
  OWN->>OWN: EpochRotated event with a new epoch key
  OWN->>OWN: Re-encrypt manifest pages only
  OWN->>PROV: Signed head plus optional revocation notice
  RDR->>OWN: Key request on a bound session
  OWN-->>RDR: New epoch key wrapped for host-b
  OLD->>PROV: Fetch with the revoked capability
  alt Notice received or capability expired
    PROV-->>OLD: Denied without payload
  else Notice not yet received and capability still valid
    PROV-->>OLD: New-epoch ciphertext that host-d cannot decrypt
  end
  Note over OWN,PROV: Lazy revocation - host-d keeps what it could already read but nothing newer
```

#### 6.5.7 Storage pooling — provider-minted Store contracts (P2, generalising Story 99)

A peer that contributes disk is the **grantor of its own disk**. Its local policy mints a **Store** capability to the owner, carrying a quota, a duration and audit terms. That grants nothing over the Space, so one-way trust holds in both directions. The flow:

1. The owner mints Fetch and Serve for the Space to the provider.
2. The provider **pulls** ciphertext and accounts the bytes against the contract locally.
3. The owner audits possession by asking for random verified byte ranges. BLAKE3-verified streaming makes each audit cheap and self-proving.

While the owner is offline:

- Existing capability holders keep fetching from providers. Story 99's availability-after-origin-departure is the normal case.
- New joins do not happen by default, because only owner keys mint. With an opt-in Mint right (§ 6.5.2), a delegate can admit new holders within its own rights, but key release to a new Read holder still waits for an owner device (K1, § 6.5.4). An HA cluster of owner devices (A4) closes that gap.
- The provider set (Serve holders with live Store contracts) **is** the availability set (brief consequence 5).

Retention against purge (Stories 86, 91, 99) becomes:

- the contract duration;
- the owner's delete request;
- crypto-shredding as the guarantee.

Reciprocity, meaning whether contributing storage earns storage, is ambiguity A5.

```mermaid
sequenceDiagram
  participant PROV as Provider host-c
  participant OWN as Owner host-a
  participant RDR as Reader host-b
  PROV->>PROV: Local policy allows a storage contract for host-a
  PROV->>OWN: Store capability with quota N bytes and duration D days
  OWN->>PROV: Capability with Fetch and Serve for the Space
  PROV->>OWN: Pull ciphertext pages and blobs
  PROV->>PROV: Account bytes against the contract and refuse beyond quota
  loop Possession audit
    OWN->>PROV: Request random verified byte ranges
    PROV-->>OWN: Ranges with BLAKE3 proofs
  end
  Note over OWN: Owner goes offline
  RDR->>PROV: Fetch with its capability
  PROV-->>RDR: Ciphertext
  Note over PROV: Holds no key and cannot grant anything
```

#### 6.5.8 Metadata residue — what "minimal" costs (brief consequence 4)

| A Fetch or Serve holder can still learn ...                                                     | Mitigation                                                                                                                                         | Cost                                                                                                   |
| ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| That the Space exists, via an anchor key that links it across providers                         | A different anchor per provider, chained to the root privately                                                                                     | More key material; anchor derivation rules                                                             |
| File sizes, from ciphertext sizes                                                               | Padding to size buckets                                                                                                                            | Storage overhead (measure, § 7.4)                                                                      |
| Number of files and churn                                                                       | Padded manifest pages; fixed chunk size                                                                                                            | More pages and bytes                                                                                   |
| When changes happen                                                                             | Batched heads (at most one per interval)                                                                                                           | Latency above the 3 s baseline                                                                         |
| Who reads, from requester NodeIds                                                               | Optional per-Space endpoint keys for readers                                                                                                       | Several endpoints per node; more relay and discovery traffic (Story 96)                                |
| Equality of content across Spaces                                                               | Per-Space keys, no cross-Space deduplication                                                                                                       | No cross-Space deduplication                                                                           |
| The capability chain: holder ids, issuer device                                                 | Minimal chain; holder ids visible only to verifiers the holder contacts (ambiguity A6)                                                             | None, if accepted                                                                                      |
| Network location of the owner                                                                   | Relay-only mode (Story 96); `IncomingFilter` allowlist (early-connection-auth analysis)                                                            | Relay dependency                                                                                       |
| That the node exists at all. Anyone who can send it a UDP packet learns this, not only holders. | Tiered existence privacy T0–T3: silent drop outside an allowlist, an OS-level knock, a capability-derived ClientHello token, camouflage (§ 6.5.12) | Allowlist upkeep; T2 is best-effort until hardened upstream; traffic analysis still sees live sessions |

Today, by contrast, any peer admitted to docs learns paths, sizes, hashes, timestamps and author keys of **every** Space (F1). D's default residue (sizes, counts, timing, requester ids) is limited to Fetch and Serve holders of **one** Space. Each further reduction can be bought separately.

#### 6.5.9 Effect on existing modules

Paths are relative to `packages/backend/`.

| Module (`src/`)                                                                       | Effect under D                                                                                                                                                                                  |
| ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `auth.rs` (AuthHook)                                                                  | Kept as a coarse pre-filter: known NodeIds with a live capability. The managed list shrinks to blobs plus the Space ALPN. The Space ALPN decides before any payload (P-CAP-09).                 |
| `blob_auth.rs`                                                                        | Authorises per (Space, hash) against the session's capability; serves ciphertext only; push stays disabled. `tests/blob_auth_security.rs` stays as a canary for upstream `EventMask` semantics. |
| `sync/multi_source_download.rs`                                                       | The provider filter becomes "proved Serve for this Space", replacing the `can_sync_from` check (line 101).                                                                                      |
| `protocol/content_announce.rs`                                                        | Announcements carry the Serve proof.                                                                                                                                                            |
| `protocol/trust_announce.rs`                                                          | Retired. Subscription replaces `can_announce_to`, and Serve replaces `can_sync_from`.                                                                                                           |
| `protocol/entitlement_claim.rs`                                                       | Kept during migration, then folded into a claim on the Space ALPN (mint-on-claim).                                                                                                              |
| `services/share_service.rs`, `services/invite_service.rs`, `services/peer_service.rs` | Docs calls are replaced by calls into the protocol crate. `resume_local_doc_syncs` (line 158) disappears. An invite becomes a mint authorisation with no DocTicket.                             |
| `domain/space.rs`                                                                     | `id` becomes the Space root public key, a type from the protocol crate (line 24).                                                                                                               |
| `domain/ticket_policy.rs`, `store/projection_cache.rs`                                | Constraints become mint-rule caveats. Cedar is reduced (§ 6.10).                                                                                                                                |
| `reconciler.rs`, `fs/watcher.rs`                                                      | The watcher produces WriteOps (sequenced directly on the owner) instead of docs inserts. The reconciler consumes decrypted snapshot diffs, and conflicts are decided at sequencing.             |
| `store/mirror_state.rs`                                                               | The `space_authors` table (line 631) and its resolvers (`services/share_service.rs:1013-1016`, `fs/watcher.rs:22`) are removed. Mirror state gains the head, epoch and capability projections.  |
| TB-DOC-KEY, name policy                                                               | Unchanged; applied to decrypted paths.                                                                                                                                                          |
| Zero-byte sentinel                                                                    | Removed: empty files are manifest entries without a blob.                                                                                                                                       |

#### 6.5.10 Ecosystem fit — what D borrows rather than invents

| Source                                             | What D takes                                                                                                                                                                        |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| iroh 1.x                                           | ALPN routing, `EndpointHooks` and per-peer close, on a stable 1.x API.                                                                                                              |
| iroh-blobs                                         | Verified streaming, ranges and `FsStore`.                                                                                                                                           |
| irpc 0.17.0 ("streaming rpc system based on quic") | A candidate for Space ALPN framing, against hand-rolled postcard framing (§ 7.4).                                                                                                   |
| iroh-rings 0.8.2                                   | Shows the "deny before payload" pattern (`RingGate`), adopted as P-CAP-09. Its rings are an ACL model (Read, Write, Delete with lazy expiry), so it belongs to B's family, not D's. |
| kith                                               | Prior art for epoch rotation and a signed, hash-chained membership log with Admin, Writer and Reader roles. It is alpha.                                                            |
| lait                                               | Key rotation and lazy revocation, per brief.                                                                                                                                        |
| iroh-http (awesome-iroh)                           | HTTP-like request and response over iroh QUIC streams. It was not found on crates.io (§ 7.7), so it is a pattern for now, not a dependency.                                         |
| Willow                                             | Shape compatibility (§ 6.4).                                                                                                                                                        |
| biscuit-auth                                       | The format fallback.                                                                                                                                                                |

Where these patterns fit across the candidates (brief item c):

- iroh-rings is the natural gate library for **B**.
- kith- and lait-style epochs and membership logs inform the key lifecycle of **D** and **C2**. They are not dependencies.
- irpc and iroh-http are framing helpers usable by **B**, **C2** and **D** alike. None of them carries the authority model.

#### 6.5.11 Assessment of D

**Pros**

- Expresses P1, P2 and P3 natively, and preserves Invariants 1–3 by construction: owner-rooted minting (owner-only unless the owner opts in to Mint, which only ever attenuates), holder binding, deny-before-payload, key release kept separate from transport.
- Removes pains 1–5, 7–9 and 11 (§ 4.6) and most of pain 6. The Space ALPN is its own gate, while the blobs path still relies on `EventMask` interception, which now guards ciphertext only. Pain 10 goes first, in Phase 1.
- Removes F1, F3 and F4 structurally because docs is gone, fixes F2 (capabilities bound to holders with deny lists), and fixes F5 (Serve-proven announcements). F6 is a documentation task (§ 7.6).
- The dependency surface shrinks to iroh, iroh-blobs and audited crypto crates, which unblocks iroh-blobs 0.104 and later.
- Realises the Protocol Layer Vision (`spdd/analysis/...-bilateral-trust-and-sharing-primitives.md:201-244`) as an extractable crate.
- Takes Cedar off the wire.

**Cons**

- Kinhive owns a sync protocol and a cryptographic composition, so the correctness and security risk moves in-house. Mitigations:
  - single-writer sequencing, which is much simpler than multi-writer set reconciliation;
  - property tests;
  - external review (§ 7.3, § 7.5).
- New joins and writes need the owner online by default. Opt-in Mint (§ 6.5.2) and an HA cluster of owner devices (A4) narrow this.
- Losing the owner's keys means losing data in E2EE Spaces.
- Providers can still see sizes and timing unless padding and batching are paid for.
- Every Space must be re-identified (a new root key) and re-invited.

**Invariants**

| Invariant | D                                          |
| --------- | ------------------------------------------ |
| Inv1      | **Yes**                                    |
| Inv2      | **Yes** (the residue is listed in § 6.5.8) |
| Inv3      | **Yes**                                    |

**Future fit**

| Plan | D       |
| ---- | ------- |
| P1   | **Yes** |
| P2   | **Yes** |
| P3   | **Yes** |

**Gossip:** removed. **Cedar:** reduced, and deleted at Phase 5 by default (§ 6.10).

#### 6.5.12 Existence privacy (scan resistance)

Review point 2 raises the privacy bar from "what holders learn" (§ 6.5.8) to "whether anyone can tell that the node exists at all", against port scans and timing probes. Invariant 2 asks for "minimal information leakage to unauthorized peers". A node that answers a probe leaks its existence and, through its handshake, its software stack.

**What iroh 1.4.1 offers today.**

- **Silent drop exists.** `Router::incoming_filter` returns one of `IncomingFilterOutcome::{Accept, Retry, Reject, Ignore}`. `Ignore` means "Ignore the connection entirely. The remote gets no response and will eventually time out" (iroh v1.4.1, `iroh/src/protocol.rs`). A scanner then sees a dead UDP port.
- **The filter decides on what the first packet shows.** Its cheap predicates are network-level: `Incoming::remote_addr()` and `remote_addr_validated()`. iroh's `iroh/examples/incoming-filter.rs` uses them for `Retry` address validation. The `incoming_filter` documentation also names `Incoming::decrypt()` and calls it "relatively expensive". It decrypts the client's first Initial, and `DecryptedInitial::alpns()` returns the offered ALPN list, best-effort: it "is not guaranteed to succeed if the ClientHello spans multiple packets".
- **Identity is not available that early.** The remote's NodeId is authenticated only inside the TLS handshake, through the certificate in the client's second flight, after the server has already responded. Endpoint hooks run only after the QUIC/TLS handshake (iroh documentation, "Endpoint hooks"). Identity-gated silence is therefore impossible before the handshake with today's API; only address-gated or token-gated silence is possible. This matches the early-connection-auth analysis (§ 2.2), which recorded that `after_handshake` is defence in depth only and recommended an `IncomingFilter` allowlist.

**Why half-measures do not hide the node.**

- **Anyone can read the ClientHello.** The keys that protect a QUIC Initial derive from a well-known initial salt, and the TLS handshake bytes travel in CRYPTO frames (RFC 9001 § 4.1.3). Any observer can decrypt an Initial and read the ClientHello, including the ALPN list (SANS ISC diary 30720). iroh with custom ALPNs is therefore a fingerprint for active scans, and QUIC scanners exist: quicmap, zmap-QUIC/QScanner and JA4Scan-QUIC.
- **A refusal is a fingerprint too.** A refusal gated on ALPN or SNI still answers, and JA4Scan records "the shape of the refusal" (FoxIO). Only total silence looks like a closed port.
- **Rejecting inside rustls is too late.** With a custom `ResolvesServerCert` or `Acceptor`, "a TLS alert has already left the box, so the service is observable" (quinn-rs/quinn#2644).

**The upstream primitive.** quinn-rs/quinn#2644, "Expose TLS handshake bytes from `Incoming`" (open as of 2026-10-20), adds `Incoming::handshake_bytes()` next to `Incoming::ignore()`. It targets exactly this case: "port-knocking style authentication on a UDP service. The goal is for the port to appear closed to scanners that don't carry a pre-shared token (an HMAC, say, embedded in a custom ALPN entry)". Its author verified zero response packets with a packet capture. iroh 1.x runs on n0's QUIC stack, noq, rather than on quinn, and already exposes the ALPN-only, best-effort form of this inspection (above). What Kinhive needs upstream is that inspection made robust and general (§ 6.15).

**Doable today on the server side, outside iroh.** The QUIC Destination Connection ID (DCID) is cleartext in the Initial header, so an OS-level filter (an nftables or eBPF socket match) can act as a knock: it drops UDP unless the DCID carries a rotating HMAC token. Caveats:

- the interplay with Retry and anti-amplification needs care;
- connections over the relay path bypass a UDP filter on the node;
- the client must choose the DCID of its first Initial. noq has a hook for this (`ClientConfig::initial_dst_cid_provider`; the value must stay at least 8 bytes long and unpredictable, RFC 9000 § 7.2), but iroh 1.4.1 does not appear to expose it, so the client side is a small upstream ask (§ 6.15).

**Tiers.**

| Tier | Mechanism                                                                                                                                                              | Availability                                                                                                                                                                                                                                 | What an unauthorised scanner sees                          | Cost or caveat                                                                                                                                                                                                                                                  |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| T0   | `IncomingFilterOutcome::Ignore` for every source not on an IP:port allowlist; no public discovery publication; relay-only where useful (Story 96)                      | Today                                                                                                                                                                                                                                        | A dead UDP port                                            | Allowlist upkeep. It fits Kinhive: the peer set is small, server-to-server and on stable addresses. A peer whose address changes is dropped until the allowlist is updated.                                                                                  |
| T1   | OS-level DCID knock: nftables or eBPF drops UDP unless the DCID carries a rotating HMAC token                                                                          | Server side today, outside iroh; the client needs control of its first DCID (above)                                                                                                                                                          | A dead UDP port                                            | Token rotation and distribution; Retry and anti-amplification interplay; the relay path bypasses it                                                                                                                                                             |
| T2   | ClientHello token gate: a knock token in a custom ALPN entry or extension, derived from a live Fetch or Serve capability and rotating with it; total silence otherwise | Best-effort today for ALPN tokens (`Incoming::decrypt()` in the filter; clients add ALPNs with `ConnectOptions::with_additional_alpns`). Robust once inspection is hardened upstream (quinn-rs/quinn#2644 for quinn, the equivalent in iroh) | A dead UDP port, unless the prober holds a live capability | A ClientHello that spans several Initial packets (for example one carrying a large post-quantum key share) can defeat ALPN extraction; prototype 13 measures this with iroh's actual TLS configuration. Token derivation becomes part of the capability format. |
| T3   | Camouflage: an ordinary HTTP/3 page on `h3`, with the real service behind the secret ALPN                                                                              | Opt-in, on top of T2                                                                                                                                                                                                                         | An ordinary web server                                     | Running a decoy: "nothing here" becomes "something ordinary here"                                                                                                                                                                                               |

**Honest limits.**

- **Hiding from scans is not hiding from traffic analysis.** Legitimate sessions are still visible QUIC flows to anyone on the path.
- **Addressing metadata leaks existence too.** Public discovery publishes NodeId-to-address records, and a self-hosted relay's hostname is a beacon. Story 96's "residual n0 discovery dependency" is part of this surface.
- **Timing side channels are best-effort.** Uniform silence is the mitigation: every unauthorised packet gets the same non-answer.
- **Tension with P2 and HA.** Providers must stay reachable by capability holders while hiding from everyone else. Capability-derived knock tokens (T2) reconcile the two: whoever holds a live Fetch or Serve capability can knock, and nobody else can. A new invitee holds no capability yet, so the invite must carry a first-contact token or an allowlist entry (ambiguity A13).

```mermaid
flowchart LR
  PKT["Inbound UDP packet<br/>QUIC Initial"]
  KNOCK{"T1 OS filter<br/>DCID carries the knock token"}
  RELAY["Relay path<br/>bypasses the OS filter"]
  FILTER{"iroh incoming filter<br/>T0 source on the allowlist<br/>T2 ClientHello carries a live token"}
  TLS["QUIC and TLS handshake<br/>NodeId authenticated"]
  HOOK["after_handshake hook<br/>coarse pre-filter"]
  SPACE["Space ALPN<br/>capability checks before any payload"]
  DROP["Silent drop - Ignore<br/>no response packet"]
  PKT --> KNOCK
  KNOCK -->|token present| FILTER
  KNOCK -->|no token| DROP
  RELAY --> FILTER
  FILTER -->|pass| TLS
  FILTER -->|fail| DROP
  TLS --> HOOK
  HOOK --> SPACE
```

#### 6.5.13 Transitive re-share without origin disclosure

Review point 3: A shares with B (Read), and B re-shares to C with any rights. C must see only B's share and learn nothing about A, unless C knows A through other trust relationships. Review point 4 asks for the opposite in some cases: A lets B mint rights on A's Space. These are two different modes, and the re-sharer chooses one per share.

**Isolated re-share (default).** B re-shares as its own Space `S_B`:

- `S_B` has a fresh root key owned by B, its own manifest and its own sequencing.
- B, which holds Read on `S_A`, re-keys at the manifest layer and re-encrypts content under `S_B` content keys. This follows the "no cross-Space deduplication" stance (§ 6.5.8): ciphertext differs per Space, so content equality does not leak, not even to a provider that stores both Spaces. Sizes and timing can still correlate for such a provider unless padding and batching are paid for (§ 6.5.8).
- C's capabilities chain to `S_B`'s root only. The protocol reveals nothing about A, and A learns nothing about C.
- **Updates (A10).** B re-publishes A's changes into `S_B` as a gateway, so B must be online for them to propagate.
- **Writes (A9).** C's writes land in `S_B`, which B sequences as its owner. They are forwarded upward to A only if B also holds Write on `S_A` ("upward-when-B-write", from the transitive-reshare analysis, § 2.2), and A then sees them as B's writes. If B holds only Read upstream, C can still get Write terms on `S_B`: B's re-share terms are B's own and never modify A's data.
- **Revocation.** A revoking B stops propagation into `S_B`; it does not reach the grants inside `S_B`, because `S_B` is B's Space. C keeps what it already received.
- This is the capability-native form of the transitive-reshare analysis's Candidate D (a namespace owned by B), with encryption added.

**Delegated mint (opt-in, review point 4).** A grants B a Mint right on `S_A` (§ 6.5.2), and B mints capabilities on `S_A` to C, chained to A's root:

- C interacts directly with A's Space and A's providers, so it necessarily learns that A's Space exists: the chain must verify to A's root. This mode is origin-revealing by design and must never be confused with the isolated mode.
- A's verifiers see C and the chain through B (ambiguity A6).
- C's rights are a subset of B's (P-CAP-03), and revoking B's Mint capability revokes C's (P-CAP-13).
- If B also shares `S_B` with C, C holds permissions in both Spaces, which is the owner's "C gets permissions in both A and B".
- It fits HA cluster management and every other case where the origin is meant to be visible.

| Aspect                | Isolated re-share (default)                                                 | Delegated mint (opt-in)                                    |
| --------------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Space C joins         | `S_B`, B's own Space                                                        | `S_A`, A's Space                                           |
| C's chain verifies to | `S_B`'s root                                                                | `S_A`'s root, through B's Mint capability                  |
| What C learns about A | Nothing from the protocol                                                   | That A's Space exists, and its root                        |
| What A learns about C | Nothing                                                                     | C's NodeId and capability, when C contacts A's verifiers   |
| Content keys          | Re-encrypted under `S_B` keys                                               | A's keys, through A's key release                          |
| Who must be online    | B, as the gateway for updates (A10)                                         | A or A's providers, as for any holder                      |
| C's writes            | Sequenced by B in `S_B`; forwarded to A only if B holds Write on `S_A` (A9) | Sequenced by A, within C's attenuated Write                |
| Revocation            | B revokes C in `S_B`; A revoking B stops propagation                        | A or B revokes; revoking B's Mint cascades to C (P-CAP-13) |
| Cost                  | Re-encryption and storage amplification (prototype 14, § 7.4)               | None beyond the chain                                      |

**The owner's exception** ("except when C knows A from other trust options") is satisfied trivially. Even a C that holds capabilities in both Spaces sees two unrelated Spaces, with different roots, keys and ciphertext. It could link them only by comparing content after decryption, and only for data it was given in both.

```mermaid
flowchart LR
  subgraph ISO["Isolated re-share - default"]
    IA["Space S_A<br/>root owned by host-a"]
    IB["host-b<br/>Read on S_A"]
    IS["Space S_B<br/>fresh root owned by host-b<br/>re-keyed and re-encrypted"]
    IC["host-c<br/>capability chained to S_B only"]
    IA -->|Read| IB
    IB -->|re-publishes as gateway| IS
    IS -->|rights chosen by host-b| IC
  end
  subgraph DEL["Delegated mint - opt-in, origin-revealing"]
    DA["Space S_A<br/>root owned by host-a"]
    DB["host-b<br/>Read and Mint on S_A"]
    DC["host-c<br/>capability on S_A<br/>chained to the S_A root"]
    DA -->|Read and Mint| DB
    DB -->|mints a subset| DC
    DC -.->|interacts directly| DA
  end
```

### 6.6 Side-by-side comparison

```mermaid
flowchart TB
  subgraph SA["A or A+ - bearer authority - no encryption or an overlay"]
    SA1["App plus optional E2EE overlay"]
    SA2["Facade gates - Strict mode, forked docs gate, blob_auth"]
    SA3["iroh-docs patched plus iroh-gossip"]
    SA4["iroh-blobs 0.103 - pinned by docs"]
    SA5["iroh 1.x Endpoint"]
  end
  subgraph SB["B - ACL authority - native encryption"]
    SB1["App"]
    SB2["Own Space protocol with replicated ACL"]
    SB3["Cedar on every request"]
    SB4["iroh-blobs - ciphertext"]
    SB5["iroh 1.x Endpoint"]
  end
  subgraph SC["C2 - Meadowcap authority - Willow encryption guidance"]
    SC1["App plus own key release"]
    SC2["Own WGPS-like sync"]
    SC3["willow25 data model and Meadowcap"]
    SC4["iroh-blobs - ciphertext"]
    SC5["iroh 1.x Endpoint"]
  end
  subgraph SD["D - holder-bound capabilities - native encryption"]
    SD1["App plus owner-local mint policy"]
    SD2["kinhive-protocol<br/>capabilities, manifest, keys"]
    SD3["iroh-blobs - ciphertext"]
    SD4["iroh 1.x Endpoint"]
  end
  SA1 --> SA2
  SA2 --> SA3
  SA2 --> SA4
  SA3 --> SA4
  SA3 --> SA5
  SA4 --> SA5
  SB1 --> SB2
  SB2 --> SB3
  SB2 --> SB4
  SB2 --> SB5
  SB4 --> SB5
  SC1 --> SC2
  SC2 --> SC3
  SC2 --> SC4
  SC2 --> SC5
  SC4 --> SC5
  SD1 --> SD2
  SD2 --> SD3
  SD2 --> SD4
  SD3 --> SD4
```

### 6.7 Scoring against invariants and future plans

Scale: Yes / Partial / No (§ 1.5). C1 is omitted because it cannot run on iroh 1.x.

| Criterion                                                                          | A                                                                          | A+                                     | B                                                                        | C2                                                                   | D                                                                                                            |
| ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------ | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| **Disqualifier:** expresses Fetch-without-Read with third-party ciphertext storage | **No — disqualified**                                                      | Partial (bearer form only)             | Yes                                                                      | Yes                                                                  | **Yes**                                                                                                      |
| Inv1 — directional trust                                                           | Partial                                                                    | Partial                                | Yes                                                                      | Partial (holder delegation)                                          | **Yes**                                                                                                      |
| Inv2 — privacy first                                                               | No                                                                         | Partial                                | Partial                                                                  | Partial                                                              | **Yes**                                                                                                      |
| Inv3 — sync, invites, revocable write, events, entitlement lifecycle               | Partial                                                                    | Partial                                | Yes                                                                      | Partial                                                              | **Yes**                                                                                                      |
| **P1** — capabilities                                                              | No                                                                         | No                                     | **No**                                                                   | Yes                                                                  | **Yes**                                                                                                      |
| **P2** — storage pooling, opaque content                                           | No                                                                         | Partial                                | Partial                                                                  | Yes                                                                  | **Yes**                                                                                                      |
| **P3** — pull-only (Fetch without Read)                                            | No                                                                         | Partial                                | Yes                                                                      | Yes                                                                  | **Yes**                                                                                                      |
| Write revocation                                                                   | No                                                                         | Partial                                | Yes                                                                      | Partial (time-bounded)                                               | **Yes**                                                                                                      |
| Read revocation                                                                    | Partial (content only)                                                     | Partial                                | Yes                                                                      | Partial (non-renewal)                                                | **Yes** (immediate where the owner verifies, TTL elsewhere)                                                  |
| Availability while the owner is offline                                            | Partial                                                                    | Partial                                | Partial (stale ACL)                                                      | Yes                                                                  | **Yes**                                                                                                      |
| New joins while the owner is offline                                               | No                                                                         | No                                     | No                                                                       | Partial (via holder delegation)                                      | No by default (Inv1); Partial with opt-in Mint (key release still needs an owner device)                     |
| Delegated minting (review point 4)                                                 | No (only bearer forwarding)                                                | No (only bearer forwarding)            | Partial (an ACL delegation is still a replicated decision)               | Yes (native, open to every holder)                                   | **Yes** (opt-in Mint; attenuating and chain-revocable)                                                       |
| Existence privacy — scan resistance (review point 2)                               | Partial (T0/T1 only; a knock token could derive only from a bearer secret) | Partial (as A)                         | Partial (T0/T1; a T2 token needs a knock secret replicated with the ACL) | Partial (T0/T1; T2 tokens from capabilities that end only by expiry) | Partial today (T0); **Yes** once T2 is proven: tokens derive from live, holder-bound capabilities (§ 6.5.12) |
| What a third-party provider sees                                                   | Everything (plaintext)                                                     | Timestamps, sizes, hashes, author keys | Member list, sizes                                                       | Timestamps, lengths, path structure                                  | Sizes, counts, timing — each can be mitigated (§ 6.5.8)                                                      |
| Dependency surface                                                                 | iroh, docs (patched), gossip, blobs, Cedar                                 | Same, plus crypto                      | iroh, blobs, Cedar, crypto                                               | iroh, blobs, willow25, crypto                                        | iroh, blobs, crypto (Cedar until Phase 5)                                                                    |
| Who owns protocol correctness                                                      | Upstream docs, plus a Kinhive fork                                      | Upstream plus fork plus overlay        | Kinhive                                                               | Kinhive (sync) and willow25 (model)                               | Kinhive                                                                                                   |
| iroh-gossip                                                                        | Kept                                                                       | Kept                                   | Removed                                                                  | Removed                                                              | Removed                                                                                                      |
| Cedar                                                                              | Kept (`Join`)                                                              | Kept                                   | Expanded onto the request path                                           | Removed, or mint policy                                              | Reduced to an owner-local mint policy; deleted at Phase 5 by default (§ 6.10)                                |
| Delivery risk (listed, not scored — owner instruction)                             | Low                                                                        | Medium                                 | High                                                                     | Very high                                                            | High                                                                                                         |

Reading the table:

- Only C2 and D score Yes on all of P1–P3.
- Only D also scores Yes on all three invariants. For Inv1 this holds with Mint off, the default; with Mint on, it holds under the restated Invariant 1, which needs owner sign-off (§ 8, § 9.9).
- B is the strongest option for someone who rejects P1.
- The two rows added in R2 do not change the ranking. C2 matches D on delegated minting, and no candidate reaches Yes on existence privacy before T2 is proven (prototype 13).

### 6.8 Fate of iroh-gossip

| Candidate | Fate           | Detail                                                                                                                                                                                                    |
| --------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A / A+    | Kept           | Only because docs live sync requires it: `lib.rs:427-431` passes the gossip handle into `Docs::persistent(...).spawn`, and `lib.rs:484` registers `GOSSIP_ALPN`. It keeps tying gossip's version to docs. |
| B         | Removed        | Subscription and push on the Space ALPN.                                                                                                                                                                  |
| C1        | Not applicable | —                                                                                                                                                                                                         |
| C2        | Removed        | —                                                                                                                                                                                                         |
| D         | **Removed**    | The owner pushes signed heads over subscriptions, and providers relay them. Sequencing is owner-centric, so no broadcast swarm is needed.                                                                 |

A gossip swarm would also make subscribers visible to each other, which the privacy invariant does not want (inference from how gossip neighbourhoods work). No remaining use of gossip was identified.

### 6.9 Effect on Stories 96–99 and neighbouring stories

| Story                                               | A / A+                                                                                         | B                                                                   | C2                                                                   | D                                                                                                                                                                                                                                                  |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 96 Relay configuration                              | Unchanged                                                                                      | Unchanged                                                           | Unchanged                                                            | Unchanged in scope. Relay-only mode and per-Space endpoint keys become privacy levers (§ 6.5.8). Discovery publication and relay hostnames are also part of the existence-privacy surface (§ 6.5.12).                                              |
| 97 Groups as grant targets                          | Groups expand into PeerGrants (labels)                                                         | ACL groups (natural)                                                | One capability per member                                            | Mint target sets: the group is owner-local and each member gets its own capability. Its "permission vocabulary" question is answered by § 5.5.                                                                                                     |
| 98 Accessible content catalog                       | New ALPN or claim extension, still bearer-exposed                                              | ACL-filtered catalog                                                | Outside the model                                                    | The Discover right on the Space ALPN, which settles "protocol placement"                                                                                                                                                                           |
| 99 Availability after origin departure              | Providers hold plaintext (A) or bearer ciphertext (A+)                                         | Providers with replicated ACLs                                      | Willow replicas                                                      | Serve plus Store plus retention; the mirror set is the provider set                                                                                                                                                                                |
| 17 Backup Space                                     | Not expressible (A); bearer-only (A+)                                                          | ACL Fetch plus Store                                                | Read capability without a key                                        | {Fetch, Serve} plus Store, never Read                                                                                                                                                                                                              |
| 33 Granular trust scopes                            | Cedar templates                                                                                | Cedar on the request path (natural)                                 | None                                                                 | Typed mint-rule templates, generated from policy templates (the default). A Cedar mint policy only if Story 33's granular scopes demonstrably need a policy language (§ 6.10).                                                                     |
| 79 Write model                                      | W1 over docs, while the docs write path still exists                                           | W1                                                                  | Write capabilities bounded in time                                   | W1, owner-sequenced (§ 6.5.5). Re-sharing has two modes: isolated by default, delegated mint as an opt-in (§ 6.5.13).                                                                                                                              |
| 85 Live sync after restart                          | docs live-engine lifecycle remains                                                             | Gone                                                                | Own sync lifecycle                                                   | Gone: Kinhive owns the subscription lifecycle                                                                                                                                                                                                   |
| 86 Purge                                            | Deletion from replicas; plaintext copies may remain                                            | Deletion plus crypto-shred                                          | Crypto-shred, deletion through prefix pruning                        | Crypto-shred plus delete requests                                                                                                                                                                                                                  |
| 88 Revocation cascade                               | Grants removed, NamespaceId knowledge remains                                                  | ACL entries removed                                                 | Non-renewal                                                          | Capability ids revoked, deny list, epoch rotation                                                                                                                                                                                                  |
| 91 Opt-out of destructive ops                       | Per-peer reconciler policy                                                                     | Same                                                                | Prefix pruning makes destruction implicit (a risk)                   | Tombstones in the meaning layer; mirrors may keep old ciphertext under the retention policy. Delete stays a separate right, which gives the opt-out a clean hook (§ 6.5.5).                                                                        |
| Entitlement lifecycle (`specs/ticket-lifecycle.md`) | Unchanged: Cedar `Join` at claim, then a PeerGrant plus a NamespaceId inside the `SpaceInvite` | A claim adds an ACL entry; revocation removes it and must propagate | A claim results in a Meadowcap capability; revocation is non-renewal | A claim results in mint-on-claim. Ticket constraints (use count, expiry) become mint caveats, an entitlement maps to a capability id, and revocation is a deny-list entry plus epoch rotation (§ 6.5.6). The claim ALPN folds into the Space ALPN. |

### 6.10 Cedar — decision

**What Cedar does today (verified).**

- **One action.** `Kinhive::Action::"Join"`, for two principal types, Ticket and Entitlement (`domain/ticket_policy.rs:208`, `219`, `262`, `273`).
- **Generated policy text.** The text is generated from typed `TicketConstraints` (`ticket_policy.rs:24`):
  - `MaxUses` becomes `context.useCount < max`.
  - `ExpiresAfter` becomes `context.currentTimestamp < expiry` (`generate_permit_policy`, line 172).
  - Revocation adds a `forbid` (lines 215 and 269).
- **Evaluation context.** Two integers (`JoinContext`, lines 146-149).
- **Storage.** The text is stored on tickets and entitlements (`store/ticket_store.rs:154`, `store/entitlement_store.rs:11`). It is also stored in `TicketEvent::Issued` **next to the typed constraints** (`domain/ticket_reducer.rs:44-45`).
- **Where it is evaluated:**
  - at claim (`protocol/entitlement_claim.rs:232`);
  - at join (`handlers/join_pipeline.rs:104`, `174`);
  - in services (`services/share_service.rs:742`, `services/peer_service.rs:320`).

So today Cedar re-evaluates two numeric comparisons plus a revocation override. The typed constraints are the source of truth.

**Is Cedar still necessary? No (review point 1).** It re-encodes exactly two integer comparisons, and its policy text is generated from the typed constraints. That is a dual representation with no added expressiveness: the Cedar text says nothing the typed constraints did not already say.

**"Use Cedar more, hand-write less" has a hard boundary.** The wire verifier stays hand-written fixed-field subset checks, whatever the owner side uses:

- a policy decision is not a credential (the B row below);
- third-party providers must verify identically and cheaply, without a copy of any policy;
- the five checks of § 6.5.2 are the checker.

Cedar can therefore only ever live on the owner side, as the mint policy. More Cedar on the request path is candidate B, which fails P1 (§ 9.9).

**Options the brief asks about.**

| Option                                             | Verdict                                     | Reason                                                                                                                                                                                                                                                                                                               |
| -------------------------------------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep Cedar as the `Join` gate                      | Kept under A only                           | Under D, mint-on-claim replaces the gate.                                                                                                                                                                                                                                                                            |
| Cedar as the request-path engine (B's model)       | **Rejected**                                | A policy decision is not a credential. A third-party provider can only check it with a copy of the policy set, which brings three problems: replication lag becomes revocation lag; the provider learns the member list; and `forbid` only works where the policy lives. This fails P1, P2 and P3 for third parties. |
| A smaller policy engine                            | Rejected                                    | Same object-model problem, and nothing to gain at this policy size.                                                                                                                                                                                                                                                  |
| Compile-time code generation from policy templates | **Deferred; the default path for Story 33** | Story 33 templates compile to typed **mint rules**, not wire checks (option (a) below).                                                                                                                                                                                                                              |
| Hand-rolled checkers                               | **Adopted, as the capability verifier**     | The five verifier checks (§ 6.5.2) are the checker. Mint caveats replace `when` clauses, and the deny list plus epochs replace `forbid`.                                                                                                                                                                             |
| Capability mint plus verifier library              | **Adopted**                                 | Capabilities become the object model (P1).                                                                                                                                                                                                                                                                           |
| Reduce Cedar to an owner-local mint policy         | **Adopted for Phases 2–5**                  | Cedar may answer "may this owner device mint this capability for this claimer now?" locally. It is never on the wire. After Phase 5 it survives only under option (b) below.                                                                                                                                         |

**Cedar as the decision engine, or capabilities as the object model? Capabilities.** Capabilities carry the rights. Local checks enforce them at every edge: the verifier, the deny list, the epoch. Cedar, if kept at all, sits only on the minting side. The reasons:

1. P1 asks for capabilities by name.
2. A provider must be able to authorise while the owner is offline (P2, P3). It can verify a signed chain; it cannot evaluate a policy it does not have.
3. One-way trust: verifying a capability needs no trust in a replicated policy.
4. Today's Cedar use already re-evaluates typed constraints, so reducing it loses no expressiveness.

**The two options at Phase 5.**

- **(a) Delete Cedar entirely — the default.** Mint rules are typed structs. Story 33 "policy templates" compile to mint rules through code generation (the deferred row above).
- **(b) Keep Cedar strictly as the owner-local mint policy** — only if Story 33's granular scopes demonstrably need a policy language.

**Decision rule at Phase 5.** Keeping Cedar requires the justification in (b); without it, Cedar is deleted. Whichever option is chosen, Phase 2 collapses the dual representation: the typed constraints become the single source of truth, and new `Issued` events stop carrying generated Cedar text (as § 6.5.6 already implies). Replay stays possible because reducers can derive everything from the typed constraints, and `cedar_policy` becomes a historical field (`ticket_reducer.rs:44-45`). A replay test must confirm this before removal (§ 7.5).

**Something else?** biscuit-auth, with Datalog inside the token, would replace both Cedar and the verifier. It is bearer by default and its chains are visible to every verifier, so it remains a fallback, used only if falsification trigger 6 fires (§ 6.14). No other policy engine is worth its build weight at this policy size.

```mermaid
flowchart LR
  subgraph TODAY["Today - Cedar on the join path"]
    TC1["Typed ticket constraints<br/>MaxUses and ExpiresAfter"]
    TC2["Generated Cedar text<br/>permit or forbid Join"]
    TC3["Cedar evaluation<br/>at claim and at join"]
    TC4["PeerGrant plus NamespaceId"]
  end
  subgraph UNDERD["Under D - Cedar off the wire"]
    DC1["Typed ticket constraints<br/>become mint caveats"]
    DC2["Owner-local mint policy<br/>typed rules, Cedar only if justified"]
    DC3["Capability minted to the claimer"]
    DC4["Verifier on every peer<br/>no policy engine and no policy copy"]
  end
  TC1 --> TC2
  TC2 --> TC3
  TC3 --> TC4
  DC1 --> DC2
  DC2 --> DC3
  DC3 --> DC4
```

### 6.11 What the iroh upgrade unlocked — and what it did not

| Unlocked by iroh 1.x                                                                                           | Evidence                                                           | Used by D for                                                                                         |
| -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| `EndpointHooks::after_handshake` with accept or reject before any ALPN handler runs                            | `auth.rs:31`, `auth.rs:198-251`                                    | A coarse pre-filter of NodeIds holding a live capability                                              |
| Closing a peer's live connections, by tracking a `WeakConnectionHandle` per peer                               | `auth.rs:60`, `auth.rs:127-145` (close code 403, "access revoked") | Immediate cut-off on revocation, wherever the owner or a provider verifies                            |
| A stable 1.x API                                                                                               | `Cargo.toml` `iroh = "1.4.1"`                                      | An own protocol crate written against 1.x lasts. It does not have to follow 0.x releases in lockstep. |
| 1.4.0: better local-only networking, rustls advisory fixes, relay fixes. Stream affinity is announced as next. | iroh 1.4.0 blog (Appendix A)                                       | Private and LAN deployments; Story 96                                                                 |

What the upgrade did **not** unlock:

- iroh-docs still has no per-peer or per-namespace authorization (F2). The hook works per node, not per Space.
- No released iroh-docs contains the F1 or F3 fixes. 0.101.0 (2026-06-15) is the latest release, and the fixes were merged on 2026-08-19.
- The lockstep pins remain: docs pins iroh-blobs 0.103 and iroh-gossip 0.101, so iroh-blobs 0.104.0 cannot be adopted (pain 3).

**Do newer iroh-based libraries do the job better?** None that exists today, on iroh 1.x, replaces docs with a capability-native, end-to-end-encrypted, pull-only model.

| Library            | What it offers                                                                                    | Verdict                           |
| ------------------ | ------------------------------------------------------------------------------------------------- | --------------------------------- |
| iroh-willow 0.0.1  | The right model (Willow, Meadowcap, confidential sync), but pinned to iroh 0.34 and stale (§ 6.4) | Watch (trigger 5)                 |
| willow25 0.7.9     | Data model and Meadowcap, but no sync                                                             | Prototype for shape compatibility |
| iroh-rings 0.8.2   | An ACL gate                                                                                       | Pattern only (P-CAP-09)           |
| kith               | Alpha; automerge                                                                                  | Prior art                         |
| lait 0.4.8         | Not evaluated in depth                                                                            | § 7.7                             |
| p2panda-auth 0.7.1 | Not evaluated in depth                                                                            | § 7.7                             |
| iroh-http          | Not found on crates.io                                                                            | —                                 |
| irpc 0.17.0        | Framing                                                                                           | Prototype (§ 7.4)                 |
| biscuit-auth 6.0.0 | Capability format                                                                                 | Fallback (trigger 6)              |
| ucan 0.7.0-alpha.1 | —                                                                                                 | Stale; rejected                   |

The iroh team's own positioning backs building a dedicated protocol rather than extending docs:

- "We want to focus on making iroh composable with other technologies";
- "No teams use blobs, gossip, and docs in the same way" ("Smaller is better").

### 6.12 Recommendation

**Adopt Candidate D — the capability-native Space Protocol.**

1. **Build `kinhive-protocol`.** It is an own crate on iroh 1.x that replaces iroh-docs and iroh-gossip, with three parts:
   - owner-sequenced, signed, encrypted Space manifests, with subscriptions on one Space ALPN;
   - capabilities that the owner mints, each bound to one holder and attenuable. The rights are Discover, Fetch, Serve, Read, Write and Delete, plus an opt-in Mint right for delegated minting. Providers mint Store contracts to the owner;
   - E2EE where Read means key release, epochs handle revocation, and crypto-shredding handles purge.
2. **Keep iroh-blobs** as the ciphertext transport and store, authorised per (Space, hash) from the session's capability.
3. **Remove iroh-gossip.**
4. **Reduce Cedar** to an owner-local mint policy now, and delete it at Phase 5 by default. It survives only if Story 33's granular scopes demonstrably need a policy language (§ 6.10).
5. **Do Phase 0 first**, whatever the owner decides about D (§ 6.13).

**Why, grounded in the invariants.**

- **Invariant 1 — one-way trust.**
  - Authority starts only at owner keys and is only ever attenuated. Holders cannot mint unless the owner grants the opt-in Mint right, which never amplifies and stays revocable by chain (P-CAP-04, P-CAP-13). Once Mint is used, this rests on the restated Invariant 1, which awaits owner sign-off (§ 8).
  - A provider grants only its own disk (Store), so authority flows one way in both directions.
  - Revocation needs no cooperation from the revoked peer.
- **Invariant 2 — privacy first.**
  - Every non-Read role handles only ciphertext.
  - The metadata that remains is listed and can be bought down item by item (§ 6.5.8).
  - Nothing is visible across Spaces.
- **Invariant 3 — functions preserved.** Sync, invites, revocable writes (W1), event sourcing and the entitlement lifecycle are preserved (§ 5.6, § 6.9).
- **Future plans.** P1, P2 and P3 are native. D is the only candidate scoring Yes on every invariant and every plan (§ 6.7).
- **The owner's complaint is addressed at the root.** Pains 1–5, 7–9 and 11 disappear by construction rather than through more adapters, pain 6 mostly, and pain 10 in Phase 1 (§ 4.6, § 6.5.11). Authority-relevant dependencies drop from five (iroh, iroh-blobs, iroh-docs, iroh-gossip, cedar-policy) to two (iroh, iroh-blobs), plus audited cryptography crates.

**Why not the others.**

| Candidate | Reason                                                                                                                                                                                                                                                                                                                                                                                      |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A         | Disqualified: it cannot express Fetch-without-Read, and its authority is a bearer token.                                                                                                                                                                                                                                                                                                    |
| A+        | Bearer authority fails P1 and Invariant 1, and it keeps the lockstep coupling.                                                                                                                                                                                                                                                                                                              |
| B         | Fails P1. An ACL is a decision, not a credential, so providers need the replicated ACL and learn the member list.                                                                                                                                                                                                                                                                           |
| C2        | Meets P1–P3. Since R2, D matches its delegation through the opt-in Mint right, but Meadowcap delegation is open to every holder and ends only by expiry, which conflicts with Invariant 1's granting-side revocation. It also has no sync on iroh 1.x, and timestamps and path structure stay visible to providers. D stays Willow-compatible, so C2 can be revisited when trigger 5 fires. |

**What D costs (accepted).**

- Kinhive owns a sync protocol and a cryptographic composition.
- The owner must be online for joins and writes by default. Opt-in Mint delegates and an HA cluster narrow this (§ 6.5.7).
- Losing the owner's keys loses E2EE data.
- Every Space must be re-identified.
- An isolated re-share costs re-encryption and storage, and the re-sharer must stay online as a gateway. Delegated mint avoids both where revealing the origin is acceptable (§ 6.5.13, prototype 14).
- Existence privacy beyond T0 depends on prototype 13 and on upstream work. The allowlist and relay-only mode hold meanwhile (§ 6.5.12, § 6.15).

These are accepted because the alternatives fail the stated constraints, not the budget. The brief rules out "cheaper to keep" as an argument, and every cost has a mitigation and a falsification trigger.

**After the owner review (R2).** The review did not change the candidate choice: D stands. It absorbs review points 3–5 and 8 as scoped extensions of the same design:

- two re-share modes: isolated re-share by default, delegated mint as an opt-in (§ 6.5.13);
- the opt-in Mint right, with chain revocation (§ 5.5, § 6.5.2, P-CAP-13);
- Delete kept separate from Write, plus an optional create-only caveat (§ 6.5.5);
- staged multi-writer: disjoint-scope union now, a CRDT mode only behind trigger 3 (§ 6.5.5).

Point 1 sharpens the Cedar decision (deletion by default, § 6.10). Point 2 adds the existence-privacy tiers (§ 6.5.12). Points 6 and 7 shape how the crate is built and how the project engages upstream (§ 6.5.1, § 6.15). The one open item is the Invariant 1 rewording that the Mint right needs (§ 8, § 9.9).

### 6.13 Migration sketch

| Phase                               | Goal                                                   | Key changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Exit criteria                                                                                                               | SPDD                       |
| ----------------------------------- | ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| **0 — Contain (now)**               | Close live exposures                                   | Patch iroh-docs to main `8cfeacb` via `[patch.crates-io]` (F1, F3). Add P0 tests: a cross-namespace range query must not leak, and a revoked or unknown peer in the default mode must not sync (expected to fail today). Make `Strict` the default, or gate the docs ALPN by grants (F2). Fix stale documentation (§ 4.7) and record the design-principles gap (§ 7.6).                                                                                                                                                                                                                                                       | P0 tests green                                                                                                              | Lightweight                |
| **1 — Boundary**                    | One crate owns the iroh surface; parity harness exists | Create `kinhive-protocol` as a workspace member. The domain stops importing `iroh_docs` (pain 10), and the Space id becomes a protocol type that wraps the NamespaceId at first. This meets the "library consumer" condition of the crate-splitting analysis (§ 2.2). The crate is designed as a reusable library from day one — generic core, app policy outside, neutral naming, versioned wire formats, a standalone spec — but it is not published before a second real consumer exists (§ 6.5.1). Also implement the Story 70 three-peer harness: the story is Defined but not built, and Phases 2–5 are gated on it. | No `iroh_docs` import outside the crate; the Story 70 harness is green on the current stack (the baseline); all tests green | Full                       |
| **2 — Capabilities in shadow mode** | Prove the verifier against today's gates               | Capability format and verifier. The format carries parent ids and chains from the start, so the opt-in Mint right and chain revocation need no later format change (P-CAP-04, P-CAP-13). Mint-on-claim at the entitlement-claim ALPN. The blob path is checked by both gates, the grant check and the capability check, and disagreements are logged. Cedar is reduced to the mint policy, and the typed constraints become the single source of truth (§ 6.10). New events: `CapabilityMinted`, `CapabilityRenewed`, `CapabilityRevoked`.                                                                                    | Zero disagreements across the Story 70 harness; capability fuzzing green                                                    | Full                       |
| **3 — E2EE manifest**               | v2 Spaces behind a flag                                | Manifest protocol, epoch keys, key release, Space ALPN subscriptions. v1 Spaces stay on docs.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Story 70 parity on v2 Spaces; per-role wire leak tests pass; latency within the 3 s baseline, otherwise trigger 1           | Full                       |
| **4 — Writes**                      | Revocable writes                                       | W1 owner-sequenced writes. Retire `ShareMode::Write`. Every Space whose namespace secret was ever exported gets a new identity.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Write-revocation tests; Story 79 closed                                                                                     | Full                       |
| **5 — Remove**                      | Shrink the stack                                       | Remove iroh-docs, iroh-gossip, the `space_authors` table and `trust-announce`. Move to iroh-blobs 0.104 or later. Make the Cedar decision: deletion by default, keeping it only under the justification in § 6.10. Migrate v1 Spaces, or archive them read-only.                                                                                                                                                                                                                                                                                                                                                              | Dependency tree free of docs and gossip; replay test green                                                                  | Full                       |
| **6 — Pooling and backup**          | P2 and P3 in the product                               | Backup peers (Story 17), Store contracts, quotas, possession audits. Stories 98, 99, 86 and 91 on the new primitives.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | The acceptance criteria of those stories                                                                                    | Full, one canvas per story |

```mermaid
flowchart TB
  P0["Phase 0 - Contain<br/>patch docs, P0 tests, Strict default"]
  P1["Phase 1 - Boundary<br/>protocol crate and Story 70 harness"]
  P2["Phase 2 - Capabilities in shadow mode<br/>mint-on-claim, dual-gated blobs, Cedar reduced"]
  G2["Gate - shadow checks agree with the current gates"]
  P3["Phase 3 - E2EE manifest for v2 Spaces<br/>behind a flag"]
  G3["Gate - Story 70 parity and per-role leak tests pass"]
  P4["Phase 4 - Owner-sequenced writes<br/>retire namespace-secret export"]
  P5["Phase 5 - Remove docs, gossip and space_authors<br/>iroh-blobs 0.104 or later"]
  P6["Phase 6 - Pooling and backup<br/>Store contracts, quotas, audits"]
  STOP["Stop and re-evaluate<br/>falsification triggers"]
  P0 --> P1
  P1 --> P2
  P2 --> G2
  G2 -->|pass| P3
  G2 -->|fail| STOP
  P3 --> G3
  G3 -->|pass| P4
  G3 -->|fail| STOP
  P4 --> P5
  P5 --> P6
```

Phases 0 and 1 are worth doing even if D is later rejected:

- Phase 0 closes live exposures.
- Phase 1 is the boundary that every candidate needs (pain 10).

The irreversible step is Phase 4, the re-identification of Spaces. By then the shadow gate and the parity gate have already tested the design.

### 6.14 How we would know this is wrong (falsification)

Any trigger stops the migration at the next gate and reopens this analysis.

| #   | Trigger                                                                                                                | Measured where       | Consequence                                                                                                                                                                                                                          |
| --- | ---------------------------------------------------------------------------------------------------------------------- | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | End-to-end latency or convergence on the Story 70 harness is worse than the 3 s baseline after reasonable optimisation | Phase 3 gate         | Rework the manifest exchange: paged or range-based reconciliation, as in Willow-style sync (C2). If the slowdown is structural, re-score C2.                                                                                         |
| 2   | Capability or key overhead on the blob path exceeds a threshold **fixed before prototyping**                           | Prototype (§ 7.4)    | Cache verification per session. If that is not enough, coarsen the granularity.                                                                                                                                                      |
| 3   | Offline multi-writer (several writers while the owner is away) becomes a product requirement                           | Owner decision (A12) | W1 stays the default for the file tree. Take step 2 of the staged path (§ 6.5.5): a CRDT mode of capability-signed operations (kith-style), merged by readers for designated subspaces, with its stated costs. Re-score C2 and kith. |
| 4   | Upstream iroh-docs ships per-peer authorization **and** encryption **and** a release                                   | Watch upstream       | Re-score A+.                                                                                                                                                                                                                         |
| 5   | willow25 or iroh-willow ships sync on iroh 1.x **and** Confidential Sync reaches Final                                 | Watch upstream       | Re-score C2. D's Willow-compatible shapes keep the move to a format migration.                                                                                                                                                       |
| 6   | External security review rejects the own capability format                                                             | Phase 2              | Switch the format to biscuit-auth, adding holder binding through a TLS-peer check.                                                                                                                                                   |
| 7   | Epoch rotation (re-wrapping or re-encryption) is prohibitively expensive at measured sizes                             | Prototype (§ 7.4)    | Revisit lazy re-encryption and the K1 versus K2 choice (A7). Revocation may become forward-only.                                                                                                                                     |
| 8   | The owner decides holders may delegate onward (A1 answered "yes")                                                      | Owner decision       | **Fired and handled in R2.** A1 is resolved as an opt-in Mint right, so D now matches Meadowcap-style delegation and C2's delegation advantage is gone. Re-scored in § 6.7: the choice is unchanged (§ 9.4).                         |

### 6.15 Upstream contribution strategy

Review point 6 asks whether Kinhive should contribute to Willow, Meadowcap, UCAN or Automerge, or to iroh. Ranked by value to Kinhive and by how tractable the contribution is:

| Target                    | Value   | Strategy                      | Shape of the contribution                                   |
| ------------------------- | ------- | ----------------------------- | ----------------------------------------------------------- |
| iroh (and its QUIC stack) | Highest | Contribute                    | Pull requests and issues against code Kinhive runs on    |
| Willow / Meadowcap        | Medium  | Engage at the spec level only | Requirements and use cases, not sync code                   |
| UCAN                      | Low     | Skip                          | None; revisit only if an active Rust implementation returns |
| Automerge                 | Low now | Neither adopt nor contribute  | Relevant only to the CRDT mode behind trigger 3             |

**iroh — highest value, tractable, PR-shaped.**

1. **Existence privacy (§ 6.5.12).** Help drive quinn-rs/quinn#2644 to merge, and ask iroh to surface the ClientHello bytes in the incoming filter. iroh 1.4.1 already offers best-effort ALPN extraction through `Incoming::decrypt()`. The ask is to make it robust (a ClientHello that spans several packets; the full handshake bytes, not only the ALPN list) and to let clients choose the DCID of their first Initial, which T1 needs.
2. **iroh-docs.** A release that contains the F1 and F3 fixes, because Phases 0–5 currently depend on the git patch (§ 6.13), plus a per-peer, per-namespace authorization hook. This also moves trigger 4 closer (§ 6.14).
3. **Lift iroh-docs' iroh-blobs pin**, so that it can move to iroh-blobs 0.104 (lockstep pain 3, § 4.6).

Items 2 and 3 pay off while docs is still in the tree; D removes it at Phase 5.

**Willow and Meadowcap — spec-level engagement.**

- **The model matches.** Mint is close to Meadowcap delegation, path scopes are close to areas, and untrusted replicas that hold ciphertext are an explicit Willow use case.
- **The gaps remain.** There is no usable sync on iroh 1.x, Confidential Sync is a Proposal, and revocation is time-bounded non-renewal (§ 6.4).
- **Strategy.** Push requirements into the specs: confidential sync, deny-list and chain revocation, and control over chain visibility for re-shares (§ 6.5.13). Keep D's shapes Willow-compatible (§ 6.4), so trigger 5 stays a cheap migration.
- **Do not volunteer to build and maintain WGPS sync upstream** unless the project decides to bet on Willow. That is C2's largest risk under another name.

**UCAN — skip.** The Rust implementations are stale (`ucan` 0.7.0-alpha.1 from 2023; `rs-ucan` is not on crates.io; § 6.5.2), and the spec is DID-centric. Revisit only if an active Rust implementation returns.

**Automerge — not now.** It matters only to the CRDT mode behind trigger 3 (§ 6.5.5), and kith already shows the pattern. No adoption and no contribution now.

**The vehicle.** The generalized crate (§ 6.5.1, review point 7) carries all of the above. Its standalone spec is what Kinhive brings to spec discussions, and its trait boundaries are where upstream improvements land.

---

## 7. Risk & Gap Analysis

### 7.1 Requirement ambiguities (owner decisions needed)

| #   | Ambiguity                                                                                                                                                                                                                                                                                | Why it matters                                                                                                                                      | Default assumed in this analysis                                                                                                                                                                                                                                                            |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A1  | **Holder delegation — resolved in R2.** P1 calls capabilities "attenuable (delegate a strict subset)" and forbids minting "beyond its own attenuation". Read literally, a holder could delegate a strict subset to a third party, and the owner asked for exactly that (review point 4). | Read literally, it is peer-to-peer propagation of authority, which Invariant 1 forbids ("Permissions must NEVER propagate peer-to-peer").           | **Yes, opt-in per grant.** A holder mints onward only with the Mint right, which is off by default, never amplifies (P-CAP-03, P-CAP-04) and is revocable by chain (P-CAP-13). Trigger 8 fired and was handled (§ 6.14). Only the Invariant 1 rewording awaits owner sign-off (§ 8, § 9.4). |
| A2  | Does Read imply Serve?                                                                                                                                                                                                                                                                   | A reader that re-serves ciphertext improves availability but shows up as a provider, and its NodeId becomes visible to requesters.                  | **No.** Serve is minted separately.                                                                                                                                                                                                                                                         |
| A3  | Delete versus Purge.                                                                                                                                                                                                                                                                     | Is deletion a tombstone (history kept, mirrors may keep old ciphertext) or a purge (crypto-shredding)? This affects Stories 86 and 91.              | Delete is a path-scoped tombstone, granted together with Write by default but separable (§ 6.5.5). Purge is owner-only: epoch rotation, key destruction and delete requests to providers (§ 6.5.6).                                                                                         |
| A4  | Multi-device owner and sequencer handover.                                                                                                                                                                                                                                               | Owner-sequenced writes need exactly one sequencer per Space at a time.                                                                              | One sequencer device per Space, handed over by a root-certified lease. The design is open; it goes into the Phase 4 canvas.                                                                                                                                                                 |
| A5  | Reciprocity in storage pooling (P2). Does contributing disk earn disk?                                                                                                                                                                                                                   | Product economics, and the terms of Store contracts.                                                                                                | Out of scope. A Store contract is a one-sided grant from the provider.                                                                                                                                                                                                                      |
| A6  | Privacy of the capability chain.                                                                                                                                                                                                                                                         | Verifiers see holder ids and the issuing device in the chain (§ 6.5.8).                                                                             | Accepted. Only the verifier that a holder contacts sees that holder's chain.                                                                                                                                                                                                                |
| A7  | K1 versus K2 key release (§ 6.5.4).                                                                                                                                                                                                                                                      | K2 lets readers catch up on epochs while the owner is offline, but it puts envelope metadata on providers and adds rotation cost.                   | **K1** by default; K2 as a per-Space option.                                                                                                                                                                                                                                                |
| A8  | Write without Read (a "drop box").                                                                                                                                                                                                                                                       | A writer who cannot read the Space seals operations to the owner (§ 5.5, § 6.5.5).                                                                  | Write capabilities are minted together with Read. The drop-box variant needs the owner to opt in, and the create-only caveat is what protects existing paths in it (§ 6.5.5).                                                                                                               |
| A9  | **Re-share write-through.** Does a re-share recipient's write propagate upstream to the origin Space?                                                                                                                                                                                    | In an isolated re-share, C writes into `S_B`. Forwarding those writes to `S_A` would let B's re-share terms reach A's data.                         | **Only when the re-sharer holds Write on the origin Space** ("upward-when-B-write", § 6.5.13). A then sees the writes as B's. Otherwise C's writes stay in `S_B`.                                                                                                                           |
| A10 | **Live updates through re-shares.** Must an isolated re-share forward the origin's later changes?                                                                                                                                                                                        | Forwarding needs a gateway that is online; without it, a re-share silently drifts from its origin.                                                  | **Yes.** The re-sharer acts as a gateway and re-publishes the origin's changes into its own Space, so it must be online for them to propagate (§ 6.5.13).                                                                                                                                   |
| A11 | **Mint chain depth.** How many times may Mint be passed on?                                                                                                                                                                                                                              | Deeper chains make delegation more flexible, but every verifier then walks longer chains and checks more ancestors against the deny list (§ 6.5.2). | **Unbounded**, with monotone attenuation at every link (P-CAP-03), and revocable by chain (P-CAP-13).                                                                                                                                                                                       |
| A12 | **Offline multi-writer.** Is multi-writer CRDT merge ("would be awesome", review point 8) a product requirement now?                                                                                                                                                                     | A CRDT distributes conflict authority, keeps a revoked writer's merged operations and makes purge hard (§ 6.5.5).                                   | **No.** W1 stays the default, with disjoint-scope multi-writer now. If the answer is yes, trigger 3 fires and C2 and kith are re-scored.                                                                                                                                                    |
| A13 | **Existence-privacy target and first contact.** Which tier of § 6.5.12 is the target, and how does a new invitee get past it before it holds any capability?                                                                                                                             | Higher tiers depend on upstream work and add operating cost. First contact is the one moment a capability-derived knock token cannot exist yet.     | **T0 now; T1 opt-in where the client can set its first DCID; T2 once prototype 13 proves the best-effort ALPN gate; T3 opt-in.** The invite carries a first-contact token or an allowlist entry.                                                                                            |

Implicit assumptions in the brief, checked:

- `max_sync_rounds` and `SyncStuckDetector` do not exist in the repository (§ 4.4).
- `cedar-policy = "4.9"` is the manifest requirement. The resolved version is 4.14.0 (§ 3).
- Story 99 is still Draft (§ 1.3).
- The brief implies that iroh-docs authorization is per namespace. In fact the docs accept path admits any authenticated peer for any namespace in the local sync set (F2).

### 7.2 Edge cases

| #   | Scenario                                                                | What happens                                                                                                                                                                           | Notes                                                                                                                    |
| --- | ----------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| 1   | The owner's root key is compromised                                     | There is no in-band recovery. The owner creates a new Space with a new root and re-invites.                                                                                            | Device keys are certified by the root (§ 6.5.2), so the root can stay offline most of the time.                          |
| 2   | A revoked reader keeps the plaintext and epoch keys it already received | Revocation protects future content only. Content readable under old epochs stays readable to that peer.                                                                                | No E2EE design avoids this, A through D alike. It must be stated in `specs/authorization.md` and in the UI.              |
| 3   | A provider refuses to purge                                             | Crypto-shredding makes the bytes unreadable once keys are destroyed, but the bytes may persist.                                                                                        | Store contract terms and possession audits make non-compliance visible.                                                  |
| 4   | Zero-byte files                                                         | Recorded as manifest entries without a blob.                                                                                                                                           | Pain 9 is gone.                                                                                                          |
| 5   | Large files and range requests                                          | Chunked AEAD must keep BLAKE3-verified ranges over the ciphertext.                                                                                                                     | The chunk size is fixed per Space (§ 7.4).                                                                               |
| 6   | Renames                                                                 | The path changes and points to the same content key and ciphertext, with no re-upload.                                                                                                 | Depends on the deduplication choice (§ 7.4).                                                                             |
| 7   | Concurrent writes on a stale base                                       | The sequencer rejects or rebases; conflicts are decided when sequencing and reported to the writer.                                                                                    | § 6.5.5                                                                                                                  |
| 8   | Epoch rotation while operations are in flight                           | A grace window accepts operations sealed under the previous epoch for a bounded time.                                                                                                  | The window bounds what a just-revoked writer can still submit.                                                           |
| 9   | Clock skew against capability expiry                                    | Verifiers allow a bounded skew. The manifest is ordered by the owner's sequence numbers, not by wall clocks.                                                                           | —                                                                                                                        |
| 10  | A provider withholds new heads and serves a stale manifest              | Heads are signed and numbered, so subscribers detect gaps by comparing providers or asking the owner.                                                                                  | Freshness is bounded by how often the owner is online.                                                                   |
| 11  | The owner is offline longer than capability lifetimes                   | Holders cannot renew (K1), and access lapses.                                                                                                                                          | This is the trade-off between availability and revocation. Lifetimes should be set per role, longer for Fetch and Serve. |
| 12  | Existing Spaces are re-identified in Phase 4                            | Invites and entitlements are re-issued, and the event history keeps the old ids.                                                                                                       | The migration events need their own canvas section.                                                                      |
| 13  | One NodeId holds roles in several Spaces                                | Capabilities are scoped per Space, but the NodeId links the roles together.                                                                                                            | Optional per-Space endpoint keys (§ 6.5.8).                                                                              |
| 14  | A writer overwrites or empties files inside its path scope              | Accepted: within its scope, Write is destructive by nature (review point 5). The owner-sequenced history keeps earlier versions and their content keys unless purged.                  | Narrow path scopes; the create-only caveat for drop boxes (§ 6.5.5).                                                     |
| 15  | A create-only writer submits an operation on an existing path           | The owner rejects it at sequencing, where the decrypted paths are checked, and reports it to the writer.                                                                               | Only the sequencer can enforce create-only, because only it sees the decrypted paths and the current manifest (§ 6.5.5). |
| 16  | The re-sharer of an isolated re-share goes offline                      | C keeps what `S_B` already holds, from `S_B`'s providers. A's later changes reach `S_B` only when B is back (A10).                                                                     | Delegated mint avoids the gateway, but reveals the origin (§ 6.5.13).                                                    |
| 17  | A Mint holder is revoked, or its key is compromised                     | Denying its Mint capability id denies every descendant at every verifier that checks ancestors (P-CAP-13). Read holders among the descendants lose future epochs at the next rotation. | Descendants that should survive must be re-minted by another issuer.                                                     |
| 18  | A peer on the T0 allowlist changes its address                          | Its packets are silently dropped until the allowlist is updated; to that peer the node looks offline.                                                                                  | T2's capability-derived tokens remove the address dependency (§ 6.5.12).                                                 |

### 7.3 Technical risks

| Risk                                                                                                                     | Impact                                              | Mitigation                                                                                                                                                      |
| ------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Mistakes in composing the cryptography: AEAD chunking, key wrapping, signature domain separation                         | Loss of confidentiality                             | Audited crates only, explicit domain separation, test vectors, external review before the Phase 3 gate                                                          |
| The owner loses their keys                                                                                               | E2EE data is lost for good                          | A recovery kit and a multi-device root (A4); prototype the UX (§ 7.4)                                                                                           |
| Bugs in the own sync protocol: lost updates, divergence                                                                  | Data loss                                           | Single-writer sequencing; property tests; the Story 70 harness; shadow mode (Phase 2)                                                                           |
| More metadata remains visible than expected                                                                              | Invariant 2 only partly met                         | Leak tests per role (§ 7.5); padding and batching options (§ 6.5.8)                                                                                             |
| Storage overhead from padding and from no deduplication across Spaces                                                    | Disk cost                                           | Measure (§ 7.4); make padding a per-Space option                                                                                                                |
| The sequencer (owner) is unavailable                                                                                     | Joins and writes stop while the owner is offline    | Accepted by design; multi-device owner (A4); opt-in Mint delegates narrow the gap for joins (§ 6.5.7)                                                           |
| Event-store migration: new events, Cedar fields becoming historical                                                      | Replay fails                                        | Replay tests on archived event logs before every removal (§ 7.5)                                                                                                |
| Upstream `EventMask` semantics in iroh-blobs change again (the 0.103.1 fix)                                              | The blob gate is bypassed                           | Keep `tests/blob_auth_security.rs` as a canary; exposure is limited to ciphertext                                                                               |
| Running two stacks side by side in Phases 2–4                                                                            | Bugs at the boundary                                | Per-Space version flags; time-box the overlap; remove in Phase 5                                                                                                |
| P2 scope creep (economics, reciprocity)                                                                                  | Delay                                               | Keep A5 out of scope                                                                                                                                            |
| Build weight: another crate plus cryptography, in small-RAM containers                                                   | Out-of-memory builds                                | The root `Cargo.toml:7-19` already trims debug info for this reason; the crate split helps incremental builds                                                   |
| Willow maturity (for watching C)                                                                                         | C cannot be re-scored                               | Trigger 5; keep data shapes compatible (§ 6.4)                                                                                                                  |
| Existence-privacy tiers stall on the upstream surface (quinn-rs/quinn#2644, iroh's incoming filter, client DCID control) | The node stays scannable beyond what T0 and T1 hide | OS-level knock (T1), the T0 allowlist and relay-only mode. iroh 1.4.1's best-effort ALPN inspection lowers the likelihood (§ 6.5.12); upstream asks (§ 6.15)    |
| Mint over-delegation, or a compromised Mint holder                                                                       | Authority spreads further than the owner intended   | Mint off by default; finite validity; attenuation only (P-CAP-03); chain revocation (P-CAP-13); mint records and chain audit keep every delegation attributable |

### 7.4 Prototype and measure before the decision is final

| #   | Prototype or measurement                                                                                                                                                                                                                                                                      | Decides                                                      |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| 1   | P0 exposure tests at runtime: a cross-namespace range query (F1), and a revoked peer reconnecting in `Open` mode (F2)                                                                                                                                                                         | Confirms what was established from code and upstream PR text |
| 2   | Manifest diff and convergence at 10,000 and 100,000 files: bytes, CPU, latency                                                                                                                                                                                                                | Manifest paging design; trigger 1                            |
| 3   | End-to-end latency of a change against the 3 s baseline                                                                                                                                                                                                                                       | Trigger 1                                                    |
| 4   | Capability verification cost and token size per request, with trigger 2's threshold fixed **first**                                                                                                                                                                                           | Format; trigger 2                                            |
| 5   | Chunked AEAD throughput and verified ciphertext ranges                                                                                                                                                                                                                                        | Chunk size                                                   |
| 6   | Deduplication: convergent (content-derived) keys versus random per-file keys, including the effect on renames and on equality leaks                                                                                                                                                           | Key derivation                                               |
| 7   | Epoch rotation cost: re-wrapping versus re-encryption at realistic sizes                                                                                                                                                                                                                      | A7; trigger 7                                                |
| 8   | Possession audits: cost and false-positive rate of random range challenges                                                                                                                                                                                                                    | Store contract terms                                         |
| 9   | Key-loss UX: recovery kit, multi-device root                                                                                                                                                                                                                                                  | A4                                                           |
| 10  | willow25 fit: do D's shapes map onto Willow'25 entries, and are its Ed25519 keys compatible with iroh NodeIds?                                                                                                                                                                                | Trigger 5 readiness                                          |
| 11  | irpc versus hand-rolled postcard framing for the Space ALPN                                                                                                                                                                                                                                   | Framing                                                      |
| 12  | What a relay operator learns per role (Story 96)                                                                                                                                                                                                                                              | Relay-only mode                                              |
| 13  | Existence privacy: measure T0 and T1, and the best-effort T2 ALPN gate of iroh 1.4.1. Fingerprint the node before and after with QUIC scan tooling (quicmap, QScanner, JA4Scan-QUIC), confirm zero response packets to unauthorised probes, and test a ClientHello that spans several packets | A13; T2 readiness; the existence-privacy risk (§ 7.3)        |
| 14  | Isolated re-share: re-encryption throughput, and storage amplification compared with reusing ciphertext                                                                                                                                                                                       | The cost of the default re-share mode (§ 6.5.13); A10        |

### 7.5 Changes to the testing strategy

- **Property tests** (proptest) for manifest convergence and sequencing under reordering, duplication and loss.
- **Capability fuzzing:**
  - malformed chains, a wrong holder, expired tokens;
  - supersets of rights;
  - onward minting by holders without Mint, and Mint chains that widen rights, scope or validity;
  - descendants of a revoked ancestor (P-CAP-13).
- **Per-role wire leak tests.** For each role, capture what crosses the wire and assert that nothing beyond the documented residue (§ 6.5.8) is visible. The roles are Discover, Fetch, Serve, Read, Write, Mint, provider, re-share recipient and unknown peer. A re-share recipient must see nothing that identifies the origin Space (§ 6.5.13). Under T0 or higher, an unknown peer must receive no response packet at all (§ 6.5.12).
- **Fault injection:**
  - owner offline;
  - a provider withholding heads;
  - revocation in the middle of a transfer;
  - rotation in flight.
- **Story 70 harness, extended** to the owner, reader, backup and storage-provider roles. It is the parity gate for Phases 3–5.
- **Cryptographic test vectors** (fixed keys produce fixed ciphertexts), plus an external review before the Phase 3 gate.
- **Replay tests.** Archived event logs must replay to the same projections after Cedar is reduced and after the new events are introduced.
- **Conventions kept:**
  - integration-style tests with real filesystem semantics (`TempDir`), per the backend instructions;
  - every new test carries a `Spec:` annotation with statement ids.

### 7.6 Documentation gaps

| Gap                                                                                         | Action                                                                                                                                                                                                                                                                                                                                                                        |
| ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `spec/design-principles.md` is referenced but missing (§ 1.2)                               | Create `specs/design-principles.md` holding Invariants 1–3 as normative statements, or fix the older index to point at `specs/authorization.md` § "Directional Trust Model". Invariant 1 goes in its restated form once the owner signs it off (§ 9.4)                                                                                                                        |
| Drift found during verification (§ 4.7)                                                     | Fix in Phase 0                                                                                                                                                                                                                                                                                                                                                                |
| Spec changes for D                                                                          | Update four specs: `specs/authorization.md` (capabilities, rights including Mint, verifier checks, chain revocation, re-share modes, read-revocation semantics, edge case 2); `specs/sync-reconciliation.md` (manifest, sequencing, no sentinel); `specs/space-identity.md` (the Space id becomes the root public key); `specs/ticket-lifecycle.md` (mint-on-claim, caveats). |
| No standalone protocol spec for `kinhive-protocol`                                       | Write it alongside Phases 1–3, independent of the code; it is also the vehicle for upstream engagement (§ 6.5.1, § 6.15)                                                                                                                                                                                                                                                      |
| New recurring patterns (capability check before payload, mint-on-claim, encrypted manifest) | Update `.github/patterns-inventory.md` when they land                                                                                                                                                                                                                                                                                                                         |
| Backend architecture description                                                            | Update `packages/backend/README.md` and the boundary list in `.github/copilot-instructions.md` (`src/protocol/`)                                                                                                                                                                                                                                                              |

### 7.7 Open questions and unverified items

| Item                                                                                           | Status                                                                                                                                                      |
| ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| lait                                                                                           | crates.io 0.4.8 exists; the repository link returned 404. Its design is taken from the brief (_per brief_).                                                 |
| p2panda-auth 0.7.1, p2panda, Peernet, iroh-lighthouse, iroh-gossip-discovery, federation-net   | Listed in the brief and not evaluated. By the brief's own descriptions none carries an authority model that would change the decision.                      |
| iroh-http                                                                                      | Not found on crates.io; repository not evaluated                                                                                                            |
| "Road to 1.0" blog content                                                                     | Cited from the brief, not re-fetched (_per brief_)                                                                                                          |
| Cryptography library choice (AEAD, key encapsulation, signatures)                              | Open; a Phase 2 and 3 canvas decision, with a review plan                                                                                                   |
| Willow'25 key compatibility with iroh NodeIds (Ed25519)                                        | Unverified (§ 7.4 item 10)                                                                                                                                  |
| Holder binding in biscuit-auth                                                                 | Not bound to a holder by default; the cleanest binding (an authority fact versus a third-party block) is not verified                                       |
| Convergent versus random content keys                                                          | Prototype (§ 7.4 item 6)                                                                                                                                    |
| What a relay learns per role                                                                   | Prototype (§ 7.4 item 12)                                                                                                                                   |
| Multi-device owner                                                                             | A4                                                                                                                                                          |
| `max_sync_rounds`, `SyncStuckDetector`                                                         | Named in the brief, absent from the repository (§ 4.4)                                                                                                      |
| F1 and F2 at runtime                                                                           | Established from code and the upstream PR text, not reproduced (§ 7.4 item 1)                                                                               |
| Status of Willow Confidential Sync                                                             | Proposal, as of the fetch for this analysis; it may change (trigger 5)                                                                                      |
| quinn-rs/quinn#2644 (`Incoming::handshake_bytes()`)                                            | Open and not merged as of 2026-10-20. The robust form of T2 depends on it or on an iroh equivalent (§ 6.5.12)                                               |
| Best-effort ALPN inspection in iroh 1.4.1 (`Incoming::decrypt()`, `DecryptedInitial::alpns()`) | Verified in the source, not measured. Behaviour with a ClientHello that spans several packets, under iroh's TLS configuration, is unverified (prototype 13) |
| Client control of the first Initial DCID in iroh                                               | noq has `ClientConfig::initial_dst_cid_provider`; iroh 1.4.1 does not appear to expose it (code search only). T1 depends on it                              |

### 7.8 Acceptance-criteria coverage (the brief's required content)

| AC# | Requirement from the brief                                                                                                                                                                          | Addressable? | Where                                          | Gaps / notes                                                                                                   |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| 1   | 2–4 candidates, including (a) keep and consolidate, (b) own manifest protocol keeping iroh-blobs, (c) radical or Willow-based, (d) better, each with a stack diagram, pros and cons, and invariants | Yes          | § 6.2–6.5                                      | B and D both answer (b): B with ACL authority, D with capabilities. D is also (d).                             |
| 2   | (b) in detail: manifest snapshots, hashes, signed owner-authored edges, convergence, write sync                                                                                                     | Yes          | § 6.5.3, § 6.5.5                               | Convergence cost is measured in § 7.4                                                                          |
| 3   | Where iroh-rings, iroh-http and kith-style patterns fit                                                                                                                                             | Yes          | § 6.5.10                                       | iroh-http unverified (§ 7.7)                                                                                   |
| 4   | Cedar decision; Cedar as an engine versus capabilities as the object model                                                                                                                          | Yes          | § 6.10                                         | —                                                                                                              |
| 5   | Future-fit scoring against P1, P2, P3 with the disqualifier                                                                                                                                         | Yes          | § 6.7                                          | —                                                                                                              |
| 6   | Rights-mapping table                                                                                                                                                                                | Yes          | § 5.6                                          | —                                                                                                              |
| 7   | E2EE key-flow diagram for every candidate claiming P2 or P3                                                                                                                                         | Yes          | § 6.2 (A+), § 6.3 (B), § 6.4 (C2), § 6.5.4 (D) | Pure A claims neither                                                                                          |
| 8   | Fate of iroh-gossip                                                                                                                                                                                 | Yes          | § 6.8                                          | —                                                                                                              |
| 9   | Effect on Stories 96–99 and on the revocation and entitlement model                                                                                                                                 | Yes          | § 6.9, § 6.5.6                                 | —                                                                                                              |
| 10  | One clear recommendation grounded in the invariants                                                                                                                                                 | Yes          | § 6.12                                         | —                                                                                                              |
| 11  | Phased migration sketch                                                                                                                                                                             | Yes          | § 6.13                                         | —                                                                                                              |
| 12  | Falsification note                                                                                                                                                                                  | Yes          | § 6.14                                         | —                                                                                                              |
| 13  | Risks and gaps, including what must be prototyped (Willow maturity, own-protocol effort areas, testing strategy)                                                                                    | Yes          | § 7.3–7.5                                      | —                                                                                                              |
| 14  | Consequence 1: E2EE with key distribution separate from transport; effect on `blob_auth`, multi-source download, content announce, conflicts and filesystem materialisation                         | Yes          | § 6.5.4, § 6.5.9                               | —                                                                                                              |
| 15  | Consequence 2: capability-shaped rights, and who mints or attenuates each                                                                                                                           | Yes          | § 5.5, § 6.5.2                                 | A1 resolved in R2 (opt-in Mint)                                                                                |
| 16  | Consequence 3: key revocation compared with kith and lait                                                                                                                                           | Yes          | § 6.5.6                                        | lait per brief                                                                                                 |
| 17  | Consequence 4: third parties cannot read or grant; the cost of "minimal" metadata                                                                                                                   | Yes          | § 6.5.7, § 6.5.8                               | —                                                                                                              |
| 18  | Consequence 5: the mirror set is the provider set (Stories 96–99)                                                                                                                                   | Yes          | § 6.5.7, § 6.9                                 | —                                                                                                              |
| 19  | Side-by-side comparison diagram                                                                                                                                                                     | Yes          | § 6.6                                          | —                                                                                                              |
| 20  | The `spec/design-principles.md` gap recorded                                                                                                                                                        | Yes          | § 1.2, § 7.6                                   | —                                                                                                              |
| 21  | "Did the iroh upgrade unlock something?" and "Do new libraries do it better?"                                                                                                                       | Yes          | § 6.11                                         | —                                                                                                              |
| 22  | Claims verified in the repository or cited                                                                                                                                                          | Partial      | Throughout; Appendix A                         | Unverified items listed in § 7.7                                                                               |
| 23  | Review point 1: is Cedar still necessary; use it more and hand-write less, or use something else?                                                                                                   | Yes          | § 6.10, § 9.1                                  | Deleted at Phase 5 by default; keeping it needs Story 33's justification                                       |
| 24  | Review point 2: hide the node's existence from port scans and timing probes                                                                                                                         | Partial      | § 6.5.12, § 9.2                                | T0 today; T1 needs client DCID control; T2 best-effort until prototype 13; traffic analysis stays out of reach |
| 25  | Review point 3: transitive re-share where C sees only B's share and nothing about A                                                                                                                 | Yes          | § 6.5.13, § 9.3                                | Re-encryption cost (prototype 14); A9, A10                                                                     |
| 26  | Review point 4: delegated minting, permissions in both A and B, HA cluster management                                                                                                               | Yes          | § 5.5, § 6.5.2, § 6.5.13, § 9.4                | Invariant 1 rewording needs owner sign-off (§ 8); A11                                                          |
| 27  | Review point 5: is a separate Delete needed when Write can rewrite to null?                                                                                                                         | Yes          | § 5.5, § 6.5.5, § 9.5                          | Write stays destructive within its scope; create-only caveat                                                   |
| 28  | Review points 6–8: upstream contribution, a reusable library, multi-writer CRDT merge                                                                                                               | Yes          | § 6.15, § 6.5.1, § 6.5.5, § 9.6–9.8            | CRDT mode staged behind trigger 3 (A12)                                                                        |

Rows 23–28 come from the owner review (R2, § 9), not from the original brief.

---

## 8. Ready for REASONS Canvas

This analysis is decision-ready. It is not yet canvas-ready for Phases 2–6: the items below must be closed first. Phase 0 can start immediately.

**Owner decisions**

- [ ] The owner confirms Candidate D, or names another candidate with the reason it is preferred.
- [ ] Ambiguities A2–A8 are answered, or their defaults accepted (§ 7.1); A1 was resolved in R2. A3, A7 and A8 must be settled before the Phase 2 canvas, and A4 before the Phase 4 canvas.
- [ ] The owner confirms the Invariant 1 rewording that delegated minting needs (§ 9.4, § 9.9): "Authority originates only at owner keys and is only ever attenuated; delegation never amplifies authority, and revocation authority always stays on the granting side (an issuer can revoke its own grants, cascading to everything minted under them)." If the literal wording stays, the Mint right and the delegated re-share mode are withdrawn and A1 reverts to off. Needed before the Phase 2 canvas.
- [ ] Ambiguities A9–A13, raised by the owner review, are answered or their defaults accepted (§ 7.1). A11 must be settled before the Phase 2 canvas; A9, A10 and A12 before the Phase 4 canvas; A13 before prototype 13 runs.

**Measurements**

- [ ] Thresholds for triggers 1, 2 and 7 are fixed **before** any prototype runs (§ 6.14).
- [ ] Prototypes 1–7 are measured (§ 7.4). Items 8–14 can follow, ahead of the phases that need them.

**Cryptography**

- [ ] The cryptography library set is chosen, and an external review plan is agreed (§ 7.3, § 7.7).

**Planning artefacts**

- [ ] Stories are sliced per phase with `/spdd-story` into `requirements/`, each with a `## Status` section carrying `State:` and `Readiness:`.
- [ ] Spec changes are listed per phase (§ 7.6), and every new test plan names its `Spec:` statements.
- [ ] A `.github/patterns-inventory.md` update is planned for the phases that introduce new recurring patterns.

**Delivery**

- Phase 0 ships as **SPDD lightweight**, with a dated entry in `spdd/review/lightweight-waiver.md`. Every later phase gets its own **SPDD full** REASONS Canvas in `spdd/prompt/` that links back to this analysis, and is committed together with its code.

---

## 9. Owner review round 1 — responses and design adjustments (R2)

The owner reviewed this analysis in PR #102 and raised eight points. Each subsection below gives the gist of one point, the decision adopted and where the document changed. **The review did not change the candidate choice:** D stands, extended as summarised in § 6.12. Where a fork remains the owner's, it is recorded as an ambiguity with its default (§ 7.1) and as an item on the § 8 checklist.

### 9.1 Point 1 — reduce Cedar

> **Owner (gist):** "Will Cedar still be necessary? Or use it more and hand-write less? Or use something else?"

**Decision adopted.**

- **Cedar is not necessary.** Today it re-encodes exactly two integer comparisons, and its policy text is generated from the typed constraints: a dual representation with no added expressiveness.
- **"Use Cedar more" has a hard boundary.** The wire verifier stays hand-written fixed-field subset checks: a policy decision is not a credential, third-party providers must verify identically and cheaply, and the five checks of § 6.5.2 are the checker. Cedar can only ever live on the owner side.
- **Two options at Phase 5.** (a) Delete Cedar; mint rules are typed structs, and Story 33's policy templates compile to mint rules by code generation. (b) Keep Cedar strictly as the owner-local mint policy, and only if Story 33's granular scopes demonstrably need a policy language. Deletion is the default; keeping Cedar requires justification (b).
- **Either way, Phase 2 collapses the dual representation.** The typed constraints become the single source of truth, and the `cedar_policy` event field becomes historical.
- **"Something else"** means biscuit-auth, with Datalog in the token. It would replace both Cedar and the verifier, but it is bearer by default and its chains are visible, so it stays the fallback for falsification trigger 6 only. No other policy engine is worth its build weight at this policy size.

**What changed.** § 6.10 (necessity, the hard boundary, options (a) and (b), the decision rule at Phase 5, "Something else?"); the Cedar rows of § 5.6 and § 6.7; the Story 33 row of § 6.9; item 4 of § 6.12; the Phase 2 and Phase 5 rows of § 6.13; the decision at a glance.

### 9.2 Point 2 — hide the node's existence

> **Owner (gist):** "Privacy first: hide the node's very existence from port scanning and timing probes."

**Decision adopted.** A tiered model (§ 6.5.12). Only total silence looks like a closed port, because a refusal, and a TLS alert sent from inside rustls, are fingerprints in their own right.

- **T0, today:** `IncomingFilterOutcome::Ignore` for every source that is not on an IP:port allowlist, no public discovery publication, and relay-only mode where useful (Story 96).
- **T1:** an OS-level knock: drop UDP unless the cleartext DCID carries a rotating token.
- **T2:** a ClientHello token gate. The knock token sits in a custom ALPN entry or extension, derives from a live Fetch or Serve capability and rotates with it; everything else meets total silence.
- **T3:** camouflage: an ordinary HTTP/3 page on `h3`, with the real service behind the secret ALPN.

The honest limits are recorded with it: hiding from scans is not hiding from traffic analysis; addressing metadata (discovery records, relay hostnames, Story 96's residual n0 discovery dependency) leaks existence too; timing channels are covered only on a best-effort basis; and providers must stay reachable by capability holders, which capability-derived tokens reconcile.

**Two corrections from verification.** Two premises of the review brief did not survive checking against the iroh 1.4.1 and noq sources. The tier model stands; the facts were written up as found:

1. **The incoming filter is not limited to network-level predicates.** iroh 1.4.1's `incoming_filter` documentation names `Incoming::decrypt()` ("relatively expensive"), and the decrypted Initial exposes the offered ALPN list, best-effort: it can fail when the ClientHello spans several packets. A best-effort ALPN-token gate, the first form of T2, is therefore possible today. What stays impossible before the handshake is gating on the authenticated NodeId. quinn-rs/quinn#2644 remains the right primitive for the robust form.
2. **T1 is not entirely "doable without touching iroh".** The server-side filter is. The client, however, must choose the DCID of its first Initial: noq has a hook for this (`ClientConfig::initial_dst_cid_provider`), and iroh 1.4.1 does not appear to expose it. That is now an upstream ask (§ 6.15).

**What changed.** New § 6.5.12; the "Knock token" term (§ 5.3); the residue row "That the node exists at all" (§ 6.5.8); the existence-privacy row of § 6.7; the Story 96 row of § 6.9; ambiguity A13 (§ 7.1); edge case 18 (§ 7.2); a risk row (§ 7.3); prototype 13 (§ 7.4); the unknown-peer leak test (§ 7.5); three items in § 7.7; AC 24 (§ 7.8); six sources in Appendix A.

### 9.3 Point 3 — re-share without origin disclosure

> **Owner (gist):** "A shares with B (Read); B re-shares to C with any rights. C must see only B's share and nothing about A, unless C knows A through other trust."

**Decision adopted.** Two re-share modes, chosen per share (§ 6.5.13):

- **Isolated re-share, the default.** B re-shares as its own Space `S_B`, with a fresh root key, its own manifest and its own sequencing. B re-keys at the manifest layer and re-encrypts content under `S_B` keys, so ciphertext differs per Space and C's chain verifies only to `S_B`'s root: the protocol reveals nothing about A. B acts as the gateway for A's later changes (A10). C's writes go to A only if B also holds Write on `S_A` (A9). With read-only upstream, B can still give C Write on `S_B`: B's terms never modify A's data.
- **Delegated mint, opt-in (point 4).** Origin-revealing by design, and never to be confused with the isolated mode.

The owner's exception holds trivially: a C that holds both Spaces sees two unrelated Spaces, unless it compares decrypted content that it was given in both.

**What changed.** New § 6.5.13; the "Re-share mode" term (§ 5.3); two re-share rows in § 5.6; the Story 79 row of § 6.9; a cost bullet in § 6.12; ambiguities A9 and A10 (§ 7.1); edge case 16 (§ 7.2); prototype 14 (§ 7.4); the re-share-recipient leak test (§ 7.5); AC 25.

### 9.4 Point 4 — delegated minting

> **Owner (gist):** "A lets B mint rights, so that C gets permissions in both A and B — and the same for HA cluster management."

**Decision adopted.**

- **A Mint right** joins the vocabulary (§ 5.5) and the capability model (§ 6.5.2). The owner (the Space root or an owner device key) mints it to a holder; it is holder-bound and finite.
- **Attenuation only.** A Mint holder may mint capabilities for new holders whose rights, path scope and validity window are each a subset of its own (P-CAP-03). Delegation never amplifies.
- **Chain revocation.** Every minted capability records its parent id and issuer, and revoking a parent id cascades to all descendants: new rule P-CAP-13, also in the revocation flow of § 6.5.6.
- **P-CAP-04** now reads: holders cannot mint onward unless they hold Mint, and Mint is off by default. Ambiguity A1 is resolved as "yes, opt-in per grant".
- **HA cluster management** combines a multi-device owner (A4, root-certified device keys) with delegated Mint for cluster members, which shares the ability to mint. Mint records and chain audit keep every delegation attributable: who minted what to whom.
- **C2's "holders can delegate" con and falsification trigger 8** are now matched by D's Mint right. Trigger 8 fired; the re-scoring (§ 6.7) left the choice unchanged.

**Needs owner sign-off: the wording of Invariant 1.** Its literal wording, "Permissions must NEVER propagate peer-to-peer", conflicts with delegated minting. The proposed restatement keeps the intent:

> "Authority originates only at owner keys and is only ever attenuated; delegation never amplifies authority, and revocation authority always stays on the granting side (an issuer can revoke its own grants, cascading to everything minted under them)."

If the owner keeps the literal wording, the Mint right and the delegated re-share mode are withdrawn (§ 8).

**What changed.** § 5.3 (the Capability, Right and Deny list terms); § 5.4 (P-CAP-01, P-CAP-04, P-CAP-05 and P-CAP-12 amended, P-CAP-13 added); § 5.5 (the Mint row, the paragraph under the table, the diagram); § 6.4 (C2's delegation con); § 6.5.2 (token fields, checks 1 and 5, "One-way delegation and the Mint right", and the diagram, whose rejected link now reads "issuer does not hold Mint"); § 6.5.6; § 6.5.7; § 6.5.11; the delegated-minting, joins and Inv1 entries of § 6.7; § 6.12; trigger 8 in § 6.14; A1 and A11 (§ 7.1); edge case 17 (§ 7.2); the Mint risk (§ 7.3); fuzzing (§ 7.5); § 8; AC 15 and AC 26.

### 9.5 Point 5 — Delete versus Write

> **Owner (gist):** "Is a separate Delete necessary when Write can rewrite a file to null?"

**Decision adopted.**

- **The observation is correct, and no vocabulary can fix it.** Within its path scope, Write is inherently destructive. The real protections are path-scope attenuation, owner-sequenced history (conflict copies; earlier content keys stay in the manifest history unless purged) and a new optional **create-only** caveat on Write. A create-only holder may create new paths but never overwrite existing ones, which is the true drop-box protection.
- **Delete is still not a write of nothing.** At the manifest level, a tombstone removes the entry from the snapshot, while a written-empty entry is a 0-byte file. They differ in UX, in mirror and retention semantics (Story 91's opt-out of destructive operations), and in undelete and audit behaviour.
- **Delete stays a separate right, granted together with Write by default.** That buys least privilege: Write without Delete for append-only folders and drop boxes, and Delete without Write for cleanup roles. It also gives Story 91 a clean hook. Purge stays owner-only crypto-shredding (A3).

**What changed.** The Write and Delete rows of § 5.5; the caveat fields in § 5.3 and § 6.5.2; "Write, Delete and create-only" in § 6.5.5; the Story 91 row of § 6.9; A3 and A8 (§ 7.1); edge cases 14 and 15 (§ 7.2); AC 27.

### 9.6 Point 6 — where to contribute upstream

> **Owner (gist):** "Contribute to Willow, Automerge, UCAN or Meadowcap — or to iroh?"

**Decision adopted.** iroh first: it has the highest value, and the work is tractable and PR-shaped. The asks are the existence-privacy surface (quinn-rs/quinn#2644, then ClientHello bytes in iroh's incoming filter), an iroh-docs release with the F1 and F3 fixes plus a per-peer and per-namespace authorization hook, and lifting iroh-docs' iroh-blobs pin. Willow and Meadowcap get spec-level engagement only: confidential sync, deny-list and chain revocation, and chain-visibility control for re-shares. D keeps Willow-compatible shapes, and Kinhive does not volunteer to build and maintain WGPS sync upstream unless the project bets on Willow; that would be C2's largest risk under another name. UCAN is skipped, because its Rust implementations are stale and its spec is DID-centric. Automerge matters only to the CRDT mode behind trigger 3. The generalised crate (point 7) is the vehicle for all of it.

**What changed.** New § 6.15; the upstream asks in § 6.5.12; AC 28.

### 9.7 Point 7 — a reusable library

> **Owner (gist):** "Generalise the custom protocol into a reusable library."

**Decision adopted.** `kinhive-protocol` is designed as a reusable library from day one:

- a generic core: capability mint and verify, the encrypted manifest log with signed heads, the key service and epochs, the session protocol and the blob gate;
- app policy outside the crate;
- neutral naming in the public API (Space becomes collection or namespace);
- versioned wire formats;
- a standalone spec document, which doubles as the vehicle for upstream contributions (point 6).

It is neither published nor promoted before a second real consumer exists (the "library consumer" condition of the crate-splitting analysis), and it makes no stability promises before then.

**What changed.** § 6.5.1 ("Designed as a reusable library"); the Phase 1 row of § 6.13; § 7.6 (standalone protocol spec); AC 28.

### 9.8 Point 8 — multi-writer CRDT merge

> **Owner (gist):** "Multi-writer CRDT merge would be awesome."

**Decision adopted.** Staged rather than rejected (§ 6.5.5). W1, owner-sequenced, stays the default for the file tree, and its rationale stands.

1. **Disjoint-scope multi-writer, now.** Writers over disjoint path scopes merge as a union, with no CRDT. The HA cluster is a multi-device writer (A4) with a leased sequencer per Space.
2. **A CRDT mode behind trigger 3**, for designated subspaces: capability-signed operations (kith-style) that readers merge. Its costs are stated: a revoked writer's operations remain merged, purge and crypto-shredding (Story 86) become hard, merge authority is distributed, and E2EE key rotation on membership change gets much harder.
3. **A hybrid:** the owner-sequenced tree with Automerge-backed collaborative documents as a leaf content type.

**Open to the owner (A12).** Is "awesome" a product requirement now? If it is, trigger 3 fires, and C2 and kith are re-scored.

**What changed.** § 6.5.5 (the former "Rejected alternative" paragraph is now "Deferred alternative (falsification trigger 3)"); trigger 3 in § 6.14; A12 (§ 7.1); AC 28.

### 9.9 Requirement conflicts identified

The owner asked which of his requirements conflict. Five tensions were found, and one premise was accepted as stated:

| #   | Requirements in tension                                                                          | Nature of the conflict                                                                                                                                                         | Status                                                                                                                              |
| --- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Point 3 (isolation) and point 4 (delegated mint)                                                 | Delegated minting necessarily reveals the origin to C, because the chain must verify to A's root.                                                                              | **Resolved:** two explicit per-share modes. Isolated re-share is the default; delegation is opt-in and origin-revealing (§ 6.5.13). |
| 2   | Point 4 and the literal wording of Invariant 1 ("Permissions must NEVER propagate peer-to-peer") | Delegated minting is peer-to-peer propagation, unless the invariant is restated as no amplification, owner-rooted authority and granting-side revocation.                      | **Needs owner sign-off** (§ 8, § 9.4)                                                                                               |
| 3   | Point 8 (CRDT merge) and one-way trust, revocation and purge; also point 5                       | A CRDT distributes conflict authority and entangles a revoked writer's data in the merged state. CRDT delete semantics are tombstones everywhere, which collides with point 5. | **Resolved by staging:** W1 by default; the CRDT mode only behind trigger 3 (§ 6.5.5, A12)                                          |
| 4   | Point 2 (stealth) and P2, HA and discovery                                                       | Providers must stay reachable by capability holders while the node hides from everyone else. Discovery and relays remain a metadata channel (Story 96).                        | **Partial: mitigated, not eliminated.** Capability-derived knock tokens reconcile reachability (§ 6.5.12).                          |
| 5   | Point 1 ("use Cedar more") and P1                                                                | Cedar on the request path is candidate B, which fails P1.                                                                                                                      | **Resolved:** more Cedar is possible only on the owner's mint side (§ 6.10).                                                        |
| 6   | Point 5's premise                                                                                | Write implies destructive power within its scope, and vocabulary cannot fix that.                                                                                              | **Not a conflict; accepted as stated.** Scope, history and the create-only caveat are the mitigations (§ 6.5.5).                    |

Everything else in the eight points is mutually consistent.

```mermaid
flowchart LR
  PT1["Point 1 - use Cedar more"]
  PT2["Point 2 - hide existence"]
  PT3["Point 3 - isolated re-share"]
  PT4["Point 4 - delegated mint"]
  PT5["Point 5 - Delete versus Write"]
  PT8["Point 8 - CRDT merge"]
  INV1["Invariant 1<br/>literal wording"]
  TRUST["One-way trust<br/>revocation and purge"]
  PLAN1["P1 - capabilities"]
  REACH["P2 and HA<br/>reachable providers"]
  PT3 ---|resolved - two per-share modes| PT4
  PT4 ---|needs owner sign-off| INV1
  PT8 ---|resolved by staging - trigger 3| TRUST
  PT8 ---|tombstones everywhere| PT5
  PT2 ---|partial - capability-derived knock tokens| REACH
  PT1 ---|resolved - owner mint side only| PLAN1
```

### 9.10 Change log of the in-place edits made in R2

- **Title block:** the revision note; the Outline row mentions § 9.
- **Decision at a glance:** the rights list (Mint), the Cedar bullet (deletion by default), the C bullet (delegation open to every holder versus opt-in Mint), and the "Owner review (R2)" paragraph.
- **§ 5.3 Introduce:** the Capability, Right and Deny list terms; new terms "Re-share mode" and "Knock token".
- **§ 5.4 Proposed business rules:** P-CAP-01, P-CAP-04 (the Mint exception), P-CAP-05 and P-CAP-12 amended; P-CAP-13 (chain revocation) added.
- **§ 5.5 Rights vocabulary:** the Write and Delete rows amended; the Mint row, a paragraph on Mint and Mint nodes in the diagram added.
- **§ 5.6 Mapping:** the Cedar row; two re-share rows.
- **§ 6.4 Candidate C:** a note on the "holders can delegate" con.
- **§ 6.5.1 Shape:** "Designed as a reusable library".
- **§ 6.5.2 Capabilities:** token fields (Mint, create-only, parent id), checks 1 and 5, "One-way delegation and the Mint right", and the diagram.
- **§ 6.5.5 Writes:** "Write, Delete and create-only"; "Deferred alternative (falsification trigger 3)" replaces "Rejected alternative".
- **§ 6.5.6 Revocation:** the chain-revocation bullet and the Story 88 cascade.
- **§ 6.5.7 Storage pooling:** joins through Mint delegates.
- **§ 6.5.8 Metadata residue:** the row "That the node exists at all".
- **§ 6.5.11 Assessment of D:** pros, cons and the Cedar line.
- **New § 6.5.12 and § 6.5.13**, appended as the last subsections of § 6.5 so that existing numbers and cross-references stay valid.
- **§ 6.7 Scoring:** rows for delegated minting and existence privacy; the joins and Cedar cells of D; the reading notes.
- **§ 6.9 Stories:** rows 33, 79, 91 and 96.
- **§ 6.10 Cedar:** necessity, the hard boundary, options (a) and (b), "Decision rule at Phase 5" (replacing "When Cedar is deleted"), "Something else?", two verdicts and a diagram label.
- **§ 6.12 Recommendation:** the rights list, item 4, the Invariant 1 bullet, the C2 row, the costs and "After the owner review (R2)".
- **§ 6.13 Migration sketch:** the Phase 1, 2 and 5 rows.
- **§ 6.14 Falsification:** triggers 3 and 8.
- **New § 6.15:** upstream contribution strategy.
- **§ 7.1 Ambiguities:** A1 resolved; A3 and A8 amended; A9–A13 added.
- **§ 7.2 Edge cases:** 14–18.
- **§ 7.3 Technical risks:** the sequencer row amended; the existence-privacy and Mint risks added.
- **§ 7.4 Prototypes:** 13 and 14.
- **§ 7.5 Testing strategy:** capability fuzzing and the leak-test roles.
- **§ 7.6 Documentation gaps:** the Invariant 1 note, the spec list and the standalone protocol spec.
- **§ 7.7 Open questions:** quinn-rs/quinn#2644, ALPN inspection in iroh 1.4.1 and client DCID control.
- **§ 7.8 Acceptance criteria:** the AC 15 note; AC 23–28.
- **§ 8 Ready for REASONS Canvas:** A1 resolved, the Invariant 1 sign-off, A9–A13, prototypes 8–14.
- **Appendix A:** three sources under "iroh and its protocols", and a new group, "QUIC handshake inspection, scanning and fingerprinting", with three more.
- **Unchanged:** the candidate set, the recommendation and every existing `path:line` citation.

---

## Appendix A — External sources

All crate versions and dates were read from the crates.io API, and repository state from read-only GitHub API queries, when this analysis was written.

**iroh and its protocols**

| Source                                                                         | Supports                                                                                                                                                                                     |
| ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| https://github.com/n0-computer/iroh-docs/pull/117                              | F1: cross-namespace disclosure, the upstream impact statement, and the `accept_request` admission text (F2)                                                                                  |
| https://github.com/n0-computer/iroh-docs/pull/118                              | F3: "reject record identifiers shorter than 64 bytes", the fix for the remotely triggered panic                                                                                              |
| https://github.com/n0-computer/iroh-docs/pull/119                              | F1: the bounds API                                                                                                                                                                           |
| https://github.com/n0-computer/iroh-docs                                       | Release state: v0.101.0 is the latest; main `8cfeacb` dependency pins                                                                                                                        |
| https://github.com/n0-computer/iroh-blobs/pull/270                             | The `EventMask` fix, released in 0.103.1 (pain 6)                                                                                                                                            |
| https://github.com/holon-technologies/iroh/pull/24                             | F1 is already public: a closed pull request titled "three access-control bugs found by a security review"                                                                                    |
| https://iroh-computer.vercel.app/blog/smaller-is-better                        | The iroh team's positioning, quoted in § 6.4 and § 6.11                                                                                                                                      |
| https://www.iroh.computer/blog/road-to-1-0                                     | Roadmap (_per brief_)                                                                                                                                                                        |
| https://www.iroh.computer/blog/iroh-1-4-0                                      | 1.4.0 contents; stream affinity announced as next                                                                                                                                            |
| https://docs.iroh.computer/protocols/documents                                 | iroh-docs builds on iroh-blobs and iroh-gossip                                                                                                                                               |
| https://github.com/n0-computer/iroh-willow                                     | Willow over iroh; dependency pins; staleness                                                                                                                                                 |
| https://github.com/n0-computer/awesome-iroh                                    | Ecosystem list: kith, lait, iroh-http, irpc and others                                                                                                                                       |
| https://github.com/n0-computer/iroh/blob/v1.4.1/iroh/src/protocol.rs           | `Router::incoming_filter` and `IncomingFilterOutcome::Ignore`, the silent drop in iroh 1.4.1 ("The remote gets no response"); the filter documentation naming `Incoming::decrypt` (§ 6.5.12) |
| https://github.com/n0-computer/iroh/blob/main/iroh/examples/incoming-filter.rs | The incoming-filter example: network-level predicates (`remote_addr`, `remote_addr_validated`) and `Retry` address validation (§ 6.5.12)                                                     |
| https://docs.iroh.computer/connecting/endpoint-hooks                           | Endpoint hooks run after the QUIC/TLS handshake, too late to hide the node (§ 6.5.12)                                                                                                        |

**QUIC handshake inspection, scanning and fingerprinting**

| Source                                                                                  | Supports                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| https://github.com/quinn-rs/quinn/pull/2644                                             | `Incoming::handshake_bytes()` (open pull request): the port-knocking use case, rustls-level rejection being too late, and the author's verified zero-response behaviour (§ 6.5.12, § 6.15) |
| https://isc.sans.edu/diary/30720                                                        | QUIC Initials are decryptable by any observer (public initial salt), and the ALPN is readable; QUIC scanning (§ 6.5.12)                                                                    |
| https://foxio.io/blog/introducing-ja4scan-active-server-fingerprinting-for-tls-and-quic | Active TLS and QUIC server fingerprinting; "the shape of the refusal" is itself a fingerprint (§ 6.5.12)                                                                                   |

**Willow and Meadowcap**

| Source                                                        | Supports                                                                                                             |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| https://willowprotocol.org/specs/data-model/index.html        | The Willow data model: Final; prefix pruning; subspaces                                                              |
| https://willowprotocol.org/specs/meadowcap/index.html         | Meadowcap: owned and communal capabilities, delegation; Final                                                        |
| https://willowprotocol.org/specs/confidential-sync/index.html | Confidential Sync status: Proposal                                                                                   |
| https://willowprotocol.org/specs/e2e/index.html               | Willow's encryption guidance: plaintext timestamps, per-component path encryption, replication by peers without keys |
| https://willowprotocol.org/more/timestamps_really/index.html  | Willow's reasoning about timestamps                                                                                  |
| https://willowprotocol.org/rust/index.html                    | State of the Rust implementations (willow25)                                                                         |

**Other access-control and sync projects**

| Source                                                                 | Supports                                                        |
| ---------------------------------------------------------------------- | --------------------------------------------------------------- |
| https://github.com/rikettsie/iroh-rings                                | iroh-rings: ring ACLs, `RingGate` denies before the payload     |
| https://github.com/muhamadjawdatsalemalakoum/kith                      | kith: epoch rotation, a signed membership log, automerge, alpha |
| https://doc.biscuitsec.org/getting-started/introduction                | Biscuit concepts: attenuation, Datalog checks, revocation ids   |
| https://github.com/eclipse-biscuit/biscuit/blob/main/SPECIFICATIONS.md | Biscuit format specification                                    |

**crates.io pages (versions and dates)**

| Crate        | Page                                  |
| ------------ | ------------------------------------- |
| iroh         | https://crates.io/crates/iroh         |
| iroh-blobs   | https://crates.io/crates/iroh-blobs   |
| iroh-docs    | https://crates.io/crates/iroh-docs    |
| iroh-gossip  | https://crates.io/crates/iroh-gossip  |
| iroh-willow  | https://crates.io/crates/iroh-willow  |
| willow25     | https://crates.io/crates/willow25     |
| meadowcap    | https://crates.io/crates/meadowcap    |
| cedar-policy | https://crates.io/crates/cedar-policy |
| biscuit-auth | https://crates.io/crates/biscuit-auth |
| ucan         | https://crates.io/crates/ucan         |
| irpc         | https://crates.io/crates/irpc         |
| lait         | https://crates.io/crates/lait         |
| p2panda-auth | https://crates.io/crates/p2panda-auth |
