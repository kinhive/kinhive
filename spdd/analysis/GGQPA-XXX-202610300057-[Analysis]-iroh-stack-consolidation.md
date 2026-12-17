# [Analysis] Iroh stack consolidation — should kinhive build its own iroh-based protocol layer?

> **Revision R8 (2026-11-16):** **the read path is settled** (§ 14). Space identity is decoupled from the owner's root and shares a single seeded ceremony; sharing granularity is **one Space per share** and `path scope` leaves the read vocabulary (it survives only for Write and Delete, where the sequencer checks it); the `Mint` right is removed; dedup is decided (keyed-convergent, per-Space); freshness becomes a quorum head read instead of owner contact; and the read/pull invariant set R1–R14 and M1a is recorded. The replica, and with it `S`, is **deferred by the owner until the read definition is settled**. Write stays out of scope. **Revision R9 (2026-12-17):** owner-device standing replaces the key-release role (§ 15).
>
> **Revision R7 (2026-11-13):** **A2 re-decided — Serve is implied by Fetch, hence by Read** (§ 13). The R3 argument for minting Serve separately was about provider visibility, and visibility is already controlled by the holder-side activation toggle, so the separate grant bought no privacy. Serve leaves the rights vocabulary; a store contract, not a narrower read grant, bounds a storage pool. See § 13 for the reasoning, the rejected `no-serve` caveat, and the consequences for the Phase 2 canvas.
>
> **Revision R6 (2026-11-05):** **A15 closed — co-ownership is not a requirement** (§ 12). Delegated Revoke recorded as delegation (it never reaches the control plane), purge stays owner-only, 1-of-n rejected, and the split kit defined as a succession tool rather than a split root. Phase 4's canvas gains the Revoke right, the certificate rules, kit sealing, per-Space op ids and a root-succession record.
>
> **Revision R5 (2026-11-04):** re-share revocation settled for the interim stack. The owner re-confirmed **isolated-by-default** re-share — a re-sharer shares its own Space and the origin is never revealed (no artifact names it; the same accepted timing residual applies as in § 14.1) — with the A14 fallback capability as the frozen copy that survives a chain revocation, and confined the **cascade to delegated-mint chains**. Candidate A / W1 (app-level edge capability plus write-forward on iroh-docs) is the **bridge** to this protocol, not a competing design. Reviewed in a second Q&A round against the transitive-reshare questions; three defects found on the way are filed as #291 (child-offset blob auth), #292 (denial timing) and #293 (cross-Space announce). Questions 2–5 of #193 stay open.
>
> **Revision R4 (2026-11-01):** updated after the owner's third walkthrough (Q&A round 3). The owner settled how new terms are certified while the root stays offline, replaced grant expiry with bounded capability windows under a perpetual line policy (§ 6.5.17), fixed the lifetimes of device certificates and the key-release role (§ 6.5.15), and chose the root's storage and the recovery kit (§ 6.5.15); A15 is deferred to a gate before the Phase 4 canvas; see § 11. Revision R3 (2026-10-31): updated after the owner's second walkthrough (Q&A round 2). The owner confirmed Candidate D, adopted the restated Invariant 1, answered or deferred ambiguities A2–A13, and approved two new design items: a fallback to an isolated Space on chain revocation (A14) and a holder-side acceptance lease (A16); see § 10. Revision R2 (2026-10-30) responded to the owner's review of the analysis (eight points); see § 9.

| Field                    | Value                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| ID                       | GGQPA-XXX-202610300057                                                                                                                                                                                                                                                                                                                                                                   |
| Type                     | Strategic decision analysis (conceptual — no code in this change)                                                                                                                                                                                                                                                                                                                        |
| Status                   | Decision recorded — Candidate D confirmed by the owner (R3) and refined in R4; not yet canvas-ready (§ 8)                                                                                                                                                                                                                                                                                |
| Date                     | 2026-10-30 (revised 2026-10-31, R3; 2026-11-01, R4; 2026-11-04, R5; 2026-11-05, R6; 2026-11-13, R7; 2026-11-16, R8)                                                                                                                                                                                                                                                                      |
| Input                    | `.brief-iroh-analysis.md` (owner brief, repository root)                                                                                                                                                                                                                                                                                                                                 |
| Outline                  | The brief names a canonical analysis outline stored outside this repository. It could not be read from this environment, so this document follows the in-repo template `.github/copilot-prompts/spdd-analysis.md` (sections 1–8), with extra subsections for candidate scoring and, since R2, R3, R4 and R5, sections on the owner's review (§ 9) and the later Q&A rounds (§ 10, § 11). |
| Scope                    | iroh-docs, iroh-blobs, iroh-gossip, Cedar, the three app ALPNs (`/kinhive/entitlement-claim/1`, `/kinhive/trust-announce/1`, `/kinhive/content-announce/1`), the entitlement / ticket / grant / trust model, and the owner's future plans P1–P3                                                                                                                                          |
| Follow-on classification | **SPDD full** for every phase from Phase 1 on (new protocol, persistence, cross-module logic, spec changes — § 6.13). Phase 0 (dependency patch, tests, doc fixes) can ship as SPDD lightweight.                                                                                                                                                                                         |

> **Decision at a glance**
>
> **Recommendation: Candidate D — a capability-native Space Protocol built directly on iroh 1.x.** Confirmed by the owner in R3 (§ 10.1).
>
> - Replace iroh-docs and iroh-gossip with an owner-sequenced, end-to-end-encrypted Space manifest protocol on its own ALPN.
> - Keep iroh-blobs, but only as a transport for ciphertext.
> - Replace "Read = NamespaceId" and "Write = namespace secret" with owner-minted capabilities. Each capability is bound to one holder and can be attenuated (narrowed). The rights are Discover, Fetch, Read, Write and Store, where Store is minted by the storage provider; Serve is implied by Fetch rather than minted (R7, § 13). **`Mint` is removed and the rights list above is the settled one (R8, § 14.3)**: no holder ever binds authority for a third party, because a peer that passes content on shares its own Space. Path scope is a Write-only field (R8, § 14.2).
> - Make Read mean "receives key material" (key release).
> - ~~Mint Serve separately and bundle it by default only in storage-pool grants.~~ **Withdrawn in R7 (§ 13) and not reinstated:** Serve is not a right. Serving, and with it visibility in the provider set, is a holder-side activation toggle (§ 5.5, P-CAP-14).
> - Keep long-lived grants under holder-side acceptance leases: a holder re-accepts through a liveness receipt from any owner device, and drops the grant when none answers within the grace period — it stops using, serving and renewing it, while the synced copy stays (§ 6.5.14).
> - Reduce Cedar to an owner-local grant policy that is never on the wire, and delete it at Phase 5 unless Story 33's granular scopes demonstrably need a policy language (§ 6.10).
> - Deferred by the owner: capability-chain privacy (A6) stays at L0, with the full chain shown to verifiers and a migration ladder kept ready (§ 6.5.16). ~~The mint-depth cap (A11) waits for A6.~~ **A11 is moot since R8** — with `Mint` removed there is no chain to cap.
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
> **Owner review (R2, § 9):** the candidate choice is unchanged. D absorbs the review as scoped extensions: two per-share re-share modes _(the delegated one withdrawn in R8)_, an opt-in Mint right _(**withdrawn in R8**, § 14.3)_, Delete kept separate from Write _(**reversed 2026-11-19**: removal is a Write op)_ plus a create-only caveat _(reserved, outside v1)_, a staged path to multi-writer, tiered existence privacy, and a reusable-library design for the protocol crate.
>
> **Q&A round 2 (R3, § 10):** the owner confirmed D and adopted the restated Invariant 1. A2–A5, A7, A9, A10 and A13 are settled; A12 is deferred with trigger 3 still live. Two owner items are designed in: a fallback to an isolated Space on chain revocation (A14, § 6.5.13) and holder-side acceptance leases (A16, § 6.5.14). New sections cover a lost or destroyed owner device (§ 6.5.15), the chain-privacy ladder (§ 6.5.16), easier starts (§ 6.16) and growth laws (§ 7.9). A6 and A11 stay open, and A15 (co-ownership) is noted but undecided.
>
> **Q&A round 3 (R4, § 11):** no capability is ever issued without a bounded window: a user-facing grant reads as "no expiry" because its line renews itself on contact, but every token expires within a configurable maximum (three months by default, twelve at most), and a line with no contact goes dormant and needs an explicit extension (§ 6.5.17, P-CAP-24…P-CAP-29). Terms are certified by a root ceremony only when the sequencing device changes; a restart or reboot keeps the term, and the certificate format reserves a device set for a later handover without a format change (P-CAP-17, § 6.5.5). Device certificates do not expire; the key-release role does (P-CAP-30, P-CAP-31). The root key lives on a single offline medium, with a recovery kit that also carries the epoch keys (P-CAP-32, P-CAP-33, § 6.5.15). A15 moves to a gate before the Phase 4 canvas, and § 6.17 records what the design shares with a blockchain and what it does not.

---

> ### How to read this document after R8
>
> This analysis is a **revision log**, not a single current statement. § 9–§ 13 are the records of R2, R3, R4, R6 and R7 and are kept exactly as written; § 14 is R8, the current word on the read path.
>
> **R8 supersedes `Mint` everywhere in the live text, and the live text was not rewritten wholesale.** Roughly forty passages in § 5–§ 8 still describe delegated minting, the `Mint` right, the A14 fallback, A11 (mint depth) and the delegated re-share mode. They are retained as the reasoning trail for R2's decision. **Read every one of them as history. The protocol has no delegation at all** (§ 14.3): a peer that passes content on shares its own Space.
>
> Where a passage is a _recommendation_ rather than reasoning — the summary at the top, § 5.3, § 5.4, § 5.5, § 6.5.2, § 6.5.4, § 6.5.13, § 6.12, § 7.1, § 7.6 and § 8 — R8 edited it directly or marked it. Everywhere else, apply the rule above.
>
> **The three things a reader most often gets wrong:**
>
> 1. `Mint` is gone, so there is no capability chain beyond an owner key. A capability's only ancestor is an owner key.
> 2. `path scope` is a **Write-only** field (§ 14.2). It is not on a Read or Fetch capability.
> 3. The chain top is **`K`**, not the Space root. See the hierarchy in § 14.1 before reading any sentence that says "verifies up to the Space root", "root-certified device key" or "the root key is the Space's identity". Devices are certified by `K`, not by `root_i`.
> 4. **A fetch carries no capability, and it checks no grant** (R6, § 14.7). The single test is the deny list in the newest head the provider holds. Passages that describe the blob gate "authorised per `(Space, hash)` from the session's capability" — § 6.5.1, § 6.5.4, § 6.5.13, § 6.12 and the § 6.5.2 verifier diagram — describe a design R8 rejects as a regression. So does the current grant check: the hash is the capability, because it cannot be computed without the Space secret.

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
2. "The rights vocabulary becomes capability-shaped: Fetch / Read / Write / Delete (and who may mint/attenuate each; Serve is implied by Fetch since R7, § 13). Map today's entitlement/ticket/grant/trust model onto it explicitly (a mapping table in the analysis)."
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
| 91    | `[User-story-91]peer-opt-out-of-destructive-operations.md` | Deferred — "Analysis-only, low priority"                                                                                                                                  | Tombstone (destructive-op) semantics on mirrors (§ 6.9).                                                                                                                                                                                                                     |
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
| Product         | Kinhive. Repository `kinhive`, a pnpm monorepo: a Rust backend plus a Ripple/TSRX web app with an Express proxy.                                                                                                                    | `README.md`, `.github/copilot-instructions.md`                                      |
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

### 4.1 Usage map — what each dependency actually does for kinhive

Paths are relative to `packages/backend/src/`.

| Component                      | Source files that use it                                                                                                                                                                                                                                 | Role in kinhive                                                                                                                                                                                                                                                                                                                                                                                                              | Gate in front of it                                                                             |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| iroh-docs 0.101.0              | 11 files: `auth.rs`, `domain/space.rs`, `fs/watcher.rs`, `handlers/join_pipeline.rs`, `handlers/peer_api.rs`, `handlers/tickets.rs`, `lib.rs`, `services/invite_service.rs`, `services/peer_service.rs`, `services/share_service.rs`, `sync/progress.rs` | Several roles. **Space identity**: `Space.id: iroh_docs::NamespaceId` (`domain/space.rs:24`). **Metadata replica**: path → hash entries. **Capability model**: Read = NamespaceId, Write = namespace secret. **DocTicket**, built by the joiner at redemption (`services/invite_service.rs:120-123`). **Live sync engine**. **Per-Space authors** (`share_service.rs:1016`). The persistent store is opened at `lib.rs:429`. | AuthHook, which defaults to `Open`, then iroh-docs' own `accept_request`                        |
| iroh-blobs 0.103.1             | 5 files: `auth.rs`, `blob_auth.rs`, `lib.rs`, `services/share_service.rs`, `sync/multi_source_download.rs`                                                                                                                                               | One `FsStore` shared by every Space (`lib.rs:424`). Content transfer and multi-source download (`share_service.rs:481`). Rebuild of the blob-share index (`share_service.rs:115`, called at `lib.rs:553`).                                                                                                                                                                                                                   | AuthHook, then `blob_auth`, which intercepts each request per hash (`blob_auth.rs:418-431`)     |
| iroh-gossip 0.101.0            | 2 files: `auth.rs`, `lib.rs`                                                                                                                                                                                                                             | Only a dependency of docs live sync (`Gossip::builder` at `lib.rs:427`, router accept at `lib.rs:484`). Kinhive subscribes to no gossip topic of its own.                                                                                                                                                                                                                                                                    | AuthHook                                                                                        |
| cedar-policy 4.14.0            | 1 file: `domain/ticket_policy.rs`                                                                                                                                                                                                                        | Ticket join constraints `MaxUses` and `ExpiresAfter`, evaluated for the single action `Join` (`ticket_policy.rs:24-35`). The policy text is **derived** from typed constraints (`store/projection_cache.rs:642`). The `Issued` event stores it as `cedar_policy: Option<String>` (`domain/ticket_reducer.rs:45`).                                                                                                            | None. Evaluation is local.                                                                      |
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

| Asset                                                         | Wire path                      | Gate                                                                | Granularity                                                         | Revocable today?                                                                                | Evidence                                                                                       |
| ------------------------------------------------------------- | ------------------------------ | ------------------------------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Space metadata: paths, hashes, sizes, timestamps, author keys | docs ALPN                      | AuthHook (`Open` admits everyone) plus knowledge of the NamespaceId | `Open`: none. `Strict`: per node, with any grant on any share.      | **No.** The id is the capability. Knowledge of it cannot be revoked.                            | `auth.rs:198-252`, `lib.rs:721-728`, `services/invite_service.rs:120-123`                      |
| Write authority                                               | docs ALPN                      | Possession of the namespace secret                                  | Per Space                                                           | **No.** A secret cannot be recalled. This is latent only because no production path exports it. | `services/share_service.rs:1245-1252`; `specs/space-identity.md` § Capability Levels (line 97) |
| Content bytes                                                 | blobs ALPN                     | `blob_auth`: Allow / DenyUnknownHash / DenyNoGrant / DenyStoreError | Per hash. A grant on **any** share that contains the hash suffices. | **Yes.** Removing the grant flips the decision.                                                 | `blob_auth.rs` ~290-333                                                                        |
| Live-sync notifications                                       | gossip ALPN                    | AuthHook                                                            | Per node                                                            | Same as docs                                                                                    | `auth.rs:40`                                                                                   |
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
| F1  | High (upstream, **unreleased fix**) | **Cross-namespace metadata disclosure in iroh-docs 0.101.0.** All namespaces share one records table, and the bounds of a remote `RangeItem` are not clamped to the session's namespace. The upstream fix describes the impact as "a peer holding a legitimate ticket for **one** document can read **every** document on the node — namespace ids, author keys, full record keys, timestamps, content lengths, content hashes and both signatures".<br/><br/>In kinhive the record keys are relative file paths (TB-DOC-KEY), so one Space's invitee learns the file tree of every Space on the node. It also learns every per-Space author key, which defeats the privacy model of `specs/space-identity.md` (line 73), and every NamespaceId, which by F2 is a read capability.<br/><br/>Content bytes stay protected by `blob_auth` (`DenyNoGrant`). Leaked hashes do allow confirming a guessed file (inference).                                                                                                                          | n0-computer/iroh-docs#117 (merged 2026-08-19), plus #119 (bounds API). The latest release is still v0.101.0 (2026-06-15). The issue is already public (holon-technologies/iroh#24). Main `8cfeacb` still declares 0.101.0 with `iroh = "1"`, `iroh-blobs = "0.103"` and `iroh-gossip = "0.101.0"`, so a git patch is dependency-compatible. |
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
| 6   | Gates are bolted around crates               | docs has no per-peer or per-namespace authorization. AuthHook works per node. `blob_auth` intercepts through `EventMask` and depends on upstream mask semantics that needed a fix (n0-computer/iroh-blobs#270, released in 0.103.1). | `auth.rs:198-252`, `blob_auth.rs:418-431`                                                                      | B, D. The protocol itself is the gate.                    |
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
| `docs/e2e-sync-flow-diagram.md` lines 50, 158, 358 and 62, 267, 472 | ALPN `entitlement-claim:0`; a 6 s sync interval                                                                                                                                                                                               | `/kinhive/entitlement-claim/1` (`entitlement_claim.rs:49`); 3 s (`config.rs:149`)                                        |
| Older doc index → `spec/design-principles.md`                       | Normative design principles                                                                                                                                                                                                                   | The file does not exist (§ 7.6)                                                                                          |

---

## 5. Domain Concepts

### 5.1 Reuse — concepts that survive every candidate

- **Space**: a file, folder or drive shared as one unit (R8, § 14.2). The product concept stays the same. Only its identity changes, from `iroh_docs::NamespaceId` to **`K`**, a random identity key certified by a seed-derived root (R8, § 14.1) — **not** a root public key, under B, C and D.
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

| Concept                                  | Definition                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Capability (cap)                         | An owner-rooted, holder-bound, attenuable token, signed by an owner key (`K`, or a member device key chained to it). `Mint` is removed (R8, § 14.3), so no holder ever signs one. Fields: version, space anchor, issuer, holder NodeId, rights, path scope (Write only), not-before and expiry, an optional create-only caveat reserved and unminted, cap id, parent cap id, signature. Caveats are fixed; there is no Datalog. See § 14 for the settled shape. |
| Right                                    | One of Discover, Fetch, Read, Write, Store. `Serve` is implied by Fetch (R7, P-CAP-14); `Mint` is **removed** (R8, § 14.3). The rights table in § 5.5 is authoritative.                                                                                                                                                                                                                                                                                         |
| Holder                                   | The NodeId a capability is bound to. It must equal the TLS-authenticated peer of the session that presents the capability.                                                                                                                                                                                                                                                                                                                                      |
| Owner seed / `root_i` / `K` / device key | **Rewritten in R8 (§ 14.1).** `K` is the Space's identity (random, public); `root_i` is derived from the owner seed and only certifies `K`; `K` certifies device keys, and a term-certified device signs heads and grants. `S`, a group signing key, is **deferred** with the replica. _Previously, a two-level shape where_ the root key is the long-term Space identity and signing root.                                                                     |
| Epoch and epoch key                      | The symmetric key that encrypts the manifest for one epoch. It rotates when a Read holder is revoked.                                                                                                                                                                                                                                                                                                                                                           |
| Content key                              | The key of one file version, used for chunked AEAD encryption. It is stored inside the encrypted manifest entry.                                                                                                                                                                                                                                                                                                                                                |
| Manifest                                 | The Space's state: a paged, encrypted, Merkle-rooted snapshot. Its **signed head** is {space, term, epoch, seq, root, prev, timestamp, **denied**, envelopes?}, where `denied` is the byte-plane serving hint checked against the requester under the R6 rule (§ 14.7) and a per-Space keyed-hash projection of the deny list (R9), and `envelopes` is optional (K2, § 6.5.4); the term comes from the sequencer's term certificate (P-CAP-17).                 |
| WriteOp                                  | A signed write request naming, for every path it touches, the version the writer last saw. The owner sequences it or rejects it.                                                                                                                                                                                                                                                                                                                                |
| Storage contract                         | A Store capability minted by a provider: quota, duration and audit terms over the provider's own disk.                                                                                                                                                                                                                                                                                                                                                          |
| Deny list                                | Revoked capability ids, **plus the NodeId projection the fetch gate needs (R8, § 14.7)**. The two registers are different and are carried separately: a grant verifier uses capability ids, a provider deciding a fetch uses NodeIds, and the sequencer derives the second from the first.                                                                                                                                                                      |
| Revocation notice                        | An optional signed list of revoked capability ids that the owner pushes to third-party verifiers.                                                                                                                                                                                                                                                                                                                                                               |
| Possession audit                         | The owner, or a delegate it trusts, requests random verified byte ranges to check that a provider still holds the ciphertext.                                                                                                                                                                                                                                                                                                                                   |
| Key release                              | Delivery of a wrapped epoch key to a Read holder, over a session bound to that holder, by a non-revoked owner device in standing (P-CAP-19).                                                                                                                                                                                                                                                                                                                    |
| Re-share mode                            | Chosen per share by a re-sharer: **isolated** (default; the re-sharer shares its own Space and reveals nothing about the origin) or **delegated mint** — **withdrawn in R8 (§ 14.3)**, so only the isolated mode exists: a peer that passes content on shares its own Space. _Previously:_ the delegated mode let a Mint holder mint on the origin Space, origin-revealing by design (§ 6.5.13).                                                                |
| Knock token                              | A rotating token that a connecting peer must present before the node answers at all. Without it the node stays silent. At tier T2 it derives from a live Fetch or Serve capability (§ 6.5.12).                                                                                                                                                                                                                                                                  |
| Term certificate                         | A single-use certificate, signed by the Space root, that names the one owner device allowed to sequence and a term higher than any earlier one. It is held under a bounded lease, and every head carries its term (P-CAP-17, § 6.5.5).                                                                                                                                                                                                                          |
| Owner-device standing                    | The sequencer's record that an owner device has made authenticated contact within the standing window; the live-term holder is always in standing. Losing it stops mint sequencing, epoch-key delivery and liveness-receipt acceptance until the owner re-admits the device (P-CAP-19, P-CAP-30).                                                                                                                                                               |
| Grant log                                | The owner-signed record of every mint, carried in the head log. Owner devices check presented capabilities against it; whether third-party verifiers must check it too is open (§ 6.5.15, § 7.7).                                                                                                                                                                                                                                                               |
| Acceptance lease                         | A holder-signed local record of continuing consent to one grant, refreshed at a holder-configured interval. When it lapses, the holder drops the grant, which is not revocation (P-CAP-15, P-CAP-16, § 6.5.14).                                                                                                                                                                                                                                                 |
| Liveness receipt                         | A short signed statement from any owner device that a capability is not denied and is recorded in the grant log. It refreshes acceptance leases and is the same object as rung L2 of chain privacy (§ 6.5.14, § 6.5.16).                                                                                                                                                                                                                                        |
| Fallback capability                      | A dormant capability on a Space owned by a re-sharer, issued alongside a delegated mint when the re-sharer opts in. It activates, signed by the re-sharer, when the delegated chain is revoked (P-CAP-21, § 6.5.13).                                                                                                                                                                                                                                            |
| Grant line                               | The durable identity of one grant: a line id carried by every window, a cycle number, an optional predecessor link and a renewal policy (`perpetual` or `until <date>`). The line is not a stored record; its state is derived from its windows and the deny list (P-CAP-24…P-CAP-29, § 6.5.17).                                                                                                                                                                |
| Capability window                        | One signed capability with a finite validity. Nothing is ever issued without an expiry, so a "perpetual" grant is a line that keeps issuing windows, never a token that does not die (P-CAP-24, § 6.5.17).                                                                                                                                                                                                                                                      |
| Dormancy and extension                   | A line is dormant when its last window has expired and no successor arrived within the grace period. Extension is an explicit owner action that issues a new window carrying a holder-signed nonce and a `resumed` marker (P-CAP-26, P-CAP-27).                                                                                                                                                                                                                 |
| Recovery kit                             | The root seed plus a snapshot of the key service sealed under a key derived from the seed. It restores authority and, unlike the seed alone, also the content keys after total device loss (P-CAP-33, § 6.5.15).                                                                                                                                                                                                                                                |

### 5.4 Proposed business rules (not normative until promoted into `specs/`)

| ID       | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| P-CAP-01 | Authority originates only at owner keys: `K`, the Space's identity key, or a device key certified by `K` and, for heads, holding a term. **R8 (§ 14.1) removes the `S` layer** with the replica, so a device key is the only kind of key below `K` in v1. Only an owner key may bind a capability to a new holder: **the Mint right is removed (R8)**, because sharing is always between two peers and no holder ever binds a capability for a third.                                                                                                                                                                                                                                                                                                                                                                                      |
| P-CAP-02 | A capability is valid only when its holder presents it, i.e. the holder NodeId equals the authenticated TLS peer of the session.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| P-CAP-03 | Attenuation is monotone: a derived capability's rights, path scope (when present — Write only) and validity window are subsets of its parent's. With `Mint` removed the only derivation left is the owner re-minting its own line, so this constrains the owner, not a delegate.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| P-CAP-04 | **Superseded by R8.** A non-owner holder never binds authority for another holder: the Mint right is removed. A peer that wants to pass content on shares **its own** Space instead (§ 6.5.13), which needs no delegation and reveals nothing about the origin. P-CAP-03 (monotone attenuation) is retained for the owner's own re-minting.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| P-CAP-05 | Read is the only right that causes key release. Fetch, Store and Mint never receive key material.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| P-CAP-06 | Capabilities held by third parties (Fetch) have a finite expiry and are renewed by the owner. Revoking them means not renewing them, plus a deny-list entry wherever the owner verifies.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| P-CAP-07 | Revoking a Read holder rotates the epoch for future state (lazy revocation). Eagerly re-encrypting past content is an explicit, separate owner action.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| P-CAP-08 | Every verification failure is a denial without payload (fail-closed). A peer cannot tell "unknown Space" apart from "not authorised".                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| P-CAP-09 | The Space ALPN decides before it sends any payload: no head, no manifest page and no blob byte goes out before the decision.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| P-CAP-10 | A provider mints a Store capability over its own disk. It lets the owner place bytes there and grants no right over the Space.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| P-CAP-11 | The owner checks a writer's capability when sequencing a write, not when the write was created, so revocation applies at once to new operations.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| P-CAP-12 | Mint rules (policy) live on the owner and are never transmitted. A delegated minter's own rules stay local to it in the same way; only the minted capabilities travel.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| P-CAP-13 | **Narrowed by R8.** With the Mint right removed there is no delegated chain, so a capability's only ancestor is an owner key. A capability still records its issuer, and revoking an owner device still cascades to everything that device signed. An issuer may revoke what it issued; the owner may revoke any capability in the Space.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| P-CAP-14 | **Serve is implied by Fetch, and therefore by Read.** Any holder of the ciphertext may re-offer it to other capability holders of the same Space; no separate Serve grant exists. Read implies Fetch, so a reader may serve too. Whether a holder actually serves is its own activation toggle, so a node appears in a Space's provider set only while its holder has serving activated. Discovery and cache records may outlive a deactivation. Serving one's own copy outside the Space is out of scope.                                                                                                                                                                                                                                                                                                                                 |
| P-CAP-15 | A holder keeps an accepted grant in use only under a holder-signed local acceptance lease. The holder configures the refresh interval (default between 7 and 30 days) and a grace period. A refresh is a signed liveness receipt from any owner device of the Space, which checks the deny list and the grant log. When the grace period ends without a receipt, the holder stops using, serving and renewing the grant and prunes the lease. A frozen Space carries no lease and no renewal at all: its grant is a termless receipt. The lapse does not delete the synced copy: freeing that storage is the holder's own decision.                                                                                                                                                                                                        |
| P-CAP-16 | Dropping a lease is not revocation. It adds no deny-list entry and changes nothing for the issuer or any other holder; revocation authority stays on the granting side. A refresh refused because the capability or an ancestor is denied ends the grant at once.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| P-CAP-17 | One owner device sequences a Space at a time, under a term certificate signed by the Space root. The certificate names the device and a term higher than any earlier one, and the device holds it under a bounded lease (for example 30 seconds). Every head carries its term, and verifiers reject heads whose term is lower than the highest they have seen. A term certificate is bound to one device but is not consumed by a lease lapse: after the lease and the clock-skew allowance have run out, the same device may resume its term unless it has seen a higher one. Sequencing on a different device always needs a new certificate, so a restart or a reboot costs no ceremony. The certificate format reserves an optional device set, unused today, so that automatic handover can be adopted later without a format change. |
| P-CAP-18 | Every write operation carries its writer's signature, which the log keeps. The head signature orders operations but never replaces the writer's, so re-sequencing under a new term, or a later consensus layer, never invalidates it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| P-CAP-19 | Key release is performed by a non-revoked owner device in standing that holds the current epoch key; the device holding the live term is always in standing. It is never obtainable through Mint. K1 refuses a window whose issuing device is revoked or out of standing on the releasing device's record.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| P-CAP-20 | A device is retired by re-minting its live grants, found through the grant log, from a surviving owner device first, and only then revoking its certificate. Revoking first cascades (P-CAP-13) to every grant the device ever issued. Under suspected compromise, revoke first (§ 6.5.15).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| P-CAP-21 | **Moot since R8 (§ 14.3): the A14 fallback depends on a delegated chain, and there is none.** _Previously:_ the A14 fallback is an opt-in that a re-sharer chooses when it mints on the origin Space by delegation. It stays dormant until the re-sharer signs its activation after the delegated chain is revoked, and the activation is recorded. It carries Read-family rights only (Read and the Fetch it implies), on a Space the re-sharer owns, frozen at the revocation instant, and grants nothing the re-sharer did not hold.                                                                                                                                                                                                                                                                                                    |
| P-CAP-22 | **Narrowed in R8:** with no delegation the only "descendants" of a revoked key are the capabilities issued by a revoked **device**, which P-CAP-13 already cascades to. _Previously, in full:_ a deny-list entry is pruned once every descendant capability has expired: at the revoked capability's expiry plus the allowed clock skew, because every descendant's window is a subset of its parent's (P-CAP-03). No capability is issued without an expiry (P-CAP-24), so every entry qualifies.                                                                                                                                                                                                                                                                                                                                         |
| P-CAP-23 | An epoch key is retained while content sequenced under that epoch exists, and is destroyed by purge (crypto-shredding).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| P-CAP-24 | No capability is ever issued without an expiry. The maximum window is three months by default, configurable per Space and per grant between 7 days and 12 months, and never above the protocol maximum of 12 months. "No expiry" is a policy of the grant line, never a token without a window (A17, § 6.5.17).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| P-CAP-25 | A grant is a line: a stable line id carried by every window, a cycle number and an optional predecessor link, and a renewal policy of `perpetual` or `until <date>`. Renewal issues a new window in the same line, automatically on any authenticated contact with an owner device and proactively after two thirds of the window. While contact exists the holder takes no action.                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| P-CAP-26 | A line is dormant when its last window has expired and no successor was issued within the configured grace period. Dormancy is not revocation: there is no deny-list entry, the holder stops using, serving and renewing the grant and drops the acceptance lease (the mirrored bytes stay; freeing them is the holder's own decision), and the owner's app offers an extension.                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| P-CAP-27 | Extending a dormant line takes the owner's explicit action and the holder's consent: the new window carries the last expired cycle, a holder-signed nonce and a `resumed` marker, and the extension is recorded as an event. A closed line is never extended (P-CAP-28).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| P-CAP-28 | Revoking a grant closes its line. The deny-list entry names the line id, and a verifier rejects any window whose line id, capability id or ancestor id is listed. No further window can be issued for a closed line, so the entry is pruned once the last issued window has expired (P-CAP-22). A closed line never reopens.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| P-CAP-29 | No grant state is stored. `active`, `dormant` and `closed` are derived from the windows and the deny list. Expired windows are kept for a configured retention (90 days by default) so that the extension path and the audit still work, then archived out of the hot state; after retention the line is forgotten and only a fresh grant replaces it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| P-CAP-30 | The current sequencer records each owner device's last authenticated contact. A device silent for longer than the standing window (default: the maximum window) loses standing. The sequencer then stops sequencing its mint records, delivering epoch keys to it and accepting its liveness receipts, until the owner re-admits it on the sequencer, which is an event. No non-sequencer device confers standing. Revoking an owner device rotates the epoch.                                                                                                                                                                                                                                                                                                                                                                             |
| P-CAP-31 | A certificate for an owner device does not expire; it is revoked explicitly. The trade-off is recorded: fewer root ceremonies, and a stolen certificate lives until it is revoked, bounded only by the maximum window of what it can mint.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| P-CAP-32 | **Rewritten in R8 (§ 14.1): one ceremony, not one per Space.** The _owner seed_ is held on no online device and lives on a single offline medium; each Space's `root_i` is derived from it, so adding a Space needs no new ceremony. _Previously:_ the Space root key is held on no online device. By default it lives on a single offline medium and is used only in a ceremony: certifying a device or certifying a term. A split root (k-of-n) and a hardware key are recorded as future options and are not planned. Losing the medium is survivable while a certified device remains, but it freezes device onboarding and term changes.                                                                                                                                                                                              |
| P-CAP-33 | **Rewritten in R8 (§ 14.1): the kit is per owner, not per Space.** One kit holds the owner seed plus the key-service snapshots of every Space, each sealed under a key derived from that Space's secret. _Previously, per Space:_ the Space recovery kit is the root seed plus a snapshot of the key service, sealed under a key derived from the seed. Recovery is a ceremony: a new device is certified with the seed, the snapshot is opened and the epoch keys restored. The kit is permanent, cannot be regenerated, and is never revocable.                                                                                                                                                                                                                                                                                          |

**Proposals, not rules (R4).** These stay proposals until their decisions are made: a mint-depth cap (A11, deferred behind A6, § 10.12) and a mandatory grant-log check at every verifier (pending prototype 16 and trigger 10, § 6.5.15). Device-certificate and key-release-role lifetimes, open in R3, are settled in R4 (P-CAP-30, P-CAP-31, § 6.5.15); a split root stays an unplanned option (P-CAP-32).

### 5.5 Rights vocabulary (P1 + P3)

| Right    | Meaning                                                                                                                                                                                                                            | Implies                                            | Minted by                                         | Typical holder                        | Receives keys?                                   | Nearest concept today                           |
| -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- | ------------------------------------------------- | ------------------------------------- | ------------------------------------------------ | ----------------------------------------------- |
| Fetch    | Pull the Space's ciphertext blobs and encrypted manifest pages. Implies Serve, because re-offering bytes needs no key (P-CAP-14)                                                                                                   | Serve                                              | Owner                                             | Backup peer, reader                   | No                                               | Read, which today also delivers plaintext       |
| Serve    | Re-offer held ciphertext to other capability holders and announce as a provider, once the holder activates serving. **Not a separate right since R7**: implied by Fetch, hence by Read (P-CAP-14)                                  | — (a consequence of Fetch, not a right of its own) | Nothing to mint; it follows from Fetch (P-CAP-14) | Mirror, storage provider, backup peer | No                                               | `can_sync_from` trust plus content-announce     |
| Read     | Key release: receive epoch keys and decrypt. **Carries no path scope since R8**: one epoch key opens every content key, so a scoped read grant would be an unenforceable promise (see § 14).                                       | Fetch                                              | Owner                                             | Reader                                | **Yes**                                          | Read                                            |
| Write    | Submit WriteOps within a path scope, including the tombstone that removes an entry. Inside that scope Write is destructive (it can overwrite with empty content); an optional create-only caveat narrows it to new paths (§ 6.5.5) | —                                                  | Owner                                             | Collaborator                          | Yes: a Write grant is minted together with Read. | The Write label; the namespace secret           |
| Store    | Place bytes on a provider's disk, up to a quota and for a duration                                                                                                                                                                 | —                                                  | **Provider**, over its own disk                   | Owner                                 | No                                               | None. `02-backup-space-design.md` plans quotas. |
| Discover | See that a Space exists and ask for access (catalog)                                                                                                                                                                               | —                                                  | Owner                                             | Trusted peer                          | No                                               | `can_discover`                                  |

**`Mint` is removed (R8, § 14.3).** The row that stood here described delegated minting; it is gone from the vocabulary, because a peer that wants to pass content on shares its own Space instead (§ 6.5.13). A holder never binds authority for a third party. The paragraphs below that explain Mint's mechanics are retained as the reasoning trail for R2's decision, not as a specification.

_Previously:_ Mint is the only way Space authority passes beyond an owner key, and it only ever narrows. Every minted capability names its parent, so revoking a Mint capability revokes everything minted under it (P-CAP-13). Mint is not attached to grants for third parties such as storage providers and backup or mirror peers (Fetch or Serve only), because brief consequence 4 says they must not be able to grant anything.

**Serve (A2, re-decided in R7).** Serve is implied by Fetch, and Read implies Fetch, so every reader may serve. R3 minted Serve separately to keep a reader from becoming a visible provider, but the visibility it was protecting is already controlled by the holder-side activation toggle: a node joins the Space's provider set, and becomes visible as a provider, only while its holder has serving activated. A separate grant therefore bought no privacy, only an extra right to mint, attenuate and revoke. Serving is now a consequence of Read plus the holder's own switch, unconditionally: the owner cannot forbid serving on a Read grant, and a storage pool controls its provider set through the Store contract it mints over its own disk rather than through a narrower read grant. Discovery and cache records may outlive a deactivation (§ 7.9). A holder that serves its own copy outside the Space is beyond the protocol's control and out of scope (P-CAP-14).

**Roles versus rights (R4).** Two powers are not rights of the vocabulary and are never handed out as grants: sequencing (a term certificate, one device at a time) and key release (owner-device standing, which the sequencer records and which never comes from Mint). Device certificates, sequencing and key release therefore compose independently: one device may hold any combination of them, and the root itself is a key on an offline medium rather than a role a device holds (§ 6.5.15).

```mermaid
flowchart LR
  OWNER["Owner keys<br/>K and devices"]
  PROVIDER["Storage provider<br/>owns its disk"]
  FETCH["Fetch<br/>pull ciphertext"]
  SERVE["Serve<br/>re-offer ciphertext"]
  READ["Read<br/>key release"]
  WRITE["Write<br/>path-scoped ops"]
  DISCOVER["Discover<br/>catalog entry"]
  STORE["Store<br/>quota on provider disk"]
  OWNER -->|mints| FETCH
  OWNER -->|mints| READ
  OWNER -->|mints| WRITE
  OWNER -->|mints| DISCOVER
  PROVIDER -->|mints to the owner| STORE
  FETCH -.->|implies| SERVE
  READ -.->|implies| FETCH
```

### 5.6 Mapping today's model onto each candidate

A = keep and consolidate; A+ = A with an E2EE overlay and a forked per-namespace gate; B = own protocol with ACL authority; C2 = Willow data model and Meadowcap with kinhive's own sync; D = capability-native Space Protocol (confirmed in R3).

| Today                                                                                | A / A+                                                                                                           | B                                                             | C2                                                       | D                                                                                                                                                                                                                    |
| ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Invite (`space_id`, `entitlement_id`, `source_nodes`)                                | Unchanged. A+ adds a wrapped key for Read joiners.                                                               | Claim adds an ACL entry                                       | Claim issues a Meadowcap capability                      | A one-time mint authorisation, claimed on the Space ALPN. The capability is minted to the claimant's NodeId.                                                                                                         |
| Ticket (`Issued`: constraints, expiry, max uses)                                     | Unchanged                                                                                                        | ACL template                                                  | Capability template                                      | Mint authorisation (rights plus caveats)                                                                                                                                                                             |
| Entitlement                                                                          | Unchanged                                                                                                        | ACL membership record                                         | Record of issued capabilities                            | Mint record plus bound capability ids. A cascade revokes them.                                                                                                                                                       |
| PeerGrant Read                                                                       | NamespaceId bearer, plus a key in A+                                                                             | ACL Read entry                                                | Read capability plus a payload key delivered out of band | {Fetch, Read}                                                                                                                                                                                                        |
| PeerGrant Write                                                                      | Namespace secret (unrevocable)                                                                                   | ACL Write entry; owner-sequenced W1                           | Write capability, bounded in time                        | {Fetch, Read, Write}; W1                                                                                                                                                                                             |
| TrustCaps `can_sync_from`                                                            | Unchanged trust edge                                                                                             | ACL Serve entry replicated to the provider                    | Provider holds a read capability without the payload key | Fetch implies Serve (P-CAP-14); serving is activated by the holder                                                                                                                                                   |
| `can_discover`                                                                       | Unchanged                                                                                                        | ACL Discover entry                                            | Outside Willow's scope                                   | Discover                                                                                                                                                                                                             |
| `can_announce_to`                                                                    | Unchanged                                                                                                        | Subscription ACL                                              | Outside Willow's scope                                   | Subscription: the owner pushes heads to holders                                                                                                                                                                      |
| Wildcard `*` trust                                                                   | Unchanged                                                                                                        | ACL wildcard                                                  | No equivalent                                            | An owner-local auto-mint rule. There is never a bearer wildcard on the wire.                                                                                                                                         |
| Namespace secret                                                                     | Kept                                                                                                             | Eliminated (owner signing key)                                | Owned-namespace keypair                                  | Eliminated. The Space root key never leaves the offline medium and never sits on an online device.                                                                                                                   |
| NamespaceId acting as Read                                                           | Kept (bearer)                                                                                                    | Eliminated                                                    | Eliminated                                               | Eliminated                                                                                                                                                                                                           |
| Peer whitelist (AuthHook)                                                            | Kept; A+ makes `Strict` the default                                                                              | Derived from the ACL                                          | Derived from capabilities                                | Derived from live capabilities; a coarse pre-filter only                                                                                                                                                             |
| `blob_auth` per hash                                                                 | Kept                                                                                                             | Per (Space, hash) via the ACL                                 | Per payload via capabilities                             | Per (Space, hash), bound to the session's capability. Ciphertext only.                                                                                                                                               |
| content-announce                                                                     | Kept                                                                                                             | Checked against the ACL                                       | Handled inside Willow sync                               | The announcement must prove a Serve capability                                                                                                                                                                       |
| trust-announce                                                                       | Kept                                                                                                             | Replaced by ACL replication                                   | Not needed                                               | Retired                                                                                                                                                                                                              |
| Cedar (`Join` only)                                                                  | Kept                                                                                                             | Engine on the request path (Join, Fetch, Read, Write)         | Removed, or kept as mint policy                          | Reduced to an owner-local mint policy. Deleted at Phase 5 by default (§ 6.10).                                                                                                                                       |
| Story 97 groups                                                                      | Grant targets                                                                                                    | ACL groups                                                    | Capability recipients                                    | Mint target sets                                                                                                                                                                                                     |
| Story 98 catalog                                                                     | New ALPN                                                                                                         | ACL-filtered catalog                                          | No equivalent                                            | Derived from Discover capabilities on the Space ALPN                                                                                                                                                                 |
| Story 99 availability                                                                | Providers holding plaintext                                                                                      | Providers with a replicated ACL                               | Willow replicas                                          | Serve follows from Fetch, so a provider needs no extra grant; the holder activates serving, a Store contract with a retention policy bounds it, and its acceptance lease bounds the horizon (§ 6.5.14)               |
| Story 17 backup                                                                      | Not expressible (plaintext); A+ bearer-only                                                                      | ACL Fetch plus Store                                          | Read capability without the payload key                  | {Fetch, Serve} plus Store, never Read                                                                                                                                                                                |
| `space_authors` (per-Space author ids)                                               | Kept                                                                                                             | Removed                                                       | Per-Space user keys                                      | Removed. Writers are identified by NodeId and capability id.                                                                                                                                                         |
| Re-share by a joiner — isolated (Story 79; undecided today)                          | B re-publishes into a B-owned namespace (the transitive-reshare analysis's Candidate D); content stays plaintext | B shares its own Space with its own ACL                       | B shares its own owned namespace                         | Isolated re-share: B shares its own Space `S_B`, re-keyed and re-encrypted. Nothing about A is revealed (§ 6.5.13). C serves `S_B` only if it holds Fetch on it and activates serving (P-CAP-14).                    |
| Re-share by a joiner — delegated (not possible today; only the owner issues tickets) | Only by passing on the bearer NamespaceId                                                                        | An ACL delegation entry, which is still a replicated decision | Native Meadowcap delegation, open to every holder        | Opt-in Mint right on `S_A`, chain-revocable and origin-revealing by design, with an optional A14 fallback to a Space the re-sharer owns (§ 6.5.13). C serves only if it holds Fetch and activates serving (P-CAP-14) |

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

- Replace iroh-docs and iroh-gossip with kinhive's own Space protocol on its own ALPN: an owner-signed manifest log with heads, subscription and push, and snapshot fetch.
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

### 6.4 Candidate C — Willow (iroh-willow, or willow25 with Meadowcap plus kinhive's own sync)

**Shape.** Adopt the Willow data model and the Meadowcap capability system:

- The Willow data model is **Final**: namespaces, subspaces, paths and timestamps, with newer writes replacing older ones and prefix pruning.
- Meadowcap is **Final** (21.11.2025): owned and communal namespaces, capabilities scoped to areas (subspace, path prefix, time range), read and write split.

There are three ways to get it:

- **C1 — iroh-willow as published.** The `main` manifest of n0-computer/iroh-willow declares version 0.28.0, edition 2021, rust-version 1.77, `iroh = 0.34.0`, and iroh-blobs from the git branch `matheus23/verified-streams`. The repository is not archived. Its last push was on 2026-08-31, and its most recent commits are dependency bumps (2026-04-27, 2026-04-07, 2026-02-10). The crate on crates.io is 0.0.1 (2025-02-07). It cannot link against iroh 1.x without a port.
- **C2 — willow25 plus kinhive's own sync.** willow25 0.7.9 (2026-08-27) implements the data model and Meadowcap. The Willow Rust page announces storage and the Drop Format "over the coming weeks" and lists no sync. Confidential Sync is still a **Proposal**. Kinhive would write a WGPS-like sync, with or without the confidential extensions, on iroh 1.x.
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
- **Key management is entirely kinhive's job.** Epochs, key release and contracts must be built either way, so Willow saves only the capability format and the data model.
- **Revocation is time-bounded only.** Meadowcap has no deny-list concept, and write revocation leaves a backdating window (inference).
- **Holders can delegate.** Any Meadowcap holder can extend its capability, attenuated, to another key. P1 permits delegation within the holder's own attenuation. Invariant 1 ("Permissions must NEVER propagate peer-to-peer") does not. Enforcing Invariant 1 needs a kinhive-specific verifier profile ("every delegation must be signed by an owner key"). Since R2, D has an opt-in Mint right (§ 6.5.2), so delegation as such no longer separates C2 from D. What remains is that Meadowcap delegation is open to every holder and ends only by expiry, while D's Mint is off by default and chain-revocable (§ 9.4).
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

**Verdict.** Watch and prototype, but do not adopt now. The disqualifying gap is not the model; it is the missing, unproven sync and confidential-sync layer that kinhive would have to write anyway. That layer is a larger and riskier own-protocol than D's, and it comes with weaker revocation. D deliberately keeps its shapes Willow-compatible:

- byte-segment paths;
- caveats shaped like areas (path prefix plus validity window plus rights);
- Ed25519 identities.

So if willow25 or iroh-willow ships sync on iroh 1.x and Confidential Sync becomes Final (falsification trigger 5, § 6.14), moving to C costs a format migration, not a redesign. Whether Willow'25 uses Ed25519 keys compatible with iroh NodeIds is unverified (§ 7.7).

### 6.5 Candidate D — Capability-native Space Protocol (confirmed in R3)

#### 6.5.1 Shape

D is a disruptive option: it changes the identity, authority and encryption model of a Space.

**Components:**

- **A new workspace crate, `kinhive-protocol`**, with no dependency on the app's HTTP or storage layers. It contains:
  - capability minting and verification;
  - the **manifest log** (owner sequencer, signed heads, paged encrypted snapshot);
  - the **key service** (epochs, wrapping, release);
  - a **Space ALPN session** that handles subscribe, head and page fetch, key release, write submission and catalog. Its ALPN name, for example `/kinhive/space/1`, is a proposal.
  - a **blob gate** that decides a blob fetch. **It carries no capability, and it checks no grant** (§ 14.7): the rule is _serve unless the requester's NodeId is on the deny list of the newest head held_, identical for the owner, a Fetch holder serving onwards, a former holder and (later) a replica member. The hash is the capability, because a peer cannot name a hash from a Space it is not a member of. Today's gate instead allows when any share referencing the hash has a grant for that peer (`blob_auth.rs:342-358`); that check is what § 14.7 removes, and the deny list is what replaces it.
- **iroh-blobs** stays as a ciphertext-only transport. Push stays disabled, as today (`blob_auth.rs:428`).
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
- **Neutral naming in the public API:** "Space" becomes a neutral term such as collection or namespace; kinhive's product terms stay in the app.
- **Versioned wire formats:** tokens, heads, pages and session messages each carry a version.
- **A standalone spec document** describes the wire protocol independently of the code. It doubles as the vehicle for upstream engagement (§ 6.15).
- **No publication or promotion before a second real consumer exists**, and no stability promises before then. Inside the workspace the split is already justified, because the backend is the crate's library consumer (§ 2.2). Publishing beyond kinhive waits for the same condition applied outside the project.

#### 6.5.2 Capabilities

> **Superseded in part by R8 (§ 14).** Every passage in this subsection that presents `Mint`, delegated minting, `path scope` on a Read or Fetch capability, or a chain that "verifies up to the Space root" is superseded: `Mint` is removed (§ 14.3), `path scope` survives only for Write and Delete (§ 14.2), and the chain top is `K`, not the root (§ 14.1). Read the subsection as the reasoning trail for the capability model; take the settled shape from § 14. (P1)

**Token.** A capability carries:

- version;
- space anchor;
- issuer (an owner device key, or a holder with Mint);
- holder (a NodeId);
- rights (a subset of Fetch, Serve, Read, Write, Discover, Mint);
- path scope (a set of byte-segment prefixes);
- an optional create-only caveat on Write, reserved and unminted (§ 6.5.5);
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
- **Invariant 1.** Delegated minting conflicts with the literal wording "Permissions must NEVER propagate peer-to-peer". It keeps the invariant's intent under the restatement adopted by the owner in R3 (§ 10.1): authority originates only at owner keys and is only ever attenuated, delegation never amplifies authority, and revocation authority stays on the granting side. With Mint off, which is the default, authority never propagates peer to peer, exactly as before R2.
- **HA cluster management.** A multi-device owner (root-certified device keys, A4) plus delegated Mint for cluster members is "sharing the ability to mint". Mint records and chain audit keep every delegation attributable: who minted what, to whom, under which parent. Since R3 (A4, § 10.5), the cluster has one sequencer at a time, under root-signed term certificates and a bounded lease (P-CAP-17). Key release is performed by a non-revoked owner device in standing (P-CAP-19), and write operations are signed by their writers (P-CAP-18), so a later Raft-style failover (b1) changes only who authorises the head signer (§ 6.5.5).
- **Re-sharing.** Delegated minting is the origin-revealing re-share mode. The default isolated re-share needs no Mint at all (§ 6.5.13).
- **Mint depth (A11, deferred behind A6).** Check 1 needs every parent link, so a downstream holder's chain carries every minter above it, and an intermediate minter's identity travels onward to every verifier that the holders below it contact. Until the receipt or ZK rungs of A6 land (§ 6.5.16), a depth cap is the only cheap control over that. The pending choice is a per-grant mint depth with a default of 2, a global cap, or no cap; none is adopted. Mint stays off by default, and where the owner grants it, chains stay as R2 left them: attenuated at every link, revocable by chain and not depth-limited (§ 10.12).
- **A destroyed device.** Verification never contacts the issuing device, so an owner device that is destroyed or lost while its certificate stays unrevoked remains a dormant minting authority, indistinguishable from a live one. § 6.5.15 sets out the protections that do not depend on revocation, and the retirement rule (P-CAP-20).
- **Co-ownership (A15, deferred to a gate).** Co-ownership between people is not modelled: a Space has one root owner with several certified devices. True co-ownership would need a threshold root (MPC or Shamir secret sharing), which is new design work. The owner deferred the analysis in R4 to a gate **before the Phase 4 canvas**, because Phase 4 re-identifies Spaces and so fixes the root model (§ 7.1, § 11).

**Format options.**

| Option                     | Status                             | Assessment                                                                                                                                                                                    |
| -------------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Own minimal format         | Recommended                        | Postcard-encoded, fixed caveats                                                                                                                                                               |
| biscuit-auth 6.0.0         | Fallback (falsification trigger 6) | Offline attenuation by appended blocks, Datalog checks, revocation ids. Bearer by default, so holder binding needs a check against the TLS peer, and the whole chain is visible to verifiers. |
| Meadowcap through willow25 | Prototype only                     | —                                                                                                                                                                                             |
| UCAN                       | Rejected                           | The crate `ucan` is at 0.7.0-alpha.1 (2023) and `rs-ucan` is not on crates.io.                                                                                                                |

```mermaid
flowchart LR
  ROOT["Space root key<br/>offline medium only"]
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

- **The owner sequences.** The active owner device gives each change to a Space the next sequence number and signs a head under its term certificate (§ 6.5.5): {space, term, epoch, seq, root, prev, timestamp}. This settles conflicts at sequencing time (§ 6.5.5) instead of through timestamp last-writer-wins across authors (pain 8).
- **State is a paged, Merkle-rooted snapshot.** Each entry holds:
  - the path (encrypted);
  - the file metadata;
  - the content hash list;
  - the per-version content key.

  Pages are encrypted with the epoch key using deterministic SIV-style encryption, so a page that did not change keeps the same ciphertext and hash within an epoch. Readers and providers compare Merkle roots and fetch only changed pages. Pages are blobs, so providers store and serve them like content.

- **Deletes are implicit.** An entry is deleted when it is absent from the next snapshot. Tombstone metadata for Story 91 opt-out lives in the decrypted layer.
- **Head acceptance.** Peers accept the highest valid (term, seq), and reject heads whose term is lower than the highest they have seen (P-CAP-17). A frozen Space has no head chain: its published root is the whole history and verifies once (§ 14.2). Two different signed heads with the same (term, seq) are proof of equivocation: sync for that Space halts and the user is alerted.
- **Subscription replaces gossip.**
  - Holders with a live capability keep a stream open on the Space ALPN, and the owner pushes new heads.
  - Providers relay signed heads. They cannot forge heads, but they can withhold them. **R8 replaces the owner-contact mitigation with a quorum head read**: ask up to `T=8` serving peers, take the highest valid `seq` (§ 14.5). The reason is not that a _holder_ cannot reach the owner — a subscription pushes heads from the owner to its own grantees — but that a holder deeper in the chain has no owner address to ask, and asking would require learning who the owner is (§ 14.1).
  - The 3 s loop (`config.rs:149`) remains a polling fallback.
- **Two layers.**
  - The storage layer is what Fetch and Serve holders see: ciphertext hashes, sizes and signed heads.
  - The meaning layer is what Read holders see after decryption: paths, metadata and content keys.

  This split is what lets P2/P3 parties store and serve without reading.

#### 6.5.4 End-to-end encryption and key distribution (P2, P3)

**Key hierarchy.**

| Key          | What it is                                                                                                                          |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| Owner seed   | The one secret an owner holds offline. Derives every Space root (R8, § 14.1). Replaces the per-Space ceremony.                      |
| `root_i`     | `HKDF(seed, "space", i)`. Ed25519. Never signs a peer's wire; certifies `K` and can re-establish `S`.                               |
| `K`          | The Space's identity: random, public, certified by `root_i`. The chain top for grants and heads.                                    |
| `S`          | **Deferred (R8, § 14.1).** Would be a group signing key certified by `K`. In v1 a term-certified device does its two jobs directly. |
| Device keys  | Certified by **`K`**. Sign grants and, when term-certified, heads. Revoking one cascades to everything it signed (P-CAP-13).        |
| Space secret | The per-Space symmetric secret that content keys are derived from (R8, § 14.4).                                                     |
| Epoch key    | Symmetric; encrypts manifest pages for one epoch (P-CAP-07).                                                                        |
| Content key  | One per file version, `KDF(Space secret, plaintext hash)`; stored inside the encrypted manifest entry.                              |

**Content encryption** uses chunked AEAD with a fixed chunk size. Ciphertext then stays compatible with iroh-blobs' verified range requests, and readers can decrypt partially. This is compatible with Story 17's plan: a per-Space key from the Space keypair (line 45) via HKDF (line 71). The Space keypair becomes the Space root key instead of the docs namespace key.

**Renames and deduplication.**

- A rename or move changes only the manifest; content keys and ciphertext stay as they are.
- Deduplication inside a Space: **decided in R8 — keyed-convergent content keys**, derived from the Space secret and the plaintext hash. This reveals equality inside the Space to Read holders, which is accepted: a Read holder can decrypt both files anyway, so the "leak" tells it nothing it could not compute itself. Random keys are no longer an option.
- There is **no deduplication across Spaces in the blob store**, because cross-Space equality would be a content oracle (M1a). The client still recognises identical content across Spaces from the manifests and need not download it twice — see the three levels in § 14.4.
- The manifest maps each path to its content key and ciphertext hashes. It is the "indirection layer" that the trusted-peer analysis anticipated (line 289).

**Key release = Read.**

- **K1:** a non-revoked owner device in standing that holds the current epoch key, when online, releases the wrapped epoch key over a session bound to the holder, after checking the chain, holder, deny list and grant policy. The live-term holder is always in standing; a device silent for longer than the standing window loses standing until the owner re-admits it (§ 6.5.15). K1 refuses a window whose issuing device is revoked or out of standing on the releasing device's record.
- **K2:** the owner pre-seals key envelopes for existing Read holders and stores them on providers. This allows epoch catch-up while the owner is offline.
- K1 is the default and K2 a per-Space option (A7, settled in R3, § 10.8).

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
2. Encrypts new content with a content key derived as `KDF(Space secret, plaintext hash)` (R8, § 14.4) — deterministic, so identical content inside the Space shares a blob.
3. Submits a signed WriteOp containing:
   - the version it last saw for each path it touches;
   - path operations, encrypted with the epoch key its Write grant carries;
   - content hashes;
   - the content keys, wrapped for the owner.

**The owner:**

1. Verifies the capability, the deny list, the path scope, the DOC-KEY rules on the decrypted paths, and the expected version of every path the operation touches.
2. **Pulls** the ciphertext from the writer. Owner-pull matches today's disabled push.
3. Appends the operation and signs the next head.

The sequencer applies an operation only when every path it touches is at the version the writer named. An operation over paths nobody else moved therefore always applies; identical content and a repeated delete are accepted as a no-op, because nothing has to be decided. An operation that finds another writer's change on a path it touches is rejected as a whole, and the sequencer returns the current versions of those paths. It keeps no conflict copy and makes no merge decision.

On a rejection the writer's client fetches the new head and merges its change against the version it was made from. A clean merge is resubmitted as a fresh operation; a merge that needs a choice waits for the user. **Staging:** the sequencer-side rules land first — the version check per path, the no-op, and rejection with the current versions. The client's automatic merge is a later step; until it lands, a rejected change simply returns to the writer.

**Revocation applies at sequencing time** (P-CAP-11), so a revoked writer's queued operations are rejected. While the owner is offline, writes wait in the writer's queue. Offline multi-writer convergence is not part of the default; the staged path below reaches it only if falsification trigger 3 fires.

**One sequencer: terms, a bounded lease and writer-signed operations (A4, decided in R3, § 10.5).**

- **Terms.** Exactly one owner device sequences a Space at a time, under a term certificate signed by the root. The certificate names the device and a term number higher than any before it. Every head carries its term, and verifiers reject heads below the highest term they have seen (P-CAP-17). **Since R4 the certificate names a device, not a moment:** a lease lapse does not spend it, so a restarted process or a rebooted host resumes its term, while sequencing on a different device requires a new certificate and therefore a root ceremony. The format reserves an optional device set, unused today, so that automatic handover can be adopted later without a format change (A4, § 11).
- **A bounded lease.** The sequencer holds its term under a lease of, for example 30 seconds, which it keeps renewing while it is alive. A planned handover releases the lease; an unplanned one waits until the lease and the clock-skew allowance have run out. Handover is therefore free of split-brain without any consensus protocol.
- **Writer-signed operations.** Every WriteOp is signed by its writer, and the head signature orders operations without replacing the writer's (P-CAP-18). Operations whose heads never spread before a handover are resubmitted and re-sequenced under the new term with their signatures intact, not lost.
- **Key release follows owner-device standing.** A non-revoked owner device in standing may release keys, whichever device sequences (P-CAP-19); the device holding the live term is always in standing (P-CAP-30).
- **The cost.** A change of sequencing device is a root ceremony, so an unplanned takeover waits for the offline root to be brought out. Restarts, reboots and lease lapses are not ceremonies. Certificates signed in advance were rejected in R4 because they would travel with a lost device; the reserved device set is the sanctioned path to a cheaper handover if the owner ever wants one (A4, § 11).
- **The residual.** A verifier that has not yet seen term t+1 still accepts heads of term t until it does. A revived zombie device is the case where this matters (§ 6.5.15, edge case 19).
- **Later steps.** b1, a Raft or kraft failover, swaps only who authorises the head signer, with no data migration. b2, true multi-writer, stays behind trigger 3.

**Write, Delete and create-only (review point 5).**

- **Write is destructive within its scope.** A Write holder can overwrite any file in its path scope with empty content, so a separate Delete right cannot prevent destruction, and no vocabulary change can. The real protections are:
  - path-scope attenuation: Write only where destruction is acceptable;
  - owner-sequenced history: overwrites are sequenced, every earlier version stays in the manifest history with its content key unless purged, and a change that no longer applies comes back to its writer instead of landing on someone else's work;
  - an optional **create-only** caveat on Write — reserved and unminted, outside v1: the holder may create new paths but never overwrite or replace existing ones. This is the protection for append-only folders.
- **Removal is a write, not a second permission.** A tombstone removes the entry from the snapshot, while a written-empty file leaves a 0-byte entry; the two stay different operations under one right, which is what undelete, retention and Story 91's opt-out key on.
- **The create-only caveat stays in the capability format, reserved and unminted** — mentioned and not planned: no phase, no story, no card. It is an open door the write design must not forbid, not needed in v1. Purge stays an owner-only crypto-shredding action (A3, § 6.5.6).

**Deferred alternative (falsification trigger 3): multi-writer CRDT merge.** This is the approach of automerge-based systems such as kith. W1, owner-sequenced, stays the default for the file tree, and its rationale stands: a CRDT moves conflict policy and the treatment of a revoked writer's past operations to every reader, gives up single-signer heads, and makes E2EE membership rotation much harder. Instead of a flat rejection, the path is staged:

1. **Disjoint-scope multi-writer, now.** Writers whose path scopes do not overlap merge as a plain union; no CRDT is needed. The HA cluster is a multi-device writer (A4) with one sequencer per Space under term certificates and a bounded lease (see above).
2. **CRDT mode, behind trigger 3.** If offline multi-writer becomes a product requirement, designated subspaces switch to capability-signed operations (kith-style) that readers merge. Its costs are explicit:
   - a revoked writer's operations **remain merged**, because unmerging is destructive;
   - purge and crypto-shredding (Story 86) become hard, because contributions are entangled in the merged state;
   - merge authority is distributed, which weakens owner-held conflict authority (the Invariant 1 tension);
   - E2EE key rotation on membership change gets much harder.
3. **Hybrid.** The tree stays owner-sequenced, and Automerge-backed collaborative documents become a leaf content type.

The owner deferred A12 in R3 (§ 10.13): offline multi-writer is postponed, not rejected. Trigger 3 stays live; if it fires, C2 and kith are re-scored.

```mermaid
sequenceDiagram
  participant WRT as Writer host-b
  participant OWN as Owner host-a
  participant PROV as Provider host-c
  WRT->>WRT: Encrypt with KDF(Space secret, plaintext hash)
  WRT->>OWN: Signed WriteOp with the expected version per path, path ops and wrapped content keys
  OWN->>OWN: Verify capability, deny list, path scope, DOC-KEY rules and expected versions
  OWN->>WRT: Pull ciphertext blobs
  WRT-->>OWN: Ciphertext
  alt Every touched path is at the expected version
    OWN->>OWN: Append and sign head seq plus one
    OWN-->>WRT: Accepted with the new head
  else A touched path moved
    OWN-->>WRT: Rejected with the current versions
    WRT->>WRT: Merge against the version it was made from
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
- **Retiring a device (P-CAP-20).** A device's certificate is an ancestor of every capability that device signed, so revoking the certificate cascades to all of them. Retiring a device therefore means re-minting its live grants from a surviving owner device first, and revoking its certificate only then (§ 6.5.15).
- **Deny-list pruning (P-CAP-22).** An entry is kept until every descendant of the revoked capability has expired, that is until the capability's own expiry plus the allowed clock skew, and is then pruned. Since R4 no capability is issued without an expiry (P-CAP-24), so every entry qualifies (§ 7.9).

**Where third parties verify** (providers serving Fetch):

- Capabilities held by third parties carry a short TTL and are renewed by the owner (P-CAP-06).
- The owner may also attach a signed revocation notice to the next head.
- A provider denies once it has the notice or once the capability expires.
- The TTL value is a prototype decision. It trades renewal traffic against revocation lag.

**The deny list is a best-effort serving hint, not a boundary.** It tells providers whom to refuse; the boundary that protects content is epoch rotation, and bytes under an epoch key a peer already held are closed only by eager re-encryption.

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

**Epoch-key retention (P-CAP-23).** The owner keeps an epoch key while content sequenced under that epoch exists, because Read holders still need it to decrypt that content. Purge destroys it, which is what makes purge final.

**Periodic rotation.** Besides rotating on revocation, a Space can rotate its epoch on a schedule, independent of any event, so that epoch keys copied off a lost device stop opening new content (§ 6.5.15, protection (iv)). Its interval and cost fall under trigger 7.

**Story 88's per-entitlement cascade** revokes the capability ids recorded on the mint record and, through P-CAP-13, everything minted under them.

**New domain events:**

- `CapabilityMinted`
- `CapabilityRenewed`
- `CapabilityRevoked`
- `EpochRotated`
- `StorageContractGranted`
- `StorageContractEnded`

R3 adds events for term changes, fallback activations and device retirements; their names are left to the Phase 2 and Phase 4 canvases. Whether lease refreshes are recorded as events is open (§ 7.9).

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

1. The owner mints Fetch for the Space to the provider, which implies Serve (P-CAP-14); the provider activates serving. The Store contract is what bounds and audits the arrangement, not a narrower grant.
2. The provider **pulls** ciphertext and accounts the bytes against the contract locally.
3. The owner audits possession by asking for random verified byte ranges. BLAKE3-verified streaming makes each audit cheap and self-proving.

While the owner is offline:

- Existing capability holders keep fetching from providers. Story 99's availability-after-origin-departure is the normal case. It lasts until the first of three clocks runs out: capability expiry (the issuer's), the Store contract's duration (the provider's) and the acceptance lease (each holder's own, § 6.5.14).
- New joins do not happen by default, because only owner keys mint. With an opt-in Mint right (§ 6.5.2), a delegate can admit new holders within its own rights, but key release to a new Read holder still waits for an owner device (K1, § 6.5.4). An HA cluster of owner devices (A4) closes that gap.
- The provider set (Fetch holders with live Store contracts that have activated serving, P-CAP-14) **is** the availability set (brief consequence 5).

**When the owner is gone for good.** Story 99 grants are long-lived on purpose, so that availability outlives the origin's departure; while the owner is away, only their expiry ends them on the granting side. The provider's acceptance lease can end them sooner (§ 6.5.14): once no owner device has answered for the refresh interval plus the grace period, the provider stops serving the Space, without revoking anything; whether it also frees the disk is its own storage decision, not a consequence of the lapse. The provider sets that horizon itself, so a provider meant to outlive the origin sets a long interval.

Retention against purge (Stories 86, 91, 99) becomes:

- the contract duration;
- the owner's delete request;
- crypto-shredding as the guarantee.

Store grants are one-sided: contributing storage earns nothing, and nothing in the design prepares for a reciprocity ledger (A5, decided in R3, § 10.6).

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
| The capability chain: holder ids, issuer devices, the delegation graph, path scopes             | L0 today: the full chain goes to every verifier a holder contacts. Ladder L1–L3 (§ 6.5.16); A6 deferred                                            | Accumulates at logging providers and cannot be unlearned; each rung has its own cost (§ 6.5.16)        |
| Network location of the owner                                                                   | Relay-only mode (Story 96); `IncomingFilter` allowlist (early-connection-auth analysis)                                                            | Relay dependency                                                                                       |
| That the node exists at all. Anyone who can send it a UDP packet learns this, not only holders. | Tiered existence privacy T0–T3: silent drop outside an allowlist, an OS-level knock, a capability-derived ClientHello token, camouflage (§ 6.5.12) | Allowlist upkeep; T2 is best-effort until hardened upstream; traffic analysis still sees live sessions |

Today, by contrast, any peer admitted to docs learns paths, sizes, hashes, timestamps and author keys of **every** Space (F1). D's default residue (sizes, counts, timing, requester ids) is limited to Fetch and Serve holders of **one** Space. Each further reduction can be bought separately.

#### 6.5.9 Effect on existing modules

Paths are relative to `packages/backend/`.

| Module (`src/`)                                                                       | Effect under D                                                                                                                                                                                                               |
| ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `auth.rs` (AuthHook)                                                                  | Kept as a coarse pre-filter: known NodeIds with a live capability. The managed list shrinks to blobs plus the Space ALPN. The Space ALPN decides before any payload (P-CAP-09).                                              |
| `blob_auth.rs`                                                                        | Authorises per (Space, hash) against the session's capability; serves ciphertext only; push stays disabled. `tests/blob_auth_security.rs` stays as a canary for upstream `EventMask` semantics.                              |
| `sync/multi_source_download.rs`                                                       | The provider filter becomes "proved Serve for this Space", replacing the `can_sync_from` check (line 101).                                                                                                                   |
| `protocol/content_announce.rs`                                                        | Announcements carry the Serve proof.                                                                                                                                                                                         |
| `protocol/trust_announce.rs`                                                          | Retired. Subscription replaces `can_announce_to`, and Serve replaces `can_sync_from`.                                                                                                                                        |
| `protocol/entitlement_claim.rs`                                                       | Kept during migration, then folded into a claim on the Space ALPN (mint-on-claim).                                                                                                                                           |
| `services/share_service.rs`, `services/invite_service.rs`, `services/peer_service.rs` | Docs calls are replaced by calls into the protocol crate. `resume_local_doc_syncs` (line 158) disappears. An invite becomes a mint authorisation with no DocTicket.                                                          |
| `domain/space.rs`                                                                     | `id` becomes **`K`**, a random per-Space identity key certified by a seed-derived `root` (R8, § 14) — **not** the root public key. `domain/` still holds no key material; the certificate is verified in the protocol crate. |
| `domain/ticket_policy.rs`, `store/projection_cache.rs`                                | Constraints become mint-rule caveats. Cedar is reduced (§ 6.10).                                                                                                                                                             |
| `reconciler.rs`, `fs/watcher.rs`                                                      | The watcher produces WriteOps (sequenced directly on the owner) instead of docs inserts. The reconciler consumes decrypted snapshot diffs, and conflicts are decided at sequencing.                                          |
| `store/mirror_state.rs`                                                               | The `space_authors` table (line 631) and its resolvers (`services/share_service.rs:1013-1016`, `fs/watcher.rs:22`) are removed. Mirror state gains the head, epoch and capability projections.                               |
| TB-DOC-KEY, name policy                                                               | Unchanged; applied to decrypted paths.                                                                                                                                                                                       |
| Zero-byte sentinel                                                                    | Removed: empty files are manifest entries without a blob.                                                                                                                                                                    |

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
- Providers can still see sizes and timing unless padding and batching are paid for, and capability chains while A6 stays at L0 (§ 6.5.16).
- Every Space must be re-identified (a new `K`, certified by a newly derived root) and re-invited.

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

**The upstream primitive.** quinn-rs/quinn#2644, "Expose TLS handshake bytes from `Incoming`" (open as of 2026-10-20), adds `Incoming::handshake_bytes()` next to `Incoming::ignore()`. It targets exactly this case: "port-knocking style authentication on a UDP service. The goal is for the port to appear closed to scanners that don't carry a pre-shared token (an HMAC, say, embedded in a custom ALPN entry)". Its author verified zero response packets with a packet capture. iroh 1.x runs on n0's QUIC stack, noq, rather than on quinn, and already exposes the ALPN-only, best-effort form of this inspection (above). What kinhive needs upstream is that inspection made robust and general (§ 6.15).

**Doable today on the server side, outside iroh.** The QUIC Destination Connection ID (DCID) is cleartext in the Initial header, so an OS-level filter (an nftables or eBPF socket match) can act as a knock: it drops UDP unless the DCID carries a rotating HMAC token. Caveats:

- the interplay with Retry and anti-amplification needs care;
- connections over the relay path bypass a UDP filter on the node;
- the client must choose the DCID of its first Initial. noq has a hook for this (`ClientConfig::initial_dst_cid_provider`; the value must stay at least 8 bytes long and unpredictable, RFC 9000 § 7.2), but iroh 1.4.1 does not appear to expose it, so the client side is a small upstream ask (§ 6.15).

**Tiers.**

| Tier | Mechanism                                                                                                                                                              | Availability                                                                                                                                                                                                                                 | What an unauthorised scanner sees                                                                                                                                | Cost or caveat                                                                                                                                                                                                                                                                                                                                                                   |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| T0   | `IncomingFilterOutcome::Ignore` for every source not on an IP:port allowlist; no public discovery publication; relay-only where useful (Story 96)                      | Today                                                                                                                                                                                                                                        | A dead UDP port                                                                                                                                                  | Allowlist upkeep. It fits kinhive: the peer set is small, server-to-server and on stable addresses. A peer whose address changes is dropped until the allowlist is updated.                                                                                                                                                                                                      |
| T1   | OS-level DCID knock: nftables or eBPF drops UDP unless the DCID carries a rotating HMAC token                                                                          | Server side today, outside iroh; the client needs control of its first DCID (above)                                                                                                                                                          | A dead UDP port                                                                                                                                                  | Token rotation and distribution; Retry and anti-amplification interplay; the relay path bypasses it                                                                                                                                                                                                                                                                              |
| T2   | ClientHello token gate: a knock token in a custom ALPN entry or extension, derived from a live Fetch or Serve capability and rotating with it; total silence otherwise | Best-effort today for ALPN tokens (`Incoming::decrypt()` in the filter; clients add ALPNs with `ConnectOptions::with_additional_alpns`). Robust once inspection is hardened upstream (quinn-rs/quinn#2644 for quinn, the equivalent in iroh) | A dead UDP port to active probers without a live capability. This is silence, not secrecy: an on-path observer still reads the whole ClientHello, token included | A captured token that is not bound to the handshake can be replayed within its rotation window (variants below). A ClientHello that spans several Initial packets (for example one carrying a large post-quantum key share) can defeat ALPN extraction; prototype 13 measures this with iroh's actual TLS configuration. Token derivation becomes part of the capability format. |
| T3   | Camouflage: an ordinary HTTP/3 page on `h3`, with the real service behind the secret ALPN                                                                              | Opt-in, on top of T2                                                                                                                                                                                                                         | An ordinary web server                                                                                                                                           | Running a decoy: "nothing here" becomes "something ordinary here"                                                                                                                                                                                                                                                                                                                |

**T0 is a property of an endpoint, and it lands with public listing.** An endpoint at T0 answers no uninvited source (`idea/app.md`). A frozen Space that its holder wants publicly listed therefore needs a second endpoint — its own key, serving only that publication — and that endpoint serves no hash of an owned Space. Public provider records and that second endpoint are deferred together to the public flip; until then no node both sits at T0 and answers strangers, and nothing here grants an owned Space a public listing.

**Knock-token variants (measured by prototype 13).** T2 hides the node from active probers that hold no live capability. It does not hide the token from an on-path observer, who reads the whole ClientHello because the Initial keys derive from a well-known salt (above). Three variants differ in what that observer can do with a captured token:

1. **A token in an ALPN entry.** It works with iroh 1.4.1's best-effort inspection today. A captured token can be replayed by anyone, from anywhere, within its rotation window.
2. **A token in a TLS extension.** It needs the full ClientHello bytes from upstream (quinn-rs/quinn#2644 or an iroh equivalent), and it is replayable in the same way.
3. **A token in an extension bound to the client's key share.** The token is computed over the key share that the ClientHello carries, so a captured token cannot be moved into a fresh ClientHello. A byte-identical replay is still possible: the node rejects it only if it keeps a replay cache of key shares, bounded by the token's validity window. A replayer that gets through cannot finish the handshake without the private key share, but it has learned that the node exists.

Whether noq or iroh support TLS Encrypted Client Hello (ECH), which would hide the token from on-path observers, is unknown and unverified. It becomes an upstream question (§ 6.15, § 7.7).

**Honest limits.**

- **Hiding from scans is not hiding from traffic analysis.** Legitimate sessions are still visible QUIC flows to anyone on the path.
- **Addressing metadata leaks existence too.** Public discovery publishes NodeId-to-address records, and a self-hosted relay's hostname is a beacon. Story 96's "residual n0 discovery dependency" is part of this surface.
- **Timing side channels are best-effort.** Uniform silence is the mitigation: every unauthorised packet gets the same non-answer.
- **Tension with P2 and HA.** Providers must stay reachable by capability holders while hiding from everyone else. Capability-derived knock tokens (T2) reconcile the two: whoever holds a live Fetch or Serve capability can knock, and nobody else can. A new invitee holds no capability yet, so the invite must carry a first-contact token or an allowlist entry (A13, default accepted in R3, § 10.14).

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

> **Superseded in part by R8 (§ 14).** With `Mint` removed (§ 14.3) there is no delegated re-share mode: a peer that passes content on shares **its own** Space, which is what this subsection calls the _isolated_ mode. The delegated half, the fallback capability and the A14 fallback are retained as the rationale for why isolated is the default.

Review point 3: A shares with B (Read), and B re-shares to C with any rights. C must see only B's share and learn nothing about A, unless C knows A through other trust relationships. Review point 4 asks for the opposite in some cases: A lets B mint rights on A's Space. These are two different modes, and the re-sharer chooses one per share.

**Isolated re-share (default).** B re-shares as its own Space `S_B`:

- `S_B` has a fresh `K`, its own root derived from B's seed, its own manifest and its own sequencing.
- B, which holds Read on `S_A`, re-keys at the manifest layer and re-encrypts content under `S_B` content keys. This follows the "no cross-Space deduplication" stance (§ 6.5.8): ciphertext differs per Space, so content equality does not leak, not even to a provider that stores both Spaces. Sizes and timing can still correlate for such a provider unless padding and batching are paid for (§ 6.5.8).
- C's capabilities chain to `S_B`'s root only. The protocol reveals nothing about A, and A learns nothing about C.
- **Updates (A10).** B re-publishes A's changes into `S_B` as a gateway, so B must be online for them to propagate.
- **Writes (A9).** C's writes land in `S_B`, which B sequences as its owner. They are forwarded upward to A only if B also holds Write on `S_A` ("upward-when-B-write", from the transitive-reshare analysis, § 2.2), and A then sees them as B's writes. If B holds only Read upstream, C can still get Write terms on `S_B`: B's re-share terms are B's own and never modify A's data.
- **Revocation.** A revoking B stops propagation into `S_B`; it does not reach the grants inside `S_B`, because `S_B` is B's Space. C keeps what it already received.
- This is the capability-native form of the transitive-reshare analysis's Candidate D (a namespace owned by B), with encryption added.

**Delegated mint (opt-in, review point 4).** A grants B a Mint right on `S_A` (§ 6.5.2), and B mints capabilities on `S_A` to C, chained to A's root:

- C interacts directly with A's Space and A's providers, so it necessarily learns that A's Space exists: the chain must verify to A's root. This mode is origin-revealing by design and must never be confused with the isolated mode.
- A's verifiers see C and the chain through B, at L0, the default while A6 is deferred (§ 6.5.16).
- C's rights are a subset of B's (P-CAP-03), and revoking B's Mint capability revokes C's (P-CAP-13).
- If B also shares `S_B` with C, C holds permissions in both Spaces, which is the owner's "C gets permissions in both A and B".
- It fits HA cluster management and every other case where the origin is meant to be visible.

**Fallback to an isolated Space (A14, opt-in, approved in R3, § 10.15).** When B mints on `S_A` for C, B may opt in to a fallback (P-CAP-21):

- C also receives a dormant capability on an `S_B`-style Space that B owns, and the mint record points to it.
- If the delegated chain is revoked, whether through B's Mint or B's Read (P-CAP-13 cascades either way), C switches to the fallback and keeps reading from B's own copy.
- C already knows the origin in this mode, so `S_B` needs no re-encryption: re-wrapping the content keys under `S_B` keys suffices.
- Only Read-family rights fall back (Read and the Fetch it implies). C's writes land in `S_B` and do not travel upward (A9).
- B signs the activation, and it is recorded in `S_B`'s log, so the transition is auditable.
- The fallback grants C nothing that B did not already hold, so it adds no amplification. It lives entirely in B's Space, outside A's authority, and C's acceptance lease on it refreshes against B (§ 6.5.14).

Its limits: **freshness freezes at the revocation instant**, because B stops receiving new epochs from A. If only B's Mint was revoked and B keeps Read, keeping `S_B` current is B's separate decision as a gateway (A10). Activation needs B online, and the fallback dies with B (edge cases 20 and 22). A provider that stores both Spaces can link the reused ciphertext, which is acceptable because this mode was origin-revealing from the start.

| Aspect                 | Isolated re-share (default)                                                 | Delegated mint (opt-in)                                                                          |
| ---------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| Space C joins          | `S_B`, B's own Space                                                        | `S_A`, A's Space                                                                                 |
| C's chain verifies to  | `S_B`'s root                                                                | `S_A`'s root, through B's Mint capability                                                        |
| What C learns about A  | Nothing from the protocol                                                   | That A's Space exists, and its root                                                              |
| What A learns about C  | Nothing                                                                     | C's NodeId and capability, when C contacts A's verifiers                                         |
| Content keys           | Re-encrypted under `S_B` keys                                               | A's keys, through A's key release                                                                |
| Who must be online     | B, as the gateway for updates (A10)                                         | A or A's providers, as for any holder                                                            |
| C's writes             | Sequenced by B in `S_B`; forwarded to A only if B holds Write on `S_A` (A9) | Sequenced by A, within C's attenuated Write                                                      |
| Revocation             | B revokes C in `S_B`; A revoking B stops propagation                        | A or B revokes; revoking B's Mint cascades to C (P-CAP-13)                                       |
| Fallback on revocation | Not needed: A's revocation never reaches the grants inside `S_B`            | Opt-in (A14): Read-family rights on a Space B owns, frozen at the revocation instant             |
| Cost                   | Re-encryption and storage amplification (prototype 14, § 7.4)               | None beyond the chain; the opt-in A14 fallback adds re-wrapping content keys into a Space B owns |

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

#### 6.5.14 Grant acceptance leases

The owner approved this in R3 (A16, § 10.16). User-facing grants stay long-lived so that access does not run out under people unexpectedly, and since R4 every one of them is a line of bounded windows rather than a token without expiry (§ 6.5.17). The liveness check moves to the holder instead: a holder keeps a grant only while it keeps re-accepting it.

**Shape.**

- **A local, holder-signed lease per accepted grant.** It records the capability id, when the holder accepted it, the last receipt, the refresh interval and the grace period. It never travels and grants nothing; it is the holder's own record of continuing consent (P-CAP-15).
- **A holder-configurable interval.** The holder sets the refresh interval per grant, with a default between 7 and 30 days (the exact value is a Phase 2 canvas detail), followed by a grace period, for example three failed attempts or seven more days.
- **Refresh by a liveness receipt from any owner device.** The holder asks any reachable owner device of the Space, not necessarily the one that minted the grant, which raises availability. That device checks the deny list (the capability and every ancestor, P-CAP-13) and the grant log (the mint was recorded, § 6.5.15), then signs a short receipt naming the Space, the capability id, the holder and a validity. For third-party capabilities that the owner renews anyway (P-CAP-06), a renewal counts as a receipt. Whether a mint that is not yet in the grant log is refused or treated like silence is decided together with the grant-log check (§ 7.7).
- **Lapse.** If no receipt arrives before the grace period ends, the holder drops the grant: it stops using, serving and renewing it, and prunes the lease (P-CAP-15). The lapse does not delete the synced copy — the permission ends, and freeing that storage is the holder's own decision.

**Why dropping a lease is not revocation (P-CAP-16).**

- Revocation is a decision of the granting side: an issuer or the owner puts the capability on the deny list, and the cascade follows (P-CAP-13). That authority never moves (Invariant 1, as adopted in R3).
- Dropping a lease is the holder's decision about its own resources. It adds no deny-list entry and changes nothing for the issuer or for any other holder. The capability stays valid on the granting side until it expires or is revoked; a holder that still keeps the token can accept it again later, and one that discarded it needs a new grant.
- If an owner device refuses a refresh because the capability or an ancestor is denied, the holder has learned of a revocation it missed. It stops at once instead of waiting for the grace period.

**What the lapse ends.** A holder that has lost contact with every owner device for its interval plus grace stops mirroring, serving and renewing — the obligation ends; the synced bytes stay, and freeing the disk is the holder's own decision. This is how a mirror or a provider stops serving a Space whose owner is gone (§ 6.5.7); without the lease, a long-lived grant would keep it mirroring indefinitely.

**The honest cost.**

- **Access lapses when no owner device is reachable for the whole grace window**, even though nothing was revoked. The holder cannot tell an owner who is gone from one who is merely unreachable from where it stands, and both end the same way.
- **The lease bounds Story 99's horizon.** After the origin departs, availability lasts at most one interval plus grace beyond the last receipt. The holder chooses that horizon: a provider that wants to keep serving a departed owner's Space for months sets a long interval.
- **Refresh traffic is activity metadata for owner devices.** They learn which grants are still in use, and roughly when. The owner is the granting side and knows the grants anyway, so this adds little.

**One mechanism, three uses.** The liveness receipt is the same object as the L2 rung of chain privacy (§ 6.5.16), with a different validity: days for a lease, minutes for an L2 presentation. Its grant-log check is also protection (ii) against a dormant owner device (§ 6.5.15). Building it once serves all three. Prototype 15 measures its behaviour under a flapping owner (§ 7.4).

**Two clocks (R4).** The lease and the capability window answer different questions and must not be merged. The lease (7–30 days) is the holder's decision to keep mirroring and serving; the window (at most the configured maximum, three months by default) is the validity of the signature. Either can expire first: a lease that lapses ends the holder's use of the grant while the token is still valid, and a window that expires while the holder is offline makes the line dormant (§ 6.5.17). A refresh returns both when the owner device can renew the window, so one round trip normally restores lease and window together.

```mermaid
flowchart LR
  MINT["Grant minted<br/>by an owner device or a Mint holder"]
  ACCEPT["Accepted<br/>holder signs a local lease"]
  ACTIVE["Active<br/>in use, served only if activated"]
  REFRESH{"Refresh due<br/>receipt from any owner device"}
  GRACE["Grace period<br/>for example three attempts or 7 more days"]
  REVOKED["Revoked by the granting side<br/>deny-list entry and cascade"]
  FALLBACK["Fallback active<br/>Read-family rights on S_B<br/>frozen at the revocation instant"]
  DROP["Dropped by the holder<br/>stops using, serving and renewing — the copy stays<br/>not a revocation"]
  PRUNE["Lease pruned"]
  MINT -->|holder accepts| ACCEPT
  ACCEPT --> ACTIVE
  ACTIVE -->|interval elapsed| REFRESH
  REFRESH -->|receipt - not denied and in the grant log| ACTIVE
  REFRESH -->|no owner device reachable| GRACE
  GRACE -->|receipt arrives| ACTIVE
  GRACE -->|grace exhausted| DROP
  REFRESH -->|refused - grant denied| REVOKED
  ACTIVE -->|revocation notice or denial| REVOKED
  REVOKED -->|fallback opted in at mint - re-sharer signs activation| FALLBACK
  REVOKED -->|no fallback| PRUNE
  DROP --> PRUNE
```

#### 6.5.15 Loss, destruction and compromise of an owner device

The owner treats one case as real (§ 10.18): an owner device that is irrecoverably destroyed and whose certificate is never explicitly revoked. The same analysis covers a lost device and a compromised one, because the owner usually cannot tell which of the three has happened.

**The threat.** Minting is offline-verifiable: a verifier checks a capability's chain up to the Space root and never contacts the issuing device (§ 6.5.2). A device whose certificate is never revoked therefore remains a minting authority for as long as the certificate is valid. Its key material may survive, on a disk that was discarded rather than wiped, in a backup, or with a thief. Whoever holds that key can mint capabilities that verify exactly like the owner's, sign heads under the device's last term, and decrypt every epoch the device held. This dormant minting authority is indistinguishable from a live device.

**Protections that do not rely on revocation.** Revocation needs someone to notice the loss and act, and it reaches a third-party verifier only through non-renewal or a notice (§ 6.5.6). These protections hold without either:

| #     | Protection                                                                        | What it closes                                                                                                                                                                        | Status and cost                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| (i)   | **Short capability lifetimes**                                                    | What the device minted before it was lost dies at its own expiry, without anyone acting                                                                                               | Third-party capabilities already carry finite expiries (P-CAP-06), and since R4 every user-facing grant is a line of bounded windows (P-CAP-24), so this protection covers them too; (ii) still carries the load for whatever the device minted before its window expired                                                                                                                                                                                           |
| (ii)  | **Every mint recorded in the owner-signed head log** (the grant log)              | A verifier can check a presented capability against the grant log. A zombie can sign a mint record, but it cannot get it into heads that verifiers accept over the current term (iii) | Owner devices hold the log and can always check. A third-party verifier needs a receipt (the L2 rung, § 6.5.16) or a membership proof against a recent head; which one is open. Delegated mints enter the log only when the minter next reaches an owner device, so a strict check delays fresh delegated grants. **The availability and freshness cost is not settled:** prototype 16 measures it (§ 7.4), and whether the check becomes mandatory is open (§ 7.7) |
| (iii) | **The sequencing lease as a single-use, root-signed term certificate** (P-CAP-17) | Lower terms are rejected, so a zombie cannot fork heads: once a surviving device starts a newer term, every verifier that has seen it rejects the zombie's heads                      | If the lost device held the current term, the owner starts a new term from a surviving device at once; until b1 that is a root ceremony (§ 6.5.5)                                                                                                                                                                                                                                                                                                                   |
| (iv)  | **Event-independent periodic epoch rotation**                                     | Epoch keys copied off a lost device stop opening new content at the next scheduled rotation, even if nobody noticed the loss                                                          | The rotation cost belongs to trigger 7 (§ 6.14). It works only together with (v); otherwise the zombie simply asks for the new key                                                                                                                                                                                                                                                                                                                                  |
| (v)   | **A device certificate alone never grants key release** (P-CAP-19)                | Key release needs owner-device standing, so a device that has lost standing can neither obtain nor release new epoch keys                                                             | Since R9 both are settled: standing is recorded by the sequencer (P-CAP-30), the live-term holder is always in standing, and revoking an owner device rotates the epoch (§ 6.5.15).                                                                                                                                                                                                                                                                                 |

**The residual, stated honestly.** Without the grant-log check, a stolen device key can mint capabilities that every chain-only verifier accepts until their lifetime expires, and it can mint fresh ones for as long as its own certificate is valid and unrevoked. It also keeps every plaintext and epoch key the device already held (edge case 2). Revoking the certificate ends the minting, but only at verifiers that learn of the revocation, and it cascades (below).

**Lifetimes (R4).** The owner fixed the two lifetimes that R3 left open, and they are deliberately different:

- **A device certificate does not expire.** It is revoked explicitly, and the retirement rule below says in which order. Expiring certificates would force a root ceremony on a schedule, and the protection they would buy is thin: a certificate alone mints nothing without mints that are themselves bounded by the capability window (P-CAP-24). The trade-off is recorded rather than hidden: a stolen certificate stays usable until someone revokes it, bounded only by the maximum window of what it can still mint (P-CAP-31).
- **Owner-device standing records authenticated contact.** The current sequencer records each owner device's last authenticated contact. A device silent for longer than the standing window (default: the maximum window) loses standing; the sequencer then stops sequencing its mint records, delivering epoch keys to it and accepting its liveness receipts, until the owner re-admits it on the sequencer, which is an event. No non-sequencer device confers standing. The device holding the live term is always in standing. Revoking an owner device rotates the epoch.
- **The rule behind the numbers** is blast radius against renewal cost: the root never expires and is off every online device; a certificate never expires because renewal is a ceremony; a term lasts a device generation; owner-device standing lasts until the standing window of silence; user grants last one window; a third party's Fetch or Serve grant is shorter still (P-CAP-06); and the acceptance lease is the holder's own 7–30 days.

**The root key and the recovery kit (R4).** The root is a key, not a role and not a device: no online device holds it. By default it lives on a single offline medium — paper seed or a USB stick, optionally passphrase-wrapped — and it is taken out only in a ceremony that certifies a device or a term (P-CAP-32). A split root (Shamir k-of-n on separate media) and a hardware key are recorded as future options; the owner explicitly does not plan them now, so neither gets a story or a card.

Two consequences follow, and both are stated rather than discovered later:

- **Losing the medium is survivable but freezing.** Existing certificates keep working, sequencing continues under the current term and live grants keep renewing, because all of those are signed by device keys. What stops is device onboarding, term changes and any re-certification. There is no in-band replacement: a root that is gone cannot be re-issued without a new Space (edge case 1).
- **The seed alone does not recover the data.** The root signs, it does not encrypt; the epoch keys are random and live in the key service. The recovery kit is therefore the seed **plus a snapshot of the key service sealed under a key derived from the seed** (P-CAP-33). Recovery is a ceremony: certify a new device with the seed, open the snapshot, restore the epoch keys, then fetch ciphertext from providers. It is permanent, cannot be regenerated and is never revocable, which is exactly why it is shown once, with a checksum, and why losing it is unrecoverable.

**Detection.** Terms are monotonic, so a term that no owner ceremony authorised is visible: every owner device compares the highest term it has seen with the terms it signed or witnessed, and the app raises an alert on a jump it cannot account for (§ 7.2, edge case 25). An equivocation — two different heads under the same (term, epoch, seq) — already halts sync for that Space. Neither check prevents a compromised root; both shorten the time to notice one.

**The operational rule: re-mint first, then revoke (P-CAP-20).** Every capability a device signed carries that device's certificate in its chain, so revoking the certificate cascades through P-CAP-13 and kills every grant the device ever issued. To retire a device, whether it is lost, destroyed or simply replaced:

1. From a surviving owner device, re-mint every live grant the retiring device issued, found through the grant log, and deliver the new capabilities to their holders, who accept them as new grants (§ 6.5.14).
2. Only then revoke the retiring device's certificate.

Re-minting a grant that carries Mint does not save what its holder minted onward: those descendants still chain to the retiring device and die with the cascade unless the delegate re-mints them under its new capability. The re-mint notice therefore tells a Mint holder to re-mint its own live descendants before the revocation date.

**Suspected compromise reverses the order.** Re-mint-first leaves the retiring device a valid minting authority for the whole re-mint window, which is acceptable for a planned retirement or a device known to be destroyed, but not when its key may be in someone else's hands. When compromise is suspected, revoke the certificate at once and accept the cascade, then re-mint from a surviving device; holders see a gap, not a forged grant.

A grant that the device minted but never reported to the log cannot be found, so it dies with the revocation. The alternative is a **long-lived dedicated admissions device**: one always-on owner device does all minting, so retiring any other device cascades nothing. That concentrates risk: the admissions device becomes the high-value target, and joins wait whenever it is down.

```mermaid
flowchart LR
  DEAD["Owner device<br/>destroyed or lost<br/>certificate never revoked"]
  ZOMBIE["Surviving key material<br/>in a backup or with a thief"]
  MINTZ["Mints a capability<br/>chain verifies to the root"]
  HEADZ["Signs a head<br/>under its old term"]
  KEYZ["Asks for a new epoch key"]
  STOLEN["Epoch keys copied<br/>off the device"]
  PROV["Chain-only verifier<br/>a provider"]
  LOGCHK["Grant-log check<br/>owner devices and receipts"]
  TERMCHK["Head check<br/>highest term wins"]
  ROLECHK["Standing check<br/>owner-device standing"]
  ROTATE["Periodic epoch rotation"]
  RESIDUAL["Residual<br/>accepted until expiry"]
  REJECT["Rejected"]
  OLDONLY["Opens old epochs only"]
  DEAD -.->|key material survives| ZOMBIE
  ZOMBIE --> MINTZ
  ZOMBIE --> HEADZ
  ZOMBIE --> KEYZ
  ZOMBIE --> STOLEN
  MINTZ --> PROV
  PROV -->|no grant-log check| RESIDUAL
  MINTZ --> LOGCHK
  LOGCHK -->|not in the grant log| REJECT
  HEADZ --> TERMCHK
  TERMCHK -->|a newer term exists| REJECT
  KEYZ --> ROLECHK
  ROLECHK -->|standing lost / epoch rotated| REJECT
  STOLEN --> ROTATE
  ROTATE -->|after the next rotation| OLDONLY
```

#### 6.5.16 Capability-chain privacy and its migration ladder

**Status: deferred — decision pending (A6).** The owner deferred this choice in R3 as "too difficult for now" (§ 10.7). The default stays **L0**: a holder presents its full chain to the verifier. This subsection records what L0 costs and how a live host can move up later, so that the deferral is an informed one.

**What the chain reveals at L0.**

- **The delegation graph inside a Space** — **retired in R8 (§ 14.3).** With `Mint` removed no link exists between two non-owner capabilities, so there is no graph to leak. _Previously:_ who minted for whom, through which Mint links, and from which owner device.
- **Path scopes:** the prefixes each link was narrowed to. **Only meaningful on a Write or Delete capability (R8, § 14.2)** — on a Read or Fetch capability a scope was never enforceable, so R8 drops it.
- **Cross-Space linkability:** the same holder NodeId appears in the chains of different Spaces, so a verifier that serves several Spaces links one node's roles across them (edge case 13).
- **Timing and address:** every presentation is an event with a time and a source address.

**To whom.** Only to the verifiers a holder contacts: the owner's devices, which know the grants anyway, and providers, which under P2 are untrusted third parties.

**Why "cost: none" was wrong.** R2 priced the chain row of § 6.5.8 at "None, if accepted". A provider that logs presentations, however, accumulates the org chart, the access map and the activity patterns of every Space it serves, and it cannot unlearn them: neither a later revocation nor a later rung of the ladder erases what it has logged. L0 is therefore paid for continuously and irreversibly at every provider, which is why the ladder is kept ready while A6 stays deferred.

**The ladder.**

| Rung             | Mechanism                                                                                                                                                            | What it hides from a provider                                                                                                          | What it costs                                                                                                                                                                                               |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **L0** (default) | The full chain, presented to the verifier                                                                                                                            | Nothing beyond content                                                                                                                 | Nothing in mechanism; the accumulating leak described above                                                                                                                                                 |
| **L1**           | Per-Space endpoint keys: a holder appears under a different key in each Space (§ 6.5.8)                                                                              | Cross-Space linkability                                                                                                                | Several endpoints per node, and more relay and discovery traffic (Story 96). It hides nothing inside a Space: the graph, the scopes and the timing stay visible                                             |
| **L2**           | A minimal chain: instead of the chain, the holder presents a short-lived receipt signed by an owner device (the liveness receipt of § 6.5.14, with a short validity) | The chain itself: issuer devices, Mint links and path scopes                                                                           | An owner device must be reachable within every receipt validity, and revocation freshness at providers is bounded by the receipt TTL. The verifier fleet must understand receipts                           |
| **L3**           | BBS+ signatures or zero-knowledge proofs: the holder proves that it holds a valid chain without showing it                                                           | The chain and the path scopes. Two presentations by the same holder stay linkable through its endpoint key unless that key changes too | A new signature scheme, larger proofs and more CPU per request. Rust library maturity has not been evaluated (§ 7.7). How a verifier checks a hidden chain against the deny list is an open design question |

**Migrating a live host.** Capabilities are ephemeral: they expire and are renewed or re-minted. No rung therefore ever needs a data migration; a host moves up by issuing new-format capabilities as the old ones expire. What each rung needs instead:

- **L1 needs a holder-identity indirection in entitlements.** An entitlement must name a holder identity that maps to per-Space endpoint keys, rather than a NodeId directly. That is cheap to design now and expensive to retrofit into entitlements, events and specs later, so the recommendation is to design it in Phase 2 even while L1 stays unused (§ 6.13).
- **L2 needs version negotiation across the verifier fleet, and a minimum protocol version in Store contracts.** Third-party providers cannot be forced to upgrade, and privacy degrades to the weakest verifier: a holder that must show its full chain to one old provider reveals it there. A holder can refuse to present full chains below the minimum version, at a cost in availability.
- **L3 needs a new signature scheme, but no root rotation.** The existing root → device-certificate indirection lets the Ed25519 root certify a BBS+ verification key per device, so Spaces keep their identity.

**Path-scope privacy is coupled to L2 and L3, not to L1.** L1 changes only the key a holder appears under; the chain it presents still carries every scope.

Trigger 9 (§ 6.14) states when A6 reopens; A11 (mint depth) is decided together with it.

#### 6.5.17 Capability windows, grant lines and dormancy

The owner's requirement in R4 was simple to state and hard to price: a grant should be given "with no expiry", yet the application and the protocol must force contact at a shorter interval. The resolution keeps the promise at the interface and refuses it on the wire.

**Two layers instead of one date.**

- **A grant line** is what the user sees: one grant, one holder, one set of rights, one path scope where the rights need one (Write and Delete only, R8 § 14.2), and a renewal policy of `perpetual` or `until <date>`. Its identity is the line id, carried by every window, plus a cycle number and an optional predecessor link.
- **A capability window** is what a verifier sees: a signed token with a finite validity, never longer than the configured maximum. "No expiry" is a property of the line, never of a token (P-CAP-24, P-CAP-25).

**The window.** Default maximum three months; configurable per Space and per grant between 7 days and 12 months; the protocol maximum is 12 months, because the deny list's pruning horizon and the dormant-device window are both bounded by it (P-CAP-22, § 7.9).

**Renewal.** Any authenticated contact with an owner device renews: a subscription push, a lease refresh, a key request, a sequenced write. The owner device also renews proactively once two thirds of a window has elapsed, so a holder that is online never notices. The holder performs no action while contact exists.

**Dormancy.** If a window expires and no successor arrives within the configured grace period, the line goes dormant (P-CAP-26). Dormant is not closed: there is no deny-list entry, the granting side has changed nothing, and the holder's own lease has already been dropped by the same lapse (the storage question is the holder's own, § 6.5.14). The owner's app states it plainly — "this grant has been dormant since 12 August because no contact was made" — and offers an extension.

**Extension.** Extending is an explicit owner action plus the holder's consent: the new window carries the last expired cycle, a nonce signed by the holder and a `resumed` marker, and the event is recorded (P-CAP-27). It is deliberately unlike a renewal, which is silent and automatic. A line that was revoked is closed, never dormant, and cannot be extended (P-CAP-28).

**Revocation closes the line.** The deny-list entry names the line id, and check 5 of the verifier treats a line id like a capability id or an ancestor id. Because a closed line can never issue another window, the entry is prunable once the last issued window has expired — which is what finally bounds the deny list for long-lived grants (P-CAP-28, § 7.9).

**Nothing stores the state.** `active`, `dormant` and `closed` are derived from the windows and the deny list (P-CAP-29). The owner keeps one record per issued window — holder, rights, scope, line id, cycle, validity, policy — and no line record at all. Expired windows are retained for 90 days by default, so the extension path and the audit still have context, and then archived out of the hot state. One consequence is accepted on purpose: after retention the application no longer remembers the grant, so nothing can be extended and a fresh grant is needed.

**Offline bundles (optional).** Where contact cannot be assumed, the owner device may pre-issue a bundle of future windows, sealed to the holder, consumed in order — up to four by default so that a bundle cannot become an eternal grant. A bundle moves the dormancy horizon out by its length and requires contact at the time it was issued; it does not remove the horizon.

**What it costs.** One window record per renewal instead of one per grant (bounded by the retention rule), renewal traffic that shows as activity to owner devices — the same metadata the acceptance lease already reveals — and one extra id in verifier check 5. In exchange, no artefact in the design outlives its purpose: the deny list, the grant log, the key history and the window store all have a stated pruning rule (§ 7.9).

**What it does not do.** It does not make a perpetual grant safer than a bounded one while contact exists: a stolen device with a live window still reads what that window covers. It bounds the window, not the compromise.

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
| Inv2 — privacy first                                                               | No                                                                         | Partial                                | Partial                                                                  | Partial                                                              | **Yes** (the chain residue's mitigation is deferred with A6, § 6.5.16)                                       |
| Inv3 — sync, invites, revocable write, events, entitlement lifecycle               | Partial                                                                    | Partial                                | Yes                                                                      | Partial                                                              | **Yes**                                                                                                      |
| **P1** — capabilities                                                              | No                                                                         | No                                     | **No**                                                                   | Yes                                                                  | **Yes**                                                                                                      |
| **P2** — storage pooling, opaque content                                           | No                                                                         | Partial                                | Partial                                                                  | Yes                                                                  | **Yes** (Serve follows from Fetch, activated by the holder, bounded by a Store contract; P-CAP-14)           |
| **P3** — pull-only (Fetch without Read)                                            | No                                                                         | Partial                                | Yes                                                                      | Yes                                                                  | **Yes**                                                                                                      |
| Write revocation                                                                   | No                                                                         | Partial                                | Yes                                                                      | Partial (time-bounded)                                               | **Yes**                                                                                                      |
| Read revocation                                                                    | Partial (content only)                                                     | Partial                                | Yes                                                                      | Partial (non-renewal)                                                | **Yes** (immediate where the owner verifies, TTL elsewhere)                                                  |
| Availability while the owner is offline                                            | Partial                                                                    | Partial                                | Partial (stale ACL)                                                      | Yes                                                                  | **Yes** (bounded by holders' acceptance leases, § 6.5.14)                                                    |
| New joins while the owner is offline                                               | No                                                                         | No                                     | No                                                                       | Partial (via holder delegation)                                      | No by default (Inv1); Partial with opt-in Mint (key release still needs an owner device)                     |
| Delegated minting (review point 4)                                                 | No (only bearer forwarding)                                                | No (only bearer forwarding)            | Partial (an ACL delegation is still a replicated decision)               | Yes (native, open to every holder)                                   | **Yes** (opt-in Mint; attenuating and chain-revocable; optional A14 fallback on revocation, § 6.5.13)        |
| Existence privacy — scan resistance (review point 2)                               | Partial (T0/T1 only; a knock token could derive only from a bearer secret) | Partial (as A)                         | Partial (T0/T1; a T2 token needs a knock secret replicated with the ACL) | Partial (T0/T1; T2 tokens from capabilities that end only by expiry) | Partial today (T0); **Yes** once T2 is proven: tokens derive from live, holder-bound capabilities (§ 6.5.12) |
| What a third-party provider sees                                                   | Everything (plaintext)                                                     | Timestamps, sizes, hashes, author keys | Member list, sizes                                                       | Timestamps, lengths, path structure                                  | Sizes, counts, timing — each can be mitigated (§ 6.5.8); capability chains while A6 stays at L0 (§ 6.5.16)   |
| Dependency surface                                                                 | iroh, docs (patched), gossip, blobs, Cedar                                 | Same, plus crypto                      | iroh, blobs, Cedar, crypto                                               | iroh, blobs, willow25, crypto                                        | iroh, blobs, crypto (Cedar until Phase 5)                                                                    |
| Who owns protocol correctness                                                      | Upstream docs, plus a kinhive fork                                         | Upstream plus fork plus overlay        | Kinhive                                                                  | Kinhive (sync) and willow25 (model)                                  | Kinhive                                                                                                      |
| iroh-gossip                                                                        | Kept                                                                       | Kept                                   | Removed                                                                  | Removed                                                              | Removed                                                                                                      |
| Cedar                                                                              | Kept (`Join`)                                                              | Kept                                   | Expanded onto the request path                                           | Removed, or mint policy                                              | Reduced to an owner-local mint policy; deleted at Phase 5 by default (§ 6.10)                                |
| Delivery risk (listed, not scored — owner instruction)                             | Low                                                                        | Medium                                 | High                                                                     | Very high                                                            | High                                                                                                         |

Reading the table:

- Only C2 and D score Yes on all of P1–P3.
- Only D also scores Yes on all three invariants. For Inv1 this holds with Mint off, the default; with Mint on, it holds under the restated Invariant 1, which the owner adopted in R3 (§ 10.1).
- B is the strongest option for someone who rejects P1.
- The two rows added in R2 do not change the ranking. C2 matches D on delegated minting, and no candidate reaches Yes on existence privacy before T2 is proven (prototype 13).
- R3 changes no score and no ranking. The D cells now record what the R3 decisions cost: availability is bounded by holders' acceptance leases, Serve depends on the holder's activation, and the chain residue stays at L0 while A6 is deferred.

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

| Story                                               | A / A+                                                                                         | B                                                                   | C2                                                                   | D                                                                                                                                                                                                                                                                                                                                                       |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 96 Relay configuration                              | Unchanged                                                                                      | Unchanged                                                           | Unchanged                                                            | Unchanged in scope. Relay-only mode and per-Space endpoint keys become privacy levers (§ 6.5.8). Discovery publication and relay hostnames are also part of the existence-privacy surface (§ 6.5.12). Per-Space endpoint keys are also rung L1 of the chain-privacy ladder, deferred with A6 (§ 6.5.16).                                                |
| 97 Groups as grant targets                          | Groups expand into PeerGrants (labels)                                                         | ACL groups (natural)                                                | One capability per member                                            | Mint target sets: the group is owner-local and each member gets its own capability. Its "permission vocabulary" question is answered by § 5.5.                                                                                                                                                                                                          |
| 98 Accessible content catalog                       | New ALPN or claim extension, still bearer-exposed                                              | ACL-filtered catalog                                                | Outside the model                                                    | The Discover right on the Space ALPN, which settles "protocol placement"                                                                                                                                                                                                                                                                                |
| 99 Availability after origin departure              | Providers hold plaintext (A) or bearer ciphertext (A+)                                         | Providers with replicated ACLs                                      | Willow replicas                                                      | Serve follows from Fetch (P-CAP-14), so a provider needs no extra grant; a Store contract with retention bounds it, the mirror set is the provider set, and only holders that activate serving appear in it. The acceptance lease bounds how long availability outlives the origin (§ 6.5.14)                                                           |
| 17 Backup Space                                     | Not expressible (A); bearer-only (A+)                                                          | ACL Fetch plus Store                                                | Read capability without a key                                        | {Fetch, Serve} plus Store, never Read                                                                                                                                                                                                                                                                                                                   |
| 33 Granular trust scopes                            | Cedar templates                                                                                | Cedar on the request path (natural)                                 | None                                                                 | Typed mint-rule templates, generated from policy templates (the default). A Cedar mint policy only if Story 33's granular scopes demonstrably need a policy language (§ 6.10). Template rights follow P-CAP-14, so a template never implies Serve through Read. Mint depth for templates that include Mint waits for A11, deferred behind A6 (§ 10.12). |
| 79 Write model                                      | W1 over docs, while the docs write path still exists                                           | W1                                                                  | Write capabilities bounded in time                                   | W1, owner-sequenced, with one sequencer per Space under term certificates and a bounded lease (§ 6.5.5). Re-sharing has two modes: isolated by default, delegated mint as an opt-in with an optional A14 fallback (§ 6.5.13). Delegated chains are visible to verifiers at L0 while A6 is deferred (§ 6.5.16).                                          |
| 85 Live sync after restart                          | docs live-engine lifecycle remains                                                             | Gone                                                                | Own sync lifecycle                                                   | Gone: Kinhive owns the subscription lifecycle                                                                                                                                                                                                                                                                                                           |
| 86 Purge                                            | Deletion from replicas; plaintext copies may remain                                            | Deletion plus crypto-shred                                          | Crypto-shred, deletion through prefix pruning                        | Crypto-shred plus delete requests                                                                                                                                                                                                                                                                                                                       |
| 88 Revocation cascade                               | Grants removed, NamespaceId knowledge remains                                                  | ACL entries removed                                                 | Non-renewal                                                          | Capability ids revoked, deny list, epoch rotation                                                                                                                                                                                                                                                                                                       |
| 91 Opt-out of destructive ops                       | Per-peer reconciler policy                                                                     | Same                                                                | Prefix pruning makes destruction implicit (a risk)                   | Tombstones in the meaning layer; mirrors may keep old ciphertext under the retention policy. Removal is a Write op kind, which gives the opt-out a clean hook (§ 6.5.5). A3's default was accepted in R3. Once a mirror's acceptance lease lapses, keeping or dropping old ciphertext is its own storage decision (§ 6.5.14).                           |
| Entitlement lifecycle (`specs/ticket-lifecycle.md`) | Unchanged: Cedar `Join` at claim, then a PeerGrant plus a NamespaceId inside the `SpaceInvite` | A claim adds an ACL entry; revocation removes it and must propagate | A claim results in a Meadowcap capability; revocation is non-renewal | A claim results in mint-on-claim. Ticket constraints (use count, expiry) become mint caveats, an entitlement maps to a capability id, and revocation is a deny-list entry plus epoch rotation (§ 6.5.6). The claim ALPN folds into the Space ALPN.                                                                                                      |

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
   - capabilities that the owner mints, each bound to one holder and attenuable. The rights are Discover, Fetch, Read, Write and Store — **`Mint` is removed (R8, § 14.3)**, so no delegation exists and the field set is smaller than this bullet once impliedd minting; Serve is implied by Fetch (R7, § 13). Providers mint Store contracts to the owner;
   - E2EE where Read means key release, epochs handle revocation, and crypto-shredding handles purge.
2. **Keep iroh-blobs** as the ciphertext transport and store. Authorisation is **not** per `(Space, hash)` from a session capability: the fetch carries no capability at all, and the single test is the deny list in the newest head the provider holds (`R6`, § 14.7). The hash is the capability.
3. **Remove iroh-gossip.**
4. **Reduce Cedar** to an owner-local mint policy now, and delete it at Phase 5 by default. It survives only if Story 33's granular scopes demonstrably need a policy language (§ 6.10).
5. **Do Phase 0 first**, whatever the owner decides about D (§ 6.13).

**Why, grounded in the invariants.**

- **Invariant 1 — one-way trust.**
  - Authority starts only at owner keys and is only ever attenuated. Holders cannot mint unless the owner grants the opt-in Mint right, which never amplifies and stays revocable by chain (P-CAP-04, P-CAP-13). Once Mint is used, this rests on the restated Invariant 1, which the owner adopted in R3 (§ 10.1).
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
- Delete folded into Write; an optional create-only caveat, reserved and unminted (§ 6.5.5);
- staged multi-writer: disjoint-scope union now, a CRDT mode only behind trigger 3 (§ 6.5.5).

Point 1 sharpens the Cedar decision (deletion by default, § 6.10). Point 2 adds the existence-privacy tiers (§ 6.5.12). Points 6 and 7 shape how the crate is built and how the project engages upstream (§ 6.5.1, § 6.15). The Invariant 1 rewording that the Mint right needed was adopted in R3 (§ 10.1).

**After Q&A round 2 (R3).** The owner confirmed D. The round adds these items, each with its cost:

- **Serve as a holder-side toggle** (A2 as re-decided in R7, P-CAP-14). Serve follows from Fetch, so there is no separate grant to mint; providers become visible only when they choose to. Discovery and cache records may outlive a deactivation.
- **Acceptance leases** (A16, § 6.5.14). Holders stop mirroring a departed owner's Space on their own. Access lapses when no owner device is reachable for the whole grace window.
- **The A14 fallback** for delegated re-shares (§ 6.5.13). A recipient keeps reading after a chain revocation. The fallback needs the re-sharer online, dies with it, and freezes at the revocation instant.
- **One sequencer under terms and a bounded lease**, with writer-signed operations and owner-device standing (A4, § 6.5.5). Handover needs neither consensus nor data migration, but until b1 every new term needs a root ceremony.
- **Protections against a lost or destroyed owner device** (§ 6.5.15): short lifetimes, the grant log, term certificates, periodic rotation and owner-device standing. Without the grant-log check, a stolen device key can mint until capability lifetimes expire, and retiring a device requires re-minting its grants first.

Deferred, with what each deferral costs:

- **A6, chain privacy.** Providers see full chains at L0, an accumulating leak that cannot be unlearned. The ladder and the Phase 2 indirection keep the later move cheap (§ 6.5.16).
- **A11, mint depth.** It waits for A6. Until then delegated chains are not depth-limited, and Mint stays off by default.
- **A12, offline multi-writer.** Postponed, not rejected; trigger 3 stays live.

A15 (co-ownership) is deferred to a gate before the Phase 4 canvas (§ 7.1).

### 6.13 Migration sketch

| Phase                               | Goal                                                   | Key changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Exit criteria                                                                                                               | SPDD                       |
| ----------------------------------- | ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| **0 — Contain (now)**               | Close live exposures                                   | Patch iroh-docs to main `8cfeacb` via `[patch.crates-io]` (F1, F3). Add P0 tests: a cross-namespace range query must not leak, and a revoked or unknown peer in the default mode must not sync (expected to fail today). Make `Strict` the default, or gate the docs ALPN by grants (F2). Fix stale documentation (§ 4.7) and record the design-principles gap (§ 7.6). Any revoked-peer list that the F2 fix introduces gets a pruning rule from the start, so that it cannot grow without bound (§ 7.9).                                                                                                                                                                                                                                                                                                                                                                 | P0 tests green                                                                                                              | Lightweight                |
| **1 — Boundary**                    | One crate owns the iroh surface; parity harness exists | Create `kinhive-protocol` as a workspace member. The domain stops importing `iroh_docs` (pain 10), and the Space id becomes a protocol type that wraps the NamespaceId at first. This meets the "library consumer" condition of the crate-splitting analysis (§ 2.2). The crate is designed as a reusable library from day one — generic core, app policy outside, neutral naming, versioned wire formats, a standalone spec — but it is not published before a second real consumer exists (§ 6.5.1). Also implement the Story 70 three-peer harness: the story is Defined but not built, and Phases 2–5 are gated on it.                                                                                                                                                                                                                                                 | No `iroh_docs` import outside the crate; the Story 70 harness is green on the current stack (the baseline); all tests green | Full                       |
| **2 — Capabilities in shadow mode** | Prove the verifier against today's gates               | Capability format and verifier. The format carries parent ids and chains from the start, so the opt-in Mint right and chain revocation need no later format change (P-CAP-04, P-CAP-13). Mint-on-claim at the entitlement-claim ALPN. The blob path is checked by both gates, the grant check and the capability check, and disagreements are logged. Cedar is reduced to the mint policy, and the typed constraints become the single source of truth (§ 6.10). New events: `CapabilityMinted`, `CapabilityRenewed`, `CapabilityRevoked`. Since R3: the grant log (every mint recorded, § 6.5.15); the deny list with its pruning rule (P-CAP-22); the acceptance-lease record and liveness receipts (P-CAP-15, § 6.5.14); and a holder-identity indirection in entitlements, designed now even while unused, as cheap insurance for rung L1 of chain privacy (§ 6.5.16). | Zero disagreements across the Story 70 harness; capability fuzzing green                                                    | Full                       |
| **3 — E2EE manifest**               | v2 Spaces behind a flag                                | Manifest protocol, epoch keys, key release by an owner device in standing (P-CAP-19), Space ALPN subscriptions. v1 Spaces stay on docs.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Story 70 parity on v2 Spaces; per-role wire leak tests pass; latency within the 3 s baseline, otherwise trigger 1           | Full                       |
| **4 — Writes**                      | Revocable writes                                       | W1 owner-sequenced writes, with term certificates and a bounded sequencer lease (P-CAP-17) and writer-signed operations (P-CAP-18). Retire `ShareMode::Write`. Every Space whose namespace secret was ever exported gets a new identity. The device retirement procedure, re-mint first and then revoke, is specified and tested (P-CAP-20).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Write-revocation, term-handover and device-retirement tests; Story 79 closed                                                | Full                       |
| **5 — Remove**                      | Shrink the stack                                       | Remove iroh-docs, iroh-gossip, the `space_authors` table and `trust-announce`. Move to iroh-blobs 0.104 or later. Make the Cedar decision: deletion by default, keeping it only under the justification in § 6.10. Migrate v1 Spaces, or archive them read-only.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Dependency tree free of docs and gossip; replay test green                                                                  | Full                       |
| **6 — Pooling and backup**          | P2 and P3 in the product                               | Backup peers (Story 17), Store contracts, quotas, possession audits. Stories 98, 99, 86 and 91 on the new primitives.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | The acceptance criteria of those stories                                                                                    | Full, one canvas per story |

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

| #   | Trigger                                                                                                                                                                     | Measured where                       | Consequence                                                                                                                                                                                                                          |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | End-to-end latency or convergence on the Story 70 harness is worse than the 3 s baseline after reasonable optimisation                                                      | Phase 3 gate                         | Rework the manifest exchange: paged or range-based reconciliation, as in Willow-style sync (C2). If the slowdown is structural, re-score C2.                                                                                         |
| 2   | Capability or key overhead on the blob path exceeds a threshold **fixed before prototyping**                                                                                | Prototype (§ 7.4)                    | Cache verification per session. If that is not enough, coarsen the granularity.                                                                                                                                                      |
| 3   | Offline multi-writer (several writers while the owner is away) becomes a product requirement                                                                                | Owner decision (A12, deferred in R3) | W1 stays the default for the file tree. Take step 2 of the staged path (§ 6.5.5): a CRDT mode of capability-signed operations (kith-style), merged by readers for designated subspaces, with its stated costs. Re-score C2 and kith. |
| 4   | Upstream iroh-docs ships per-peer authorization **and** encryption **and** a release                                                                                        | Watch upstream                       | Re-score A+.                                                                                                                                                                                                                         |
| 5   | willow25 or iroh-willow ships sync on iroh 1.x **and** Confidential Sync reaches Final                                                                                      | Watch upstream                       | Re-score C2. D's Willow-compatible shapes keep the move to a format migration.                                                                                                                                                       |
| 6   | External security review rejects the own capability format                                                                                                                  | Phase 2                              | Switch the format to biscuit-auth, adding holder binding through a TLS-peer check.                                                                                                                                                   |
| 7   | Epoch rotation (re-wrapping or re-encryption) is prohibitively expensive at measured sizes                                                                                  | Prototype (§ 7.4)                    | Revisit lazy re-encryption and the K1 versus K2 choice (A7). Revocation may become forward-only.                                                                                                                                     |
| 8   | The owner decides holders may delegate onward (A1 answered "yes")                                                                                                           | Owner decision                       | **Fired and handled in R2.** A1 is resolved as an opt-in Mint right, so D now matches Meadowcap-style delegation and C2's delegation advantage is gone. Re-scored in § 6.7: the choice is unchanged (§ 9.4).                         |
| 9   | A6 reopens: a provider is found logging presentations, Story 96 needs per-Space endpoint keys anyway, or the L2 receipts already exist because acceptance leases built them | Owner decision; Phase 2 and Story 96 | Decide the chain-privacy rung (§ 6.5.16). A11 (mint depth) is decided with it (§ 10.12).                                                                                                                                             |
| 10  | Prototype 16 shows that the grant-log check is cheap enough, or an incident involves a dormant owner device                                                                 | Prototype (§ 7.4); incident review   | Make the grant-log check mandatory at every verifier (§ 6.5.15), and promote the proposal under § 5.4 to a rule.                                                                                                                     |

### 6.15 Upstream contribution strategy

Review point 6 asks whether kinhive should contribute to Willow, Meadowcap, UCAN or Automerge, or to iroh. Ranked by value to kinhive and by how tractable the contribution is:

| Target                    | Value   | Strategy                      | Shape of the contribution                                   |
| ------------------------- | ------- | ----------------------------- | ----------------------------------------------------------- |
| iroh (and its QUIC stack) | Highest | Contribute                    | Pull requests and issues against code kinhive runs on       |
| Willow / Meadowcap        | Medium  | Engage at the spec level only | Requirements and use cases, not sync code                   |
| UCAN                      | Low     | Skip                          | None; revisit only if an active Rust implementation returns |
| Automerge                 | Low now | Neither adopt nor contribute  | Relevant only to the CRDT mode behind trigger 3             |

**iroh — highest value, tractable, PR-shaped.**

1. **Existence privacy (§ 6.5.12).** Help drive quinn-rs/quinn#2644 to merge, and ask iroh to surface the ClientHello bytes in the incoming filter. iroh 1.4.1 already offers best-effort ALPN extraction through `Incoming::decrypt()`. The ask is to make it robust (a ClientHello that spans several packets; the full handshake bytes, not only the ALPN list) and to let clients choose the DCID of their first Initial, which T1 needs. R3 adds two asks: a client-side hook to put a knock token in a ClientHello extension computed over the client's own key share, which the hardened inspection can then check (variant 3, § 6.5.12); and an answer to whether noq or iroh support TLS Encrypted Client Hello (ECH), which is unknown (§ 7.7).
2. **iroh-docs.** A release that contains the F1 and F3 fixes, because Phases 0–5 currently depend on the git patch (§ 6.13), plus a per-peer, per-namespace authorization hook. This also moves trigger 4 closer (§ 6.14).
3. **Lift iroh-docs' iroh-blobs pin**, so that it can move to iroh-blobs 0.104 (lockstep pain 3, § 4.6).

Items 2 and 3 pay off while docs is still in the tree; D removes it at Phase 5.

**Willow and Meadowcap — spec-level engagement.**

- **The model matches.** `Mint` _was_ close to Meadowcap delegation and path scopes are close to areas — **the delegation half is withdrawn in R8 (§ 14.3)**, so the shapes that stay Willow-compatible are the manifest log, epochs and the areas-style path scopes (Write and Delete only), and untrusted replicas that hold ciphertext are an explicit
- **The gaps remain.** There is no usable sync on iroh 1.x, Confidential Sync is a Proposal, and revocation is time-bounded non-renewal (§ 6.4).
- **Strategy.** Push requirements into the specs: confidential sync, deny-list and chain revocation, and control over chain visibility for re-shares (§ 6.5.13). Keep D's shapes Willow-compatible (§ 6.4), so trigger 5 stays a cheap migration. The owner confirmed this in R3: spec-level engagement only, with no code contributed upstream and no WGPS work (§ 10.2).
- **Do not volunteer to build and maintain WGPS sync upstream** unless the project decides to bet on Willow. That is C2's largest risk under another name.

**UCAN — skip.** The Rust implementations are stale (`ucan` 0.7.0-alpha.1 from 2023; `rs-ucan` is not on crates.io; § 6.5.2), and the spec is DID-centric. Revisit only if an active Rust implementation returns.

**Automerge — not now.** It matters only to the CRDT mode behind trigger 3 (§ 6.5.5), and kith already shows the pattern. No adoption and no contribution now.

**The vehicle.** The generalized crate (§ 6.5.1, review point 7) carries all of the above. Its standalone spec is what kinhive brings to spec discussions, and its trait boundaries are where upstream improvements land.

### 6.16 Easier starts and migration ladders

Several R3 decisions set a hard target. This table shows, for each one, the cheapest start that keeps the target reachable and what moving up costs a live installation. "No data migration" means stored ciphertext, manifests and event history stay as they are. Where no cheap start exists, the row says so.

| Decision                                           | Cheap start                                                                                                                                                                    | Target                                                                                          | What the migration costs                                                                                                                                                                                                                                                                                                                      |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Candidate D itself** (§ 6.13)                    | Phases 0 and 1: they close live exposures and draw the crate boundary, and are worth doing even if D is later rejected. Phases 2 and 3 run in shadow mode and behind a v2 flag | The full Space Protocol, Phases 4–6                                                             | Phases 0–3: no downtime and no data migration; shadow mode runs beside today's gates and v1 Spaces stay on docs. **Phase 4 has no cheap start:** re-identifying every Space whose namespace secret was exported is irreversible, and invites and entitlements are re-issued (edge case 12). Phase 5 migrates or archives v1 Spaces            |
| **Mint and delegated authority** (§ 5.5, P-CAP-04) | Mint off by default: only owner keys mint                                                                                                                                      | Opt-in Mint per grant, for HA cluster members and delegating re-sharers                         | Nothing. The format carries parent ids and chains from Phase 2, so turning Mint on is a mint-policy change: no format change, no data migration and no verifier upgrade. A mint-depth cap, if A11 adopts one (§ 10.12), is a new caveat that verifiers must learn, unless the Phase 2 format reserves it                                      |
| **Key release K1 → K2** (A7, § 6.5.4)              | K1: an owner device in standing releases keys while online                                                                                                                     | K2 as a per-Space option: pre-sealed envelopes on providers                                     | No data migration and no downtime. K2 adds one envelope per Read holder per epoch on providers, and its re-sealing cost falls under trigger 7                                                                                                                                                                                                 |
| **Chain privacy L0 → L3** (A6, § 6.5.16)           | L0, plus the holder-identity indirection in entitlements, designed in Phase 2 while unused                                                                                     | L1, L2 or L3, once A6 is decided                                                                | No data migration at any rung, because capabilities are ephemeral. L1 is cheap only if the indirection exists. L2 needs a verifier and provider fleet upgrade, with version negotiation and a minimum version in Store contracts. L3 needs a new signature scheme, but no root rotation. **There is no cheap intermediate between L2 and L3** |
| **Multi-writer W1 → b1 → b2** (A4, A12, § 6.5.5)   | W1: one sequencer per Space under term certificates and a bounded lease; root key offline                                                                                      | b1 (Raft or kraft failover of who signs the head); b2 (true multi-writer) only behind trigger 3 | W1 → b1: no data migration, because operations are writer-signed and every head already carries a term; only how the head signer is authorised changes. **b2 has no cheap start:** a CRDT mode of capability-signed operations with its stated costs, and a re-score of C2 and kith                                                           |
| **Existence privacy T0 → T3** (A13, § 6.5.12)      | T0: the allowlist with silent drop, available today; first contact through a token in the invite or an allowlist entry                                                         | T1 opt-in where the client can set its first DCID; T2 after prototype 13; T3 opt-in             | No data migration. T1 needs an OS filter and client control of the first DCID (an upstream ask). T2 needs hardened ClientHello inspection upstream and token derivation in the capability format, so nodes and clients upgrade together. T3 means running a decoy                                                                             |
| **Re-share: isolated vs delegated** (§ 6.5.13)     | Isolated re-share, the default: nothing changes on the origin's side                                                                                                           | Delegated mint as an opt-in, optionally with the A14 fallback                                   | Chosen per share, so no installation-wide migration. Delegated mint needs Mint on (the Mint row). Moving an existing share from isolated to delegated re-grants the recipient on `S_A`, and it fetches `S_A`'s ciphertext; the A14 fallback goes the other way by re-wrapping content keys, without re-encryption                             |
| **Cedar: keep or delete** (§ 6.10)                 | Cedar reduced to the owner-local mint policy in Phase 2, with typed constraints as the single source of truth                                                                  | Deletion at Phase 5 by default                                                                  | Nothing on the wire, because mint rules never travel (P-CAP-12). Deletion is a local code change, and the choice stays reversible until Phase 5                                                                                                                                                                                               |
| **Upstream engagement** (§ 6.15)                   | Issues, reviews and spec-level requirements; the iroh-docs fixes carried as a git patch                                                                                        | Merged iroh and QUIC-stack changes for existence privacy; Willow stays spec-level only (§ 10.2) | Contributor time only. Dropping the git patch once a release ships is a dependency bump                                                                                                                                                                                                                                                       |
| **Grant-log check** (§ 6.5.15, open)               | Every mint logged; checked at owner devices and at lease refresh                                                                                                               | A mandatory check at every verifier, if prototype 16 supports it                                | A verifier fleet upgrade that overlaps with L2 receipts. Whether to take the step at all is open (§ 7.7, trigger 10)                                                                                                                                                                                                                          |

| Decision                                       | Cheap start                                                                                                                                                    | Target                                                                            | What the migration costs                                                                                                                                                                                              |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Capability windows** (§ 6.5.17)              | Windows bounded by a three-month default and renewed automatically on contact; a grant reads as perpetual at the interface                                     | A shorter maximum per Space, or an offline bundle where contact cannot be assumed | No data migration: a shorter maximum means more renewals and shorter retention. The protocol maximum of 12 months cannot be raised later without widening the deny-list pruning horizon and the dormant-device window |
| **Root storage and ceremony** (§ 6.5.15)       | A single offline medium, used only when the sequencing device changes or a device is onboarded                                                                 | A split root (k-of-n) or a hardware key                                           | Operations only: a new runbook and new media, with no protocol or data change. Both are recorded as options and are not planned                                                                                       |
| **Recovery kit** (§ 6.5.15, P-CAP-33)          | The seed plus a sealed key-service snapshot, shown once at creation                                                                                            | Full recovery of authority and content keys after total device loss               | Rebuild the kit when the key service rotates; the snapshot format is versioned, so a kit from an older version is upgraded on open, not migrated in bulk                                                              |
| **Owner-device standing** (§ 6.5.15, P-CAP-30) | The current sequencer records each owner device's last authenticated contact; the standing window defaults to the maximum window, and re-admission is an event | An application-level auto-renewal policy for trusted devices                      | Policy-only: the protocol and the format stay as they are, and the audit already records every renewal                                                                                                                |

### 6.17 What this design shares with a blockchain, and what it does not

The owner asked in R4 whether this is drifting towards a private blockchain between peers. The honest answer is that it shares the primitives and none of the machinery, and the difference is worth stating in the document because the resemblance is not accidental.

**What it shares.** A hash-linked, append-only log of signed entries; monotonic counters that fence stale writers; Merkle roots over state; a deny list as a revocation register carried by verifiers; offline verification against a root of trust; and tamper-evidence as the reason for all of it.

**What it does not have, and will not get.**

- **No consensus.** There is no agreement protocol among owners, no validator set, no vote and no longest-chain rule. One owner party decides, and its signature is the decision. _The quorum in § 14.5 is a different thing: it is a reader sampling several providers for the highest head, not owners agreeing on state._
- **No global state and no shared ledger.** Each Space has its own log, seen only by its participants. Nothing is broadcast, nothing is referenced across Spaces, and no cross-Space transaction exists.
- **No economics and no mining.** No tokens, fees, staking, proofs of work or space, and no incentive layer, because there is no set of mutually unknown writers to incentivise.
- **No finality gadget.** Freshness is bounded by how often the sequencer produces a head, and how many independent providers a reader can sample (R8, § 14.5). That is accepted as a product property (§ 7.3), not hidden behind a finality claim.

**Why the resemblance exists anyway.** Making authority verifiable by someone who was not present when it was granted — a provider, a peer, a device that has been offline for a month — requires signed chains, monotonic counters and a revocation register. Those are the same building blocks a chain uses, in a setting where the hard part of a chain (agreeing without a trusted party) does not exist because the Space has one owner. The nearest relatives are certificate transparency and Sigstore logs (append-only, signed, auditable), capability systems such as Macaroons, Biscuits and UCAN, and git's content-addressed DAG — not Bitcoin.

**The costs of not having consensus**, stated rather than glossed: joins and writes stop while the sequencer is offline; the term change on a device swap is a manual ceremony; and there is no cross-Space atomicity. If a future requirement ever needs writers who do not trust one owner, that is the point where a consensus layer (b1) or true multi-writer (b2) re-enters — and both are deferred by the owner (§ 6.16, § 11).

---

## 7. Risk & Gap Analysis

### 7.1 Requirement ambiguities and owner decisions

| #   | Ambiguity                                                                                                                                                                                                                                                                                                                                                 | Why it matters                                                                                                                                                                                                                          | Decision or default                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A1  | **Moot since R8 (§ 14.3): the Mint right is removed.** _Previously:_ holder delegation — resolved in R2. P1 calls capabilities "attenuable (delegate a strict subset)" and forbids minting "beyond its own attenuation". Read literally, a holder could delegate a strict subset to a third party, and the owner asked for exactly that (review point 4). | Read literally, it is peer-to-peer propagation of authority, which Invariant 1 forbids ("Permissions must NEVER propagate peer-to-peer").                                                                                               | **Yes, opt-in per grant.** A holder mints onward only with the Mint right, which is off by default, never amplifies (P-CAP-03, P-CAP-04) and is revocable by chain (P-CAP-13). Trigger 8 fired and was handled (§ 6.14). The Invariant 1 rewording was adopted in R3 (§ 10.1).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| A2  | Does Read imply Serve?                                                                                                                                                                                                                                                                                                                                    | A reader that re-serves ciphertext improves availability but shows up as a provider, and its NodeId becomes visible to requesters.                                                                                                      | **Decided in R3 as option c; re-decided in R7 — Serve is implied by Fetch, hence by Read** (§ 10.3, § 13, P-CAP-14). The R3 argument was about visibility, and visibility is already controlled by the holder-side activation toggle, so a separate grant bought no privacy. Anchoring it on Fetch rather than on Read keeps P3 and Story 17 expressible: a backup peer holds Fetch and no key, and may still mirror onward. Serving and provider-set visibility remain a holder-side switch; discovery and cache records may outlive a deactivation. Serving one's own copy outside the Space is out of scope.                                                                                                                                                                                                                                            |
| A3  | Delete versus Purge.                                                                                                                                                                                                                                                                                                                                      | Is deletion a tombstone (history kept, mirrors may keep old ciphertext) or a purge (crypto-shredding)? This affects Stories 86 and 91.                                                                                                  | **Default accepted in R3** (§ 10.4). A tombstone is a Write op, scoped like any other write (§ 6.5.5). Purge is owner-only crypto-shredding: epoch rotation, key destruction and delete requests to providers (§ 6.5.6).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| A4  | Multi-device owner and sequencer handover.                                                                                                                                                                                                                                                                                                                | Owner-sequenced writes need exactly one sequencer per Space at a time.                                                                                                                                                                  | **Decided in R3: option a, prepared for b1** (§ 10.5). One sequencer per Space, root-certified device keys, the root key offline. Every head carries a monotonic term from a single-use, root-signed term certificate, held under a bounded lease, for example 30 s (P-CAP-17). Key release follows owner-device standing (P-CAP-19), and write operations are signed by their writers (P-CAP-18). b1 (Raft or kraft failover) is a later swap of who signs the head, with no data migration; b2 (true multi-writer) stays behind trigger 3. **Term certification is settled in R4** (§ 11): a ceremony with the offline root happens only when the sequencing device changes, a restart or reboot keeps the term, certificates signed in advance are rejected, and the certificate format reserves an optional device set for a later automatic handover. |
| A5  | Reciprocity in storage pooling (P2). Does contributing disk earn disk?                                                                                                                                                                                                                                                                                    | Product economics, and the terms of Store contracts.                                                                                                                                                                                    | **Decided in R3: no, explicitly** (§ 10.6). Store grants are one-sided (P-CAP-10), and the design does not prepare for a reciprocity ledger.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| A6  | Privacy of the capability chain.                                                                                                                                                                                                                                                                                                                          | Hiding _who_ issued a grant, and _which_ other holders exist. **Largely moot since R8 (§ 14.3):** with `Mint` removed a capability's only ancestor is an owner key, so the chain is at most two links and there is no delegation graph. | What remains is hiding which owner key issued a grant, which § 14.1 does by putting `K` between the root and the grant. The ladder in § 6.5.16 stays available and is not needed in v1.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| A7  | K1 versus K2 key release (§ 6.5.4).                                                                                                                                                                                                                                                                                                                       | K2 lets readers catch up on epochs while the owner is offline, but it puts envelope metadata on providers and adds rotation cost.                                                                                                       | **Default accepted in R3** (§ 10.8). **K1** by default; K2 as a per-Space option.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| A9  | **Re-share write-through.** Does a re-share recipient's write propagate upstream to the origin Space?                                                                                                                                                                                                                                                     | In an isolated re-share, C writes into `S_B`. Forwarding those writes to `S_A` would let B's re-share terms reach A's data.                                                                                                             | **Default accepted in R3** (§ 10.10). **Upward-when-B-write:** C's writes reach the origin Space only when the re-sharer holds Write on it (§ 6.5.13). A sees them as B's writes, never as C's. Otherwise C's writes stay in `S_B`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| A10 | **Live updates through re-shares.** Must an isolated re-share forward the origin's later changes?                                                                                                                                                                                                                                                         | Forwarding needs a gateway that is online; without it, a re-share silently drifts from its origin.                                                                                                                                      | **Default accepted in R3** (§ 10.11). **Yes.** B is the gateway: it re-publishes the origin's changes into its own Space, so live updates propagate only while B is online (§ 6.5.13).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| A11 | **Moot since R8 (§ 14.3): there is no chain.** _Previously:_ Mint chain depth. How many times may Mint be passed on?                                                                                                                                                                                                                                      | Deeper chains make delegation more flexible, but every verifier then walks longer chains and checks more ancestors against the deny list (§ 6.5.2).                                                                                     | **Deferred in R3 until A6 is decided** (§ 10.12). The pending choice is a per-grant mint depth with a default of 2, a global cap, or no cap; none is adopted. An intermediate minter's identity travels onward, because verification needs the parent link (check 1, § 6.5.2), so until A6's receipt or ZK rungs land, a depth cap is the only cheap control. Until then the R2 behaviour stays in place without being adopted (attenuation at every link, revocation by chain, no depth cap), and Mint stays off by default.                                                                                                                                                                                                                                                                                                                              |
| A12 | **Offline multi-writer.** Is multi-writer CRDT merge ("would be awesome", review point 8) a product requirement now?                                                                                                                                                                                                                                      | A CRDT distributes conflict authority, keeps a revoked writer's merged operations and makes purge hard (§ 6.5.5).                                                                                                                       | **Deferred in R3, not rejected** (§ 10.13). Offline multi-writer is postponed to the future. W1 with disjoint-scope multi-writer stays the plan, and trigger 3 stays live: if it fires, C2 and kith are re-scored.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| A13 | **Existence-privacy target and first contact.** Which tier of § 6.5.12 is the target, and how does a new invitee get past it before it holds any capability?                                                                                                                                                                                              | Higher tiers depend on upstream work and add operating cost. First contact is the one moment a capability-derived knock token cannot exist yet.                                                                                         | **Default accepted in R3** (§ 10.14). **T0 now; T1 opt-in where the client can set its first DCID; T2 after prototype 13; T3 opt-in.** First contact carries a token in the invite, or an allowlist entry. T2 means silence to active probers, not secrecy on the wire (§ 6.5.12).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| A14 | **Moot since R8 (§ 14.3): no delegated chain exists.** _Previously:_ fallback on chain revocation. What does the recipient of a delegated re-share keep when the delegated chain is revoked?                                                                                                                                                              | P-CAP-13 cascades, so revoking the re-sharer's Mint or Read ends the recipient's access at once, although the re-sharer still holds the content.                                                                                        | **Approved in R3: an opt-in fallback** (§ 6.5.13, § 10.15, P-CAP-21). At mint time the re-sharer may give the recipient a dormant capability on an `S_B`-style Space it owns. On revocation the recipient switches to it and keeps reading B's own copy: content keys re-wrapped, no re-encryption, Read-family rights only, frozen at the revocation instant, activation signed by B and recorded.                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| A15 | **Co-ownership between people — deferred to a gate in R4.** Can several people own one Space?                                                                                                                                                                                                                                                             | A Space has one root owner with several certified devices. True co-ownership would need a threshold root (MPC or Shamir secret sharing), which is new design work.                                                                      | **Closed in R6 (§ 12): not a requirement.** Superseded R4 text: deferred to a gate before the Phase 4 canvas (§ 6.5.2, § 8, § 11). The analysis of a threshold root, and of whether co-ownership is a requirement at all, must precede that canvas because Phase 4 re-identifies Spaces and so fixes the root model. Nothing is built now, and no story or card for co-ownership exists until then.                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| A16 | **Ending long-lived grants — raised by the owner in R3.** How does a long-lived grant end when nobody revokes it?                                                                                                                                                                                                                                         | User-facing grants are long-lived on purpose. Without another rule, a holder keeps mirroring a Space whose owner is gone, and nothing tells it to stop.                                                                                 | **Approved in R3: a holder-side acceptance lease** (§ 6.5.14, § 10.16, P-CAP-15, P-CAP-16). The holder re-accepts at an interval it configures (default 7–30 days, plus grace) through a liveness receipt from any owner device, and otherwise drops the grant — stopping use, service and renewal — while the synced bytes stay. Dropping is not revocation, and freeing the storage is the holder's own decision.                                                                                                                                                                                                                                                                                                                                                                                                                                        |

| #   | Ambiguity                                                                                                                                                                                                                                              | Why it matters                                                                                | Decision or default                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A17 | **Capability windows and what "no expiry" means — raised and settled in R4.** A grant with no expiry leaves a deny-list entry that never prunes, gives the dormant-device threat no horizon, and makes "perpetual" indistinguishable from "forgotten". | Every artefact that lives forever is both a growth law and a zombie window (§ 7.9, § 6.5.15). | **Decided in R4: bounded windows under a perpetual line policy** (§ 6.5.17, P-CAP-24…P-CAP-29). Three-month default maximum, configurable between 7 days and 12 months, 12 months as the protocol maximum; automatic renewal on contact and proactively at two thirds of a window; dormancy after a window expires without contact; extension only by an explicit owner action with a holder nonce; revocation closes the line and is prunable after the last window; no stored grant state, a 90-day retention of expired windows, and an optional offline bundle of at most four windows. |
| A18 | **Lifetimes of device certificates and of the key-release role — left open in R3, settled in R4.**                                                                                                                                                     | Every root ceremony is an operational cost; every long-lived authority is an exposure.        | **Decided in R4** (§ 6.5.15, P-CAP-30, P-CAP-31). A device certificate does not expire and is revoked explicitly; the key-release role is a bounded capability of 90 days by default, never longer than a window, issued and renewed only by the current sequencer, never to itself and never through Mint. A confirmation prompt is recommended application policy, not a protocol guarantee, because no protocol can verify a human. **Superseded in R9 (§ 15): owner-device standing replaces the role.**                                                                                |
| A19 | **Root storage and recovery — raised and settled in R4.** Where the root lives, and what "recovery code" means for an end-to-end-encrypted Space.                                                                                                      | The root is the trust anchor, and a seed alone recovers authority but not content.            | **Decided in R4** (§ 6.5.15, P-CAP-32, P-CAP-33). The root is held on no online device and, by default, on a single offline medium used only in a ceremony; a split root (k-of-n) and a hardware key are recorded as future options and are not planned. The recovery kit is the seed plus a key-service snapshot sealed under a key derived from the seed, shown once, permanent and non-regenerable.                                                                                                                                                                                      |

Implicit assumptions in the brief, checked:

- `max_sync_rounds` and `SyncStuckDetector` do not exist in the repository (§ 4.4).
- `cedar-policy = "4.9"` is the manifest requirement. The resolved version is 4.14.0 (§ 3).
- Story 99 is still Draft (§ 1.3).
- The brief implies that iroh-docs authorization is per namespace. In fact the docs accept path admits any authenticated peer for any namespace in the local sync set (F2).

### 7.2 Edge cases

| #   | Scenario                                                                                                                                           | What happens                                                                                                                                                                                                                                                                                                                                                            | Notes                                                                                                                                                                                                                                                                                                           |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | The owner's root key is compromised                                                                                                                | There is no in-band recovery. The owner creates a new Space with a new root and re-invites.                                                                                                                                                                                                                                                                             | Device keys are certified by the root (§ 6.5.2), so the root can stay offline most of the time.                                                                                                                                                                                                                 |
| 2   | A revoked reader keeps the plaintext and epoch keys it already received                                                                            | Revocation protects future content only. Content readable under old epochs stays readable to that peer.                                                                                                                                                                                                                                                                 | No E2EE design avoids this, A through D alike. It must be stated in `specs/authorization.md` and in the UI.                                                                                                                                                                                                     |
| 3   | A provider refuses to purge                                                                                                                        | Crypto-shredding makes the bytes unreadable once keys are destroyed, but the bytes may persist.                                                                                                                                                                                                                                                                         | Store contract terms and possession audits make non-compliance visible.                                                                                                                                                                                                                                         |
| 4   | Zero-byte files                                                                                                                                    | Recorded as manifest entries without a blob.                                                                                                                                                                                                                                                                                                                            | Pain 9 is gone.                                                                                                                                                                                                                                                                                                 |
| 5   | Large files and range requests                                                                                                                     | Chunked AEAD must keep BLAKE3-verified ranges over the ciphertext.                                                                                                                                                                                                                                                                                                      | The chunk size is fixed per Space (§ 7.4).                                                                                                                                                                                                                                                                      |
| 6   | Renames                                                                                                                                            | The path changes and points to the same content key and ciphertext, with no re-upload.                                                                                                                                                                                                                                                                                  | Depends on the deduplication choice (§ 7.4).                                                                                                                                                                                                                                                                    |
| 7   | Concurrent writes on a stale base                                                                                                                  | The sequencer rejects the operation and returns the current versions of the paths it touched; the writer merges and resubmits.                                                                                                                                                                                                                                          | § 6.5.5                                                                                                                                                                                                                                                                                                         |
| 8   | Epoch rotation while operations are in flight                                                                                                      | A grace window accepts operations sealed under the previous epoch for a bounded time.                                                                                                                                                                                                                                                                                   | The window bounds what a just-revoked writer can still submit.                                                                                                                                                                                                                                                  |
| 9   | Clock skew against capability expiry                                                                                                               | Verifiers allow a bounded skew. The manifest is ordered by the owner's sequence numbers, not by wall clocks.                                                                                                                                                                                                                                                            | —                                                                                                                                                                                                                                                                                                               |
| 10  | A provider withholds new heads and serves a stale manifest                                                                                         | Heads are signed and numbered, so a subscriber detects the gap by **quorum**: it reads heads from up to `T=8` serving peers and takes the highest valid `seq` (R8, § 14.5).                                                                                                                                                                                             | Asking the owner is not available deeper in the chain. With a one-element quorum the staleness is declared, not detected — the sync status reports the quorum size.                                                                                                                                             |
| 11  | The owner is offline longer than capability lifetimes                                                                                              | Holders cannot renew (K1), and access lapses.                                                                                                                                                                                                                                                                                                                           | This is the trade-off between availability and revocation. Lifetimes should be set per role, longer for Fetch and Serve. Long-lived user-facing grants lapse instead through acceptance leases, once no owner device answers for the holder's interval plus grace (§ 6.5.14).                                   |
| 12  | Existing Spaces are re-identified in Phase 4                                                                                                       | Invites and entitlements are re-issued, and the event history keeps the old ids.                                                                                                                                                                                                                                                                                        | The migration events need their own canvas section.                                                                                                                                                                                                                                                             |
| 13  | One NodeId holds roles in several Spaces                                                                                                           | Capabilities are scoped per Space, but the NodeId links the roles together.                                                                                                                                                                                                                                                                                             | Optional per-Space endpoint keys (§ 6.5.8).                                                                                                                                                                                                                                                                     |
| 14  | A writer overwrites or empties files inside its path scope                                                                                         | Accepted: within its scope, Write is destructive by nature (review point 5). The owner-sequenced history keeps earlier versions and their content keys unless purged.                                                                                                                                                                                                   | Narrow path scopes; the create-only caveat for append-only folders (§ 6.5.5).                                                                                                                                                                                                                                   |
| 15  | A create-only writer submits an operation on an existing path                                                                                      | The owner rejects it at sequencing, where the decrypted paths are checked, and reports it to the writer.                                                                                                                                                                                                                                                                | Only the sequencer can enforce create-only, because only it sees the decrypted paths and the current manifest (§ 6.5.5).                                                                                                                                                                                        |
| 16  | The re-sharer of an isolated re-share goes offline                                                                                                 | C keeps what `S_B` already holds, from `S_B`'s providers. A's later changes reach `S_B` only when B is back (A10).                                                                                                                                                                                                                                                      | Delegated mint avoids the gateway, but reveals the origin (§ 6.5.13).                                                                                                                                                                                                                                           |
| 17  | ~~A Mint holder is revoked, or its key is compromised~~ **Moot since R8 (§ 14.3): no Mint holder exists.**                                         | The equivalent case is a **member device**, and P-CAP-13's cascade covers it: revoking the device denies everything it signed.                                                                                                                                                                                                                                          | Read holders among those it granted stop at the next epoch (P-CAP-07) and keep what they already had (R4).                                                                                                                                                                                                      |
| 18  | A peer on the T0 allowlist changes its address                                                                                                     | Its packets are silently dropped until the allowlist is updated; to that peer the node looks offline.                                                                                                                                                                                                                                                                   | T2's capability-derived tokens remove the address dependency (§ 6.5.12).                                                                                                                                                                                                                                        |
| 19  | A destroyed owner device revives as a zombie: its key material is restored from a backup or used by a thief                                        | Its heads, old or new, are rejected by every verifier that has seen a newer term (P-CAP-17). Its new mints verify at chain-only verifiers until they expire, or until its certificate is revoked and the verifier learns of it, but they fail the grant-log check (§ 6.5.15). It cannot obtain new epoch keys once it loses owner-device standing (P-CAP-19, P-CAP-30). | If it still held the current term, a surviving device starts a new term at once; until b1 that is a root ceremony. A verifier that has not seen the newer term accepts the zombie's heads until it does.                                                                                                        |
| 20  | An A14 fallback should activate while the re-sharer is offline                                                                                     | The delegated chain is revoked, but the fallback stays dormant until B signs the activation, so C has no access in between.                                                                                                                                                                                                                                             | C keeps what it already holds (edge case 2). Only B can sign the activation, because the fallback lives in B's Space; the gap lasts until B is back (§ 6.5.13).                                                                                                                                                 |
| 21  | A lease refresh fails inside the grace window                                                                                                      | The holder keeps using and serving the grant and retries. A receipt within the grace period restores the lease as if nothing had happened; a refusal because the grant is denied ends it at once (P-CAP-16).                                                                                                                                                            | Only an exhausted grace period drops the grant (P-CAP-15). Prototype 15 measures the lapse rate under a flapping owner.                                                                                                                                                                                         |
| 22  | An issuer is revoked and also destroyed: an owner device whose certificate is revoked after its loss, or a delegating re-sharer whose node is gone | The revocation cascades to everything the issuer minted (P-CAP-13). If it was a re-sharer, its A14 fallbacks can no longer activate, because activation needs its signature (edge case 20).                                                                                                                                                                             | If it was an owner device, surviving devices re-mint the grants worth keeping from the grant log, after the fact, and holders accept them as new grants (P-CAP-20). Holders learn of the revocation through refused refreshes (P-CAP-16). Grants that never reached the grant log cannot be found and are lost. |
| 23  | A window expires while the holder is offline, and the holder returns after the grace period                                                        | The line is dormant, not revoked: the holder keeps the ciphertext and the epoch keys it already held (edge case 2) but cannot renew or decrypt later epochs. Recovery is the extension path, which needs the owner's action and the holder's nonce (P-CAP-27).                                                                                                          | Content sequenced after the last window the holder held stays unreadable even if the line is extended; extension restores access from the next epoch, not retroactively.                                                                                                                                        |
| 24  | The owner extends a line that was revoked while it slept                                                                                           | Refused: revocation closes the line, and a closed line is never extended (P-CAP-28). The app disables the action as soon as the denial is known, and a stale client's attempt fails at the first verifier.                                                                                                                                                              | The deny-list entry is prunable once the last issued window expires, so the refusal does not cost permanent state.                                                                                                                                                                                              |
| 25  | A head appears under a term that no owner ceremony authorised                                                                                      | The certificate verifies against the root, so chain-only verifiers accept the heads. Every owner device compares the highest term it has seen with the terms it signed or witnessed and raises an alert; a device holding the current term starts a new one as soon as it can reach the root.                                                                           | This is the compromised-root signature (§ 6.5.15). It is detectable, not preventable; recovery is a new Space with a new root.                                                                                                                                                                                  |
| 26  | The root medium is lost or destroyed                                                                                                               | Existing certificates keep working, sequencing continues under the current term, and live grants keep renewing, because device keys sign all of that. Device onboarding, term changes and any re-certification freeze permanently (§ 6.5.15).                                                                                                                           | There is no in-band replacement for a lost root: a new Space is the only path, which is why the medium is the one artefact with no copy in the system.                                                                                                                                                          |
| 27  | The recovery kit is opened after total device loss                                                                                                 | A new device is certified with the seed, the sealed key-service snapshot opens, the epoch keys are restored and ciphertext comes from providers. Anything sequenced after the snapshot was sealed needs epoch keys that the kit does not contain.                                                                                                                       | The kit is refreshed when the key service rotates; K2 envelopes on providers are the fallback for the gap. Prototype 18 rehearses the drill and measures how stale a kit may be.                                                                                                                                |

### 7.3 Technical risks

| Risk                                                                                                                     | Impact                                                                                                                          | Mitigation                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Mistakes in composing the cryptography: AEAD chunking, key wrapping, signature domain separation                         | Loss of confidentiality                                                                                                         | Audited crates only, explicit domain separation, test vectors, external review before the Phase 3 gate                                                                                                                                                                 |
| The owner loses their keys                                                                                               | E2EE data is lost for good                                                                                                      | A recovery kit and a multi-device root (A4); prototype the UX (§ 7.4)                                                                                                                                                                                                  |
| Bugs in the own sync protocol: lost updates, divergence                                                                  | Data loss                                                                                                                       | Single-writer sequencing; property tests; the Story 70 harness; shadow mode (Phase 2)                                                                                                                                                                                  |
| More metadata remains visible than expected                                                                              | Invariant 2 only partly met                                                                                                     | Leak tests per role (§ 7.5); padding and batching options (§ 6.5.8)                                                                                                                                                                                                    |
| Storage overhead from padding and from no deduplication across Spaces                                                    | Disk cost                                                                                                                       | Measure (§ 7.4); make padding a per-Space option                                                                                                                                                                                                                       |
| The sequencer (owner) is unavailable                                                                                     | Joins and writes stop while the owner is offline                                                                                | Accepted by design; a multi-device owner with one sequencer under term certificates and a bounded lease, and owner-device standing (A4, § 6.5.5); opt-in Mint delegates narrow the gap for joins (§ 6.5.7). Until b1, an unplanned takeover needs the root             |
| Event-store migration: new events, Cedar fields becoming historical                                                      | Replay fails                                                                                                                    | Replay tests on archived event logs before every removal (§ 7.5)                                                                                                                                                                                                       |
| Upstream `EventMask` semantics in iroh-blobs change again (the 0.103.1 fix)                                              | The blob gate is bypassed                                                                                                       | Keep `tests/blob_auth_security.rs` as a canary; exposure is limited to ciphertext                                                                                                                                                                                      |
| Running two stacks side by side in Phases 2–4                                                                            | Bugs at the boundary                                                                                                            | Per-Space version flags; time-box the overlap; remove in Phase 5                                                                                                                                                                                                       |
| P2 scope creep (economics, reciprocity)                                                                                  | Delay                                                                                                                           | A5 decided: no reciprocity, and nothing prepares for a ledger (§ 10.6)                                                                                                                                                                                                 |
| Build weight: another crate plus cryptography, in small-RAM containers                                                   | Out-of-memory builds                                                                                                            | The root `Cargo.toml:7-19` already trims debug info for this reason; the crate split helps incremental builds                                                                                                                                                          |
| Willow maturity (for watching C)                                                                                         | C cannot be re-scored                                                                                                           | Trigger 5; keep data shapes compatible (§ 6.4)                                                                                                                                                                                                                         |
| Existence-privacy tiers stall on the upstream surface (quinn-rs/quinn#2644, iroh's incoming filter, client DCID control) | The node stays scannable beyond what T0 and T1 hide                                                                             | OS-level knock (T1), the T0 allowlist and relay-only mode. iroh 1.4.1's best-effort ALPN inspection lowers the likelihood (§ 6.5.12); upstream asks (§ 6.15)                                                                                                           |
| Mint over-delegation, or a compromised Mint holder                                                                       | Authority spreads further than the owner intended                                                                               | Mint off by default; finite validity; attenuation only (P-CAP-03); chain revocation (P-CAP-13); mint records and chain audit keep every delegation attributable                                                                                                        |
| Dormant minting authority: an owner device lost or destroyed with its certificate unrevoked                              | Capabilities minted with its surviving key verify at chain-only verifiers until they expire                                     | Short lifetimes, the grant log, term certificates, periodic rotation and owner-device standing (§ 6.5.15); devices are retired by re-minting first (P-CAP-20). Residual: without the grant-log check, minting works until the capability lifetime expires (trigger 10) |
| Metadata growth and de-facto DoS: deny list, grant log, epoch keys, leases, manifest log, event store                    | Disk, memory and verification time grow without bound; one actor can inflate some of them cheaply                               | The growth laws and pruning rules of § 7.9; property tests under churn (§ 7.5); every open rule assigned to a canvas (§ 8)                                                                                                                                             |
| Chain visibility while A6 stays open                                                                                     | Providers that log presentations accumulate the delegation graph, the access map and activity patterns, and cannot unlearn them | The ladder L1–L3 kept ready; the Phase 2 holder-identity indirection; Mint off by default keeps chains short; trigger 9 (§ 6.5.16)                                                                                                                                     |
| The root medium is lost, or its key is compromised                                                                       | Loss freezes onboarding and term changes for good; compromise hands the attacker certification, terms and key release           | The root is on no online device and is used only in ceremonies (P-CAP-32); an unauthorised term jump raises an alert (edge case 25); recovery is a new Space; a split root stays an available option                                                                   |
| A grant line goes dormant while its holder still cares about it                                                          | Access lapses through silence rather than revocation                                                                            | Renewal is automatic on any contact (P-CAP-25); the owner app names the date and offers an extension (P-CAP-26, P-CAP-27); offline bundles cover planned absences                                                                                                      |
| Window expiry interacts badly with long offline periods                                                                  | A holder that is offline for longer than the maximum window loses access even though nothing was revoked                        | The maximum is configurable per Space (P-CAP-24); bundles extend the horizon in steps; the alternative — a token with no expiry — reopens the deny-list and zombie problems this rule closes                                                                           |

### 7.4 Prototype and measure before the decision is final

| #   | Prototype or measurement                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Decides                                                                                        |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| 1   | P0 exposure tests at runtime: a cross-namespace range query (F1), and a revoked peer reconnecting in `Open` mode (F2)                                                                                                                                                                                                                                                                                                                                                              | Confirms what was established from code and upstream PR text                                   |
| 2   | Manifest diff and convergence at 10,000 and 100,000 files: bytes, CPU, latency                                                                                                                                                                                                                                                                                                                                                                                                     | Manifest paging design; trigger 1                                                              |
| 3   | End-to-end latency of a change against the 3 s baseline                                                                                                                                                                                                                                                                                                                                                                                                                            | Trigger 1                                                                                      |
| 4   | Capability verification cost and token size per request, with trigger 2's threshold fixed **first**                                                                                                                                                                                                                                                                                                                                                                                | Format; trigger 2                                                                              |
| 5   | Chunked AEAD throughput and verified ciphertext ranges                                                                                                                                                                                                                                                                                                                                                                                                                             | Chunk size                                                                                     |
| 6   | ~~Deduplication: convergent (content-derived) keys versus random per-file keys, including the effect on renames and on equality leaks~~ **Decided in R8 (§ 14.4)** — was a choice between dedup laws; the answer is convergent, keyed from the Space secret and the plaintext hash.                                                                                                                                                                                                | Convergent keys. The rename effect is nil: content keys follow content, not path.              |
| 7   | Epoch rotation cost: re-wrapping versus re-encryption at realistic sizes                                                                                                                                                                                                                                                                                                                                                                                                           | A7; trigger 7                                                                                  |
| 8   | Possession audits: cost and false-positive rate of random range challenges                                                                                                                                                                                                                                                                                                                                                                                                         | Store contract terms                                                                           |
| 9   | Key-loss UX: recovery kit, multi-device root, the term handover, and the device retirement procedure (re-mint first, then revoke, P-CAP-20)                                                                                                                                                                                                                                                                                                                                        | A4 (handover); the retirement procedure; the recovery kit's contents (P-CAP-33)                |
| 10  | willow25 fit: do D's shapes map onto Willow'25 entries, and are its Ed25519 keys compatible with iroh NodeIds?                                                                                                                                                                                                                                                                                                                                                                     | Trigger 5 readiness                                                                            |
| 11  | irpc versus hand-rolled postcard framing for the Space ALPN                                                                                                                                                                                                                                                                                                                                                                                                                        | Framing                                                                                        |
| 12  | What a relay operator learns per role (Story 96)                                                                                                                                                                                                                                                                                                                                                                                                                                   | Relay-only mode                                                                                |
| 13  | Existence privacy: measure T0 and T1, and the best-effort T2 ALPN gate of iroh 1.4.1. Fingerprint the node before and after with QUIC scan tooling (quicmap, QScanner, JA4Scan-QUIC), confirm zero response packets to unauthorised probes, and test a ClientHello that spans several packets. Since R3, also compare the three knock-token variants (an ALPN entry, a TLS extension, an extension bound to the client's key share) and replay a captured ClientHello against each | A13; T2 readiness and its token variant; the existence-privacy risk (§ 7.3)                    |
| 14  | Isolated re-share: re-encryption throughput, and storage amplification compared with reusing ciphertext                                                                                                                                                                                                                                                                                                                                                                            | The cost of the default re-share mode (§ 6.5.13); A10                                          |
| 15  | Acceptance leases under a flapping owner: refresh success rate, receipt latency and the lapse rate when owner devices come and go, for several intervals and grace periods                                                                                                                                                                                                                                                                                                         | The A16 defaults: interval and grace (§ 6.5.14)                                                |
| 16  | Grant-log verification cost: bytes, CPU and latency per check at owner devices and at providers, the delay before a delegated mint reaches the log, and freshness when a verifier holds stale heads                                                                                                                                                                                                                                                                                | Whether the grant-log check becomes mandatory (§ 6.5.15, trigger 10)                           |
| 17  | Window renewal and dormancy under realistic contact: renewal success against the configured interval, the effect of proactive renewal at two thirds of a window, the dormancy and extension rate with a flapping holder, and the storage freed by a drop                                                                                                                                                                                                                           | The window defaults and retention (A17, § 6.5.17)                                              |
| 18  | Recovery-kit drill: build a kit, destroy every device, recover on a fresh host, measure how stale a kit may be before the newest epochs are lost, and time the ceremony itself                                                                                                                                                                                                                                                                                                     | The recovery-kit format, its refresh rule and its user-facing wording (P-CAP-33, edge case 27) |

### 7.5 Changes to the testing strategy

- **Property tests** (proptest) for manifest convergence and sequencing under reordering, duplication and loss.
- **Capability fuzzing:**
  - malformed chains, a wrong holder, expired tokens;
  - supersets of rights;
  - onward minting by holders without Mint, and Mint chains that widen rights, scope or validity;
  - descendants of a revoked ancestor (P-CAP-13).
- **Per-role wire leak tests.** For each role, capture what crosses the wire and assert that nothing beyond the documented residue (§ 6.5.8) is visible. The roles are Discover, Fetch, Read, Write, Mint, provider, backup peer, re-share recipient and unknown peer. A re-share recipient must see nothing that identifies the origin Space (§ 6.5.13). Under T0 or higher, an unknown peer must receive no response packet at all (§ 6.5.12).
- **Fault injection:**
  - owner offline;
  - a provider withholding heads;
  - revocation in the middle of a transfer;
  - rotation in flight;
  - a revived zombie owner device (edge case 19);
  - a fallback activating while the re-sharer is offline (edge case 20);
  - an owner flapping during lease refreshes (edge case 21).
- **Story 70 harness, extended** to the owner, reader, backup and storage-provider roles. It is the parity gate for Phases 3–5.
- **Cryptographic test vectors** (fixed keys produce fixed ciphertexts), plus an external review before the Phase 3 gate.
- **Replay tests.** Archived event logs must replay to the same projections after Cedar is reduced and after the new events are introduced.
- **ClientHello replay test.** Capture a ClientHello that carries a live knock token and replay it, both byte-identical and transplanted into a fresh ClientHello, against each token variant (§ 6.5.12). Variant 3 must always reject the transplanted token, and the byte-identical replay too when its replay cache is on.
- **Lease expiry and grace.** With a simulated clock: a lease refreshed inside its interval stays active; a refresh that fails inside the grace window keeps the grant; an exhausted grace period drops it, leaving the synced bytes in place (freeing them is the holder's own decision); a refusal because of a denial ends it at once; and a drop adds no deny-list entry (P-CAP-15, P-CAP-16).
- **Windows, lines and dormancy.** With a simulated clock: a window renews on any contact and proactively at two thirds; a line is dormant once its window plus grace passes without a successor; an extension without the holder's nonce is refused; an extension of a revoked line is refused; a deny-list entry naming a line id rejects every later cycle; and the entry prunes after the last window expires (P-CAP-24…P-CAP-29).
- **Unexpected terms.** A device that witnesses a term it never signed and no ceremony produced raises an alert, and a device holding the current term starts a new one as soon as it reaches the root (edge case 25).
- **Recovery drill.** From a kit and no surviving device, recover authority and content keys on a fresh host, and measure what a stale kit loses (prototype 18).
- **Device retirement ordering (P-CAP-20).** Re-mint then revoke keeps every logged grant valid; revoke first cascades to all of them; a grant missing from the grant log dies with the revocation; descendants of a re-minted Mint grant die unless their delegate re-minted them.
- **Sequencer terms and signatures (P-CAP-17 to P-CAP-19, P-CAP-30).** Two devices with overlapping term certificates: heads under the lower term are rejected once the higher term is seen; a lease lapse resumes the same term on the same device, while a different device needs a new certificate; writer signatures still verify after re-sequencing under a new term; a device without owner-device standing receives no epoch key, and no non-sequencer device confers standing.
- **A14 fallback bounds (P-CAP-21).** An activated fallback carries only Read and Fetch on the re-sharer's own Space, never content sequenced on the origin after the revocation instant, and an unsigned activation grants nothing.
- **Growth and pruning property tests.** Under random churn of mints, renewals, revocations and expiries, the deny list and the set of live grants stay bounded, and no deny-list entry is pruned while a descendant can still be presented (P-CAP-22, § 7.9).
- **Conventions kept:**
  - integration-style tests with real filesystem semantics (`TempDir`), per the backend instructions;
  - every new test carries a `Spec:` annotation with statement ids.

### 7.6 Documentation gaps

| Gap                                                                                         | Action                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `spec/design-principles.md` is referenced but missing (§ 1.2)                               | Create `specs/design-principles.md` holding Invariants 1–3 as normative statements, or fix the older index to point at `specs/authorization.md` § "Directional Trust Model". Invariant 1 goes in its restated form, adopted in R3 (§ 10.1)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Drift found during verification (§ 4.7)                                                     | Fix in Phase 0                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Spec changes for D                                                                          | Update four specs: `specs/authorization.md` (capabilities, rights **without** Mint (R8, § 14.3), verifier checks, re-share mode isolated only, read-revocation semantics, edge case 2; **since R8 also** the seed/`root`/`K`/`S` hierarchy, path scope as a Write-only field, quorum head read and the no-oracle blob gate; since R3 also Serve activation, the A14 fallback _(moot in R8)_, the acceptance lease, the device retirement procedure and the chain-visibility level, L0 until A6 is decided); `specs/sync-reconciliation.md` (manifest, sequencing, no sentinel; since R3 also terms, the bounded sequencer lease and writer-signed operations); `specs/space-identity.md` (the Space id becomes **`K`**, a random identity key certified by a seed-derived root — **not** the root public key, R8 § 14.1); `specs/ticket-lifecycle.md` (mint-on-claim, caveats). |
| No standalone protocol spec for `kinhive-protocol`                                          | Write it alongside Phases 1–3, independent of the code; it is also the vehicle for upstream engagement (§ 6.5.1, § 6.15)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| New recurring patterns (capability check before payload, mint-on-claim, encrypted manifest) | Update `.github/patterns-inventory.md` when they land                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Backend architecture description                                                            | Update `packages/backend/README.md` and the boundary list in `.github/copilot-instructions.md` (`src/protocol/`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

### 7.7 Open questions and unverified items

| Item                                                                                           | Status                                                                                                                                                                                                                                                                                                    |
| ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| lait                                                                                           | crates.io 0.4.8 exists; the repository link returned 404. Its design is taken from the brief (_per brief_).                                                                                                                                                                                               |
| p2panda-auth 0.7.1, p2panda, Peernet, iroh-lighthouse, iroh-gossip-discovery, federation-net   | Listed in the brief and not evaluated. By the brief's own descriptions none carries an authority model that would change the decision.                                                                                                                                                                    |
| iroh-http                                                                                      | Not found on crates.io; repository not evaluated                                                                                                                                                                                                                                                          |
| "Road to 1.0" blog content                                                                     | Cited from the brief, not re-fetched (_per brief_)                                                                                                                                                                                                                                                        |
| Cryptography library choice (AEAD, key encapsulation, signatures)                              | Open; a Phase 2 and 3 canvas decision, with a review plan                                                                                                                                                                                                                                                 |
| Willow'25 key compatibility with iroh NodeIds (Ed25519)                                        | Unverified (§ 7.4 item 10)                                                                                                                                                                                                                                                                                |
| Holder binding in biscuit-auth                                                                 | Not bound to a holder by default; the cleanest binding (an authority fact versus a third-party block) is not verified                                                                                                                                                                                     |
| Convergent versus random content keys                                                          | **Decided in R8 (§ 14.4): convergent.** No longer a prototype.                                                                                                                                                                                                                                            |
| What a relay learns per role                                                                   | Prototype (§ 7.4 item 12)                                                                                                                                                                                                                                                                                 |
| Multi-device owner                                                                             | Decided in R3 (A4, § 10.5) and completed in R4 (§ 11): one sequencer under a term certificate and a bounded lease. A change of sequencing device is a root ceremony; a restart, a reboot or a lease lapse keeps the term, and the certificate format reserves a device set for a later automatic handover |
| `max_sync_rounds`, `SyncStuckDetector`                                                         | Named in the brief, absent from the repository (§ 4.4)                                                                                                                                                                                                                                                    |
| F1 and F2 at runtime                                                                           | Established from code and the upstream PR text, not reproduced (§ 7.4 item 1)                                                                                                                                                                                                                             |
| Status of Willow Confidential Sync                                                             | Proposal, as of the fetch for this analysis; it may change (trigger 5)                                                                                                                                                                                                                                    |
| quinn-rs/quinn#2644 (`Incoming::handshake_bytes()`)                                            | Open and not merged as of 2026-10-20. The robust form of T2 depends on it or on an iroh equivalent (§ 6.5.12)                                                                                                                                                                                             |
| Best-effort ALPN inspection in iroh 1.4.1 (`Incoming::decrypt()`, `DecryptedInitial::alpns()`) | Verified in the source, not measured. Behaviour with a ClientHello that spans several packets, under iroh's TLS configuration, is unverified (prototype 13)                                                                                                                                               |
| Client control of the first Initial DCID in iroh                                               | noq has `ClientConfig::initial_dst_cid_provider`; iroh 1.4.1 does not appear to expose it (code search only). T1 depends on it                                                                                                                                                                            |
| TLS Encrypted Client Hello (ECH) in noq and iroh                                               | Unknown and unverified. It would hide the knock token from on-path observers; an upstream question (§ 6.5.12, § 6.15)                                                                                                                                                                                     |
| Cost of the grant-log check                                                                    | Not measured; its availability and freshness cost is open (prototype 16)                                                                                                                                                                                                                                  |
| Whether the grant-log check becomes mandatory at every verifier                                | Open; decided after prototype 16, or by trigger 10 (§ 6.5.15)                                                                                                                                                                                                                                             |
| Lifetimes of device certificates and of the key-release role                                   | **Settled in R4** (§ 6.5.15, P-CAP-30, P-CAP-31): certificates never expire and are revoked explicitly; the key-release role is bounded at 90 days by default and issued only by the current sequencer **Superseded in R9 (§ 15): owner-device standing replaces the role.**                              |
| The root medium and its recovery                                                               | **Settled in R4** (§ 6.5.15, P-CAP-32, P-CAP-33): a single offline medium by default, with a split root and a hardware key as unplanned options. Open: how stale a kit may be before it loses the newest epochs (prototype 18, edge case 27)                                                              |
| BBS+ and zero-knowledge proof libraries in Rust                                                | Not evaluated; needed only for rung L3 (§ 6.5.16)                                                                                                                                                                                                                                                         |

### 7.8 Acceptance-criteria coverage (the brief's required content)

| AC# | Requirement from the brief                                                                                                                                                                          | Addressable? | Where                                          | Gaps / notes                                                                                                                                  |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | 2–4 candidates, including (a) keep and consolidate, (b) own manifest protocol keeping iroh-blobs, (c) radical or Willow-based, (d) better, each with a stack diagram, pros and cons, and invariants | Yes          | § 6.2–6.5                                      | B and D both answer (b): B with ACL authority, D with capabilities. D is also (d).                                                            |
| 2   | (b) in detail: manifest snapshots, hashes, signed owner-authored edges, convergence, write sync                                                                                                     | Yes          | § 6.5.3, § 6.5.5                               | Convergence cost is measured in § 7.4                                                                                                         |
| 3   | Where iroh-rings, iroh-http and kith-style patterns fit                                                                                                                                             | Yes          | § 6.5.10                                       | iroh-http unverified (§ 7.7)                                                                                                                  |
| 4   | Cedar decision; Cedar as an engine versus capabilities as the object model                                                                                                                          | Yes          | § 6.10                                         | —                                                                                                                                             |
| 5   | Future-fit scoring against P1, P2, P3 with the disqualifier                                                                                                                                         | Yes          | § 6.7                                          | —                                                                                                                                             |
| 6   | Rights-mapping table                                                                                                                                                                                | Yes          | § 5.6                                          | —                                                                                                                                             |
| 7   | E2EE key-flow diagram for every candidate claiming P2 or P3                                                                                                                                         | Yes          | § 6.2 (A+), § 6.3 (B), § 6.4 (C2), § 6.5.4 (D) | Pure A claims neither                                                                                                                         |
| 8   | Fate of iroh-gossip                                                                                                                                                                                 | Yes          | § 6.8                                          | —                                                                                                                                             |
| 9   | Effect on Stories 96–99 and on the revocation and entitlement model                                                                                                                                 | Yes          | § 6.9, § 6.5.6                                 | —                                                                                                                                             |
| 10  | One clear recommendation grounded in the invariants                                                                                                                                                 | Yes          | § 6.12                                         | —                                                                                                                                             |
| 11  | Phased migration sketch                                                                                                                                                                             | Yes          | § 6.13                                         | —                                                                                                                                             |
| 12  | Falsification note                                                                                                                                                                                  | Yes          | § 6.14                                         | —                                                                                                                                             |
| 13  | Risks and gaps, including what must be prototyped (Willow maturity, own-protocol effort areas, testing strategy)                                                                                    | Yes          | § 7.3–7.5                                      | —                                                                                                                                             |
| 14  | Consequence 1: E2EE with key distribution separate from transport; effect on `blob_auth`, multi-source download, content announce, conflicts and filesystem materialisation                         | Yes          | § 6.5.4, § 6.5.9                               | —                                                                                                                                             |
| 15  | Consequence 2: capability-shaped rights, and who mints or attenuates each                                                                                                                           | Yes          | § 5.5, § 6.5.2                                 | A1 resolved in R2 (opt-in Mint)                                                                                                               |
| 16  | Consequence 3: key revocation compared with kith and lait                                                                                                                                           | Yes          | § 6.5.6                                        | lait per brief                                                                                                                                |
| 17  | Consequence 4: third parties cannot read or grant; the cost of "minimal" metadata                                                                                                                   | Yes          | § 6.5.7, § 6.5.8                               | —                                                                                                                                             |
| 18  | Consequence 5: the mirror set is the provider set (Stories 96–99)                                                                                                                                   | Yes          | § 6.5.7, § 6.9                                 | —                                                                                                                                             |
| 19  | Side-by-side comparison diagram                                                                                                                                                                     | Yes          | § 6.6                                          | —                                                                                                                                             |
| 20  | The `spec/design-principles.md` gap recorded                                                                                                                                                        | Yes          | § 1.2, § 7.6                                   | —                                                                                                                                             |
| 21  | "Did the iroh upgrade unlock something?" and "Do new libraries do it better?"                                                                                                                       | Yes          | § 6.11                                         | —                                                                                                                                             |
| 22  | Claims verified in the repository or cited                                                                                                                                                          | Partial      | Throughout; Appendix A                         | Unverified items listed in § 7.7                                                                                                              |
| 23  | Review point 1: is Cedar still necessary; use it more and hand-write less, or use something else?                                                                                                   | Yes          | § 6.10, § 9.1                                  | Deleted at Phase 5 by default; keeping it needs Story 33's justification                                                                      |
| 24  | Review point 2: hide the node's existence from port scans and timing probes                                                                                                                         | Partial      | § 6.5.12, § 9.2                                | T0 today; T1 needs client DCID control; T2 best-effort until prototype 13; traffic analysis stays out of reach                                |
| 25  | Review point 3: transitive re-share where C sees only B's share and nothing about A                                                                                                                 | Yes          | § 6.5.13, § 9.3                                | Re-encryption cost (prototype 14); A9, A10                                                                                                    |
| 26  | Review point 4: delegated minting, permissions in both A and B, HA cluster management                                                                                                               | Yes          | § 5.5, § 6.5.2, § 6.5.13, § 9.4                | Invariant 1 rewording adopted in R3 (§ 10.1); mint depth deferred behind A6 (A11)                                                             |
| 27  | Review point 5: is a separate Delete needed when Write can rewrite to null?                                                                                                                         | Yes          | § 5.5, § 6.5.5, § 9.5                          | Write stays destructive within its scope; create-only caveat reserved, outside v1                                                             |
| 28  | Review points 6–8: upstream contribution, a reusable library, multi-writer CRDT merge                                                                                                               | Yes          | § 6.15, § 6.5.1, § 6.5.5, § 9.6–9.8            | CRDT mode staged behind trigger 3 (A12); A12 deferred in R3                                                                                   |
| 29  | R3: a holder-side acceptance lease (A16): its shape, the configurable interval, the any-owner-device receipt, why it is not revocation, its cost and the A6 synergy                                 | Yes          | § 6.5.14, § 10.16                              | Default interval and grace from prototype 15                                                                                                  |
| 30  | R3: a fallback to an isolated Space on chain revocation (A14)                                                                                                                                       | Yes          | § 6.5.13, § 10.15                              | Needs the re-sharer online; freshness frozen at revocation                                                                                    |
| 31  | R3: sequencer handover (A4) and the loss, destruction or compromise of an owner device, with the retirement procedure                                                                               | Yes          | § 6.5.5, § 6.5.15, § 10.5, § 10.18             | Term certification with the root offline is open (§ 7.7); grant-log check cost (prototype 16)                                                 |
| 32  | R3: growth laws and de-facto DoS; easier starts and migration ladders                                                                                                                               | Partial      | § 7.9, § 6.16, § 10.20                         | Several pruning rules are open and assigned to canvases (§ 8)                                                                                 |
| 33  | R3: three knock-token variants and the replay test                                                                                                                                                  | Partial      | § 6.5.12, § 7.4, § 7.5, § 10.19                | Measured by prototype 13; ECH support unknown                                                                                                 |
| 34  | R3: capability-chain privacy and its migration ladder (A6)                                                                                                                                          | Partial      | § 6.5.16, § 10.7                               | Deferred by the owner; L0 stands                                                                                                              |
| 35  | R4: a grant that reads as "no expiry" while every token has a bounded window, with dormancy and an explicit extension (A17)                                                                         | Yes          | § 6.5.17, P-CAP-24…P-CAP-29                    | Defaults and retention from prototype 17                                                                                                      |
| 36  | R4: how a new term is certified while the root stays offline, and what a restart costs                                                                                                              | Yes          | § 6.5.5, P-CAP-17, § 11.1                      | The reserved device set is unused until a later handover                                                                                      |
| 37  | R4: lifetimes of device certificates and of the key-release role (A18)                                                                                                                              | Yes          | § 6.5.15, P-CAP-30, P-CAP-31                   | The confirmation prompt is application policy, not a protocol guarantee **Superseded in R9 (§ 15): owner-device standing replaces the role.** |
| 38  | R4: where the root lives and what a recovery code contains (A19)                                                                                                                                    | Yes          | § 6.5.15, P-CAP-33, § 6.16                     | Kit staleness measured by prototype 18                                                                                                        |
| 39  | R4: what the design shares with a blockchain, and what it does not                                                                                                                                  | Yes          | § 6.17                                         | —                                                                                                                                             |
| 40  | R4: co-ownership parked with an explicit gate before the Phase 4 canvas (A15)                                                                                                                       | Yes          | § 7.1, § 8, § 11.7                             | The threshold-root analysis is the gate's deliverable                                                                                         |

Rows 23–28 come from the owner review (R2, § 9), rows 29–34 from Q&A round 2 (R3, § 10), and rows 35–40 from Q&A round 3 (R4, § 11), not from the original brief.

### 7.9 Growth laws and de-facto DoS

Every artefact that this design accumulates is paid for by someone, in disk, memory or verification time. An artefact without a pruning rule is a slow denial of service even without an attacker. One that a single actor can grow cheaply is a fast one. The table states, per artefact, how it grows, when it shrinks, and who can inflate it. Rules marked **Decided** come from the R3 and R4 decisions. Rules marked **Open** are not decided yet; the candidates named there are proposals for the canvases, not rules.

| Artefact                              | Growth law                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Pruning or compaction rule                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Can one actor force unbounded growth cheaply?                                                                                                                                                                                                                      | Mitigation                                                                                                                                                                                                                                                                                                                                               |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Capability tokens and verifier caches | One token per grant per holder, plus one per renewal. Chain length grows with mint depth. Verifier caches grow with live sessions                                                                                                                                                                                                                                                                                                                                                                                                            | Tokens are discarded at expiry or when a renewal supersedes them; caches are evicted with their sessions                                                                                                                                                                                                                                                                                                                                                                                           | Yes, a Mint holder: minting is offline and cheap, and every presentation costs verifier CPU. Until A11 is decided, chain depth is unbounded too                                                                                                                    | Mint is off by default; the depth cap is decided with A11 (§ 10.12); per-session verification caching (trigger 2). Per-issuer mint quotas in the mint policy: **Open**                                                                                                                                                                                   |
| Deny list                             | One entry per revocation. Chain revocation makes one entry cover every descendant (P-CAP-13), so the list grows with revocations, not with descendants                                                                                                                                                                                                                                                                                                                                                                                       | **Decided (P-CAP-22):** an entry is pruned once every descendant capability has expired, that is at the revoked capability's expiry plus the allowed clock skew, and, where a maximum capability lifetime applies, never later than the revocation time plus that maximum plus skew. Entries for capabilities without expiry never qualify, and since R4 no capability is issued without one (P-CAP-24), so every entry qualifies. Dropping entries already covered by a denied ancestor: **Open** | Yes, an issuer with Mint: it may revoke what it minted, so a mint-and-revoke loop adds entries that live until their expiry, or forever for grants without expiry                                                                                                  | Revoking the looping Mint holder collapses its subtree into one entry. Per-issuer revocation quotas: **Open**. Whether user-facing grants carry a long finite expiry rather than none, so that their entries can be pruned too: **decided in R4 (P-CAP-24, P-CAP-28)** — every window expires, and revoking a line closes it, so its entry always prunes |
| Grant (mint) log                      | One record per mint, renewal and re-mint (P-CAP-20), for the life of the Space                                                                                                                                                                                                                                                                                                                                                                                                                                                               | **Open.** Records of expired capabilities no longer verify anything, but audit and retirement read the log. Compacting the verifiable log to live grants, with the rest archived, is the candidate (Phase 2 canvas)                                                                                                                                                                                                                                                                                | Yes, a Mint holder: every mint it reports lands in the owner's log. Short third-party TTLs also grow it with time, but that is owner-driven                                                                                                                        | Per-issuer mint quotas (**Open**); the depth cap (A11)                                                                                                                                                                                                                                                                                                   |
| Epoch key history                     | One key per epoch: a new epoch per Read revocation (P-CAP-07) and per scheduled rotation (§ 6.5.15). K2 adds one envelope per Read holder per epoch                                                                                                                                                                                                                                                                                                                                                                                          | **Decided (P-CAP-23):** an epoch key is retained while content under that epoch exists, and is destroyed by purge (crypto-shredding)                                                                                                                                                                                                                                                                                                                                                               | Yes, a Mint holder that also holds Read: a loop of minting and revoking Read capabilities forces a rotation each time, with its key, re-wrapping work and K2 envelopes                                                                                             | Rotation coalescing, one rotation per interval for a batch of revocations, at the price of a longer window for the just-revoked reader: **Open**. Skipping the rotation when no key was ever released to the revoked holder: **Open**. Revoking the looping Mint holder                                                                                  |
| Discovery records                     | One address record per endpoint while publication is on; per-Space endpoint keys (L1) multiply them. Activating serving publishes nothing by itself: it changes which requests a node answers, not what anyone can look up. A provider record exists only when a holder of a frozen Space chooses to publish one; it names one node and is signed by that node's endpoint key. An owned Space has no published provider record: a holder's holding is revealed to a peer only by that holder's own act — its traffic, or a record it signed. | Outside kinhive's control: public discovery services and third-party caches expire records on their own TTLs, and residual records may outlive deactivation (P-CAP-14)                                                                                                                                                                                                                                                                                                                             | Not in kinhive's own state. A provider record can only be added by the node it names, because the record is signed by that node's key; a sybil is still one fresh NodeId away, since NodeIds are free, so only the provider-set cap and index rate limits bound it | Short record TTLs; relay-only mode and T0 publish nothing (§ 6.5.12). A per-Space cap on the provider set: **Open**                                                                                                                                                                                                                                      |
| Acceptance leases                     | One local record per accepted grant, at the holder                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | **Decided (P-CAP-15):** a lease is pruned at expiry, whether by lapse after grace, by the holder's drop or by revocation                                                                                                                                                                                                                                                                                                                                                                           | Only if the holder auto-accepts grants: accepting is the holder's decision, so an issuer cannot push leases onto it                                                                                                                                                | Accept only grants the holder requested or approved. A cap on pending offers per issuer: **Open**                                                                                                                                                                                                                                                        |
| Manifest log                          | One signed head and one writer-signed operation (P-CAP-18) per sequenced change; history pages are kept for earlier versions and undelete                                                                                                                                                                                                                                                                                                                                                                                                    | **Open.** Snapshot compaction (current pages plus a checkpointed head chain) is the candidate. How much history undelete, audit and Story 91 need is a Phase 4 canvas decision. Purge removes the content keys (P-CAP-23)                                                                                                                                                                                                                                                                          | Yes, a Write holder: many small operations within its scope, each a head and a log entry. Create-only writers can create many paths                                                                                                                                | The owner checks every operation when sequencing it (P-CAP-11), so per-writer quotas and rate limits fit there: **Open**. Store quotas bound the ciphertext but not the log                                                                                                                                                                              |
| Audit and event store                 | One domain event per mint, renewal, revocation, term change, fallback activation and sequenced write                                                                                                                                                                                                                                                                                                                                                                                                                                         | **Open.** Event sourcing keeps every event; projection snapshots with archival are the candidate                                                                                                                                                                                                                                                                                                                                                                                                   | Partly: every remote action that ends in an event, such as reported mints and writes. Lease refreshes would add one event per refresh if they were recorded                                                                                                        | Per-peer rate limits at the Space ALPN; snapshots and archival: **Open**. Whether lease refreshes are recorded at all: **Open**; a repeated refresh within a receipt's validity can be answered with the same receipt                                                                                                                                    |

| Artefact               | Growth law                                                                                                             | Pruning or compaction rule                                                                                                             | Can one actor force unbounded growth cheaply?                             | Mitigation                                                                                                                                                    |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Capability windows     | One record per issued window per grant line: about four a year at the three-month default, more with a shorter maximum | **Decided (P-CAP-29):** expired windows are kept for 90 days, then archived out of the hot state, and the line is forgotten after that | Yes, an owner or a Mint holder: every renewal it triggers writes a record | Renewals are records, not domain events; only issuance, extension, dormancy and revocation are events (**decided in R4**). Per-grant renewal quotas: **Open** |
| Window-renewal traffic | One renewal per window per grant, plus proactive renewals at two thirds while the holder stays online                  | Nothing accumulates at the owner beyond the window records; at the holder the current window replaces the previous                     | Not really: a holder renews only what it already holds                    | Batched renewals on contact, where one round trip returns lease, window and receipt together (§ 6.5.14)                                                       |
| Offline bundles        | Up to four pre-issued windows per grant when the owner opts in                                                         | **Decided:** a bundle is consumed in order and pruned as it is used, and it cannot be topped up without contact                        | Yes, an owner: issuing a bundle is a local action                         | The bundle size is capped, four by default, and a bundle moves the dormancy horizon out without removing it (**decided in R4**, § 6.5.17)                     |

Ciphertext itself is bounded by Store quotas (P-CAP-10) and is not repeated here. The property tests in § 7.5 check that the deny list and the set of live grants stay bounded under churn. § 8 assigns every **Open** rule to a canvas.

---

## 8. Ready for REASONS Canvas

The candidate decision is made: the owner confirmed D in R3 (§ 10.1). The analysis is not yet canvas-ready for every phase: each open item below must be closed before the canvas named with it. Phase 0 can start immediately.

**Owner decisions**

- [x] The owner confirms Candidate D, or names another candidate with the reason it is preferred. **Confirmed in R3** (§ 10.1).
- [x] Ambiguities A2–A7 are answered, or their defaults accepted (§ 7.1); A1 was resolved in R2. **Settled in R3, except A6:** A2 is option c, A3 and A7 keep their defaults, A4 is option a prepared for b1, A5 is no reciprocity,. A6 is deferred (below).
- [x] The owner confirms the Invariant 1 rewording that delegated minting needs (§ 9.4, § 9.9). **Adopted in R3** (§ 10.1) — **and then made moot in R8 (§ 14.3): the Mint right and the delegated re-share mode are withdrawn, so this item no longer authorises anything.** It stands as the record of what R3 decided: "Authority originates only at owner keys and is only ever attenuated; delegation never amplifies authority, and revocation authority always stays on the granting side (an issuer can revoke its own grants, cascading to everything minted under them)."
- [x] Ambiguities A9–A13, raised by the owner review, are answered or their defaults accepted (§ 7.1). **Settled in R3, except A11:** A9, A10 and A13 keep their defaults, and A12 is deferred, not rejected, with trigger 3 live (§ 10.10–10.14). A11 is deferred behind A6 (below).
- [ ] **A6, chain privacy — deferred by the owner, decision pending.** It blocks no canvas: L0 stands, and the Phase 2 canvas designs the holder-identity indirection in entitlements so that L1 stays cheap (§ 6.5.16). Trigger 9 reopens it.
- [ ] **A11, mint depth — moot since R8 (§ 14.3), no chain exists. Kept struck rather than deleted so the A6 discussion keeps its history.** It no longer gates the Phase 2 canvas, because Mint is off by default. That canvas should keep the per-grant option open, for example with an optional depth caveat reserved in the format (§ 10.12).
- [x] **A15, co-ownership — closed in R6 (§ 12): not a requirement.** Isolated re-share and the split kit cover the use cases, and the HA cluster is one owner with several devices rather than co-owners; the delegated Mint and delegated Revoke routes cited here no longer exist (R8, § 14.3); threshold root and 1-of-n are rejected with trigger 11 as the reopening condition. Phase 4's canvas must still ship the root-succession record (§ 12).

**Measurements**

- [ ] Thresholds for triggers 1, 2 and 7 are fixed **before** any prototype runs (§ 6.14).
- [ ] Prototypes 1–7 are measured (§ 7.4). Items 8–18 can follow, ahead of the phases that need them: 15 before the acceptance-lease defaults are fixed, 16 before the grant-log check is made mandatory or dropped, 17 before the window defaults and retention are frozen, and 18 before the recovery kit's wording and refresh rule ship.

**Cryptography**

- [ ] The cryptography library set is chosen, and an external review plan is agreed (§ 7.3, § 7.7).

**Planning artefacts**

- [ ] Stories are sliced per phase with `/spdd-story` into `requirements/`, each with a `## Status` section carrying `State:` and `Readiness:`.
- [ ] **R8 is settled but not yet implemented (§ 14).** The readiness gate below was written against R4 and still reads D with delegated minting. Before Phase 2 starts, re-read it against § 14: `Mint`, the delegated re-share mode, the A14 fallback and A11 are gone; `path scope` is Write only; identity is `seed → root → K`, with `S` deferred; freshness is a quorum head read.
- [ ] Spec changes are listed per phase (§ 7.6), and every new test plan names its `Spec:` statements.
- [ ] A `.github/patterns-inventory.md` update is planned for the phases that introduce new recurring patterns.
- [ ] Every **Open** rule of the growth analysis (§ 7.9) has a canvas owner. Phase 2: verifier caches and per-issuer mint quotas; the deny-list rules (covered entries, revocation quotas, a finite expiry for user-facing grants); grant-log compaction; the cap on pending offers; event-store snapshots, and whether lease refreshes are recorded. Phase 3: rotation coalescing and skipped rotations. Phase 4: manifest compaction and per-writer quotas. Phase 6: the cap on the provider set.
- [ ] The lifetimes of device certificates and of the key-release role, and how new terms are certified while the root stays offline, **are settled in R4** (§ 11, P-CAP-17, P-CAP-30, P-CAP-31): a root ceremony only when the sequencing device changes, certificates without expiry, and a bounded role issued by the current sequencer. The Phase 3 and Phase 4 canvases consume these rules rather than re-deciding them. **Superseded in R9 (§ 15): owner-device standing replaces the role.**

**Delivery**

- Phase 0 ships as **SPDD lightweight**, with a dated entry in `spdd/review/lightweight-waiver.md`. Every later phase gets its own **SPDD full** REASONS Canvas in `spdd/prompt/` that links back to this analysis, and is committed together with its code.

---

## 9. Owner review round 1 — responses and design adjustments (R2)

The owner reviewed this analysis in PR #102 and raised eight points. Each subsection below gives the gist of one point, the decision adopted and where the document changed. **The review did not change the candidate choice:** D stands, extended as summarised in § 6.12. Where a fork remains the owner's, it is recorded as an ambiguity with its default (§ 7.1) and as an item on the § 8 checklist.

> **R3 note:** this section is the record of R2 and is kept as written. Where R3 settled an item that it left open, § 10 records the decision and supersedes it: the Invariant 1 restatement (§ 9.4, § 9.9) is adopted, and A9–A13 are answered or deferred.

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

- **The observation is correct, and no vocabulary can fix it.** Within its path scope, Write is inherently destructive. The real protections are path-scope attenuation, owner-sequenced history (every earlier version stays in the manifest history with its content key unless purged) and a new optional **create-only** caveat on Write. A create-only holder may create new paths but never overwrite existing ones, which is the true drop-box protection.
- **Delete is still not a write of nothing.** At the manifest level, a tombstone removes the entry from the snapshot, while a written-empty entry is a 0-byte file. They differ in UX, in mirror and retention semantics (Story 91's opt-out of destructive operations), and in undelete and audit behaviour.
- **Delete stays a separate right, granted together with Write by default.** That buys least privilege: Write without Delete for append-only folders, and Delete without Write for cleanup roles. It also gives Story 91 a clean hook. Purge stays owner-only crypto-shredding (A3).

**What changed.** The Write and Delete rows of § 5.5; the caveat fields in § 5.3 and § 6.5.2; "Write, Delete and create-only" in § 6.5.5; the Story 91 row of § 6.9; A3 (§ 7.1); edge cases 14 and 15 (§ 7.2); AC 27.

**Reversed 2026-11-19:** the owner folded removal into `Write` — there is no separate `Delete` right; the create-only caveat stays reserved and outside v1.

### 9.6 Point 6 — where to contribute upstream

> **Owner (gist):** "Contribute to Willow, Automerge, UCAN or Meadowcap — or to iroh?"

**Decision adopted.** iroh first: it has the highest value, and the work is tractable and PR-shaped. The asks are the existence-privacy surface (quinn-rs/quinn#2644, then ClientHello bytes in iroh's incoming filter), an iroh-docs release with the F1 and F3 fixes plus a per-peer and per-namespace authorization hook, and lifting iroh-docs' iroh-blobs pin. Willow and Meadowcap get spec-level engagement only: confidential sync, deny-list and chain revocation, and chain-visibility control for re-shares. D keeps Willow-compatible shapes, and kinhive does not volunteer to build and maintain WGPS sync upstream unless the project bets on Willow; that would be C2's largest risk under another name. UCAN is skipped, because its Rust implementations are stale and its spec is DID-centric. Automerge matters only to the CRDT mode behind trigger 3. The generalised crate (point 7) is the vehicle for all of it.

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
| 2   | Point 4 and the literal wording of Invariant 1 ("Permissions must NEVER propagate peer-to-peer") | Delegated minting is peer-to-peer propagation, unless the invariant is restated as no amplification, owner-rooted authority and granting-side revocation.                      | **Resolved in R3:** the restatement was adopted (§ 10.1)                                                                            |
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
  PT4 ---|resolved in R3 - restatement adopted| INV1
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
- **§ 7.1 Ambiguities:** A1 resolved; A3 amended; A9–A13 added.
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

## 10. Owner Q&A round 2 — decisions and design adjustments (R3)

> **R4 note:** this section is the record of R3 and is kept as written, including the items it left open. Where R4 settled them, § 11 supersedes it: term certification (§ 11.1), grant expiry replaced by bounded windows (§ 11.2, § 11.3), device-certificate and key-release-role lifetimes (§ 11.4), and the root's storage and recovery kit (§ 11.5).

In a second walkthrough of R2, the owner answered the ambiguities left open in § 7.1 and raised two design items of his own, both approved: a fallback to an isolated Space when a delegated chain is revoked (A14), and a holder-side acceptance lease (A16). Each subsection below gives the gist of one answer, the decision adopted and where the document changed. The gists paraphrase the walkthrough; only quotation marks mark the owner's own words. **The owner confirmed Candidate D.** What stays open is listed on the § 8 checklist and in the R3 summary at the end of § 10.21.

### 10.1 Candidate D and Invariant 1

> **Owner (gist):** Candidate D is confirmed, and the proposed restatement of Invariant 1 is approved.

**Decision adopted.** D is the decision, no longer only the recommendation; the Status field and § 8 record it. Invariant 1 is restated in the wording proposed in § 9.4, which is now adopted:

> "Authority originates only at owner keys and is only ever attenuated; delegation never amplifies authority, and revocation authority always stays on the granting side (an issuer can revoke its own grants, cascading to everything minted under them)."

The withdrawal clause of R2 is void. Had the literal wording stayed, the Mint right and the delegated re-share mode would have been withdrawn (§ 9.4); both now stand, off by default. With Mint off, authority never propagates peer to peer at all, exactly as before R2.

**What changed.** The title block (revision note, Status, Date); the decision at a glance; the Invariant 1 bullet of § 6.5.2; the Inv1 reading note of § 6.7; the Invariant 1 bullet and the closing sentence of "After the owner review (R2)" in § 6.12; the A1 row of § 7.1; the Invariant 1 note of § 7.6; AC 26 (§ 7.8); § 8; row 2 of § 9.9 and its diagram; an R3 note under the § 9 heading.

### 10.2 Willow — spec-level engagement only

> **Owner (gist):** Engage with Willow and Meadowcap at the spec level only: no code contributed upstream, and no WGPS sync work.

**Decision adopted.** This is what § 6.15 already recommended, so the strategy stands as written, now confirmed. D keeps its data shapes Willow-compatible (§ 6.4), so trigger 5 stays a cheap migration.

**What changed.** The Willow strategy bullet of § 6.15; the upstream row of § 6.16.

### 10.3 A2 — Read versus Serve

> **Record of R3; superseded by § 13 (R7), which makes Read imply Serve.** The R3 text below is kept as the record of what was decided then and why.

> **Owner (gist):** Read does not imply Serve. Serve comes bundled only where serving is the point of the grant, as in storage pools. Whether a node actually serves, and so becomes visible as a provider, is always its own switch.

**Decision adopted in R3 (option c, P-CAP-14); re-decided in R7 as option a.**

- **Serve is minted separately.** It is bundled by default only in storage-pool and Story 99 grants, because serving is the point of those grants.
- **Visibility and serving are a holder-side activation toggle.** Minting Serve reveals nothing. The node appears in the Space's provider set only while its holder has serving activated.
- **The residue is stated.** Discovery and cache records may outlive a deactivation (§ 7.9).
- **Out of scope.** No protocol can control a holder that serves its own copy outside the Space, so this is not addressed.

**What changed.** § 5.4 (P-CAP-14); the Serve row and a paragraph under the table in § 5.5; the TrustCaps, Story 99 and both re-share rows of § 5.6; step 1 and the provider-set bullet of § 6.5.7; the P2 cell of D in § 6.7; the Story 33 and Story 99 rows of § 6.9; the A2 row of § 7.1; the discovery-records row of § 7.9.

### 10.4 A3 — Delete versus Purge

> **Owner (gist):** The default is accepted.

**Decision adopted.** Delete is a path-scoped tombstone, granted together with Write by default but separable (§ 6.5.5). Purge is an owner-only crypto-shredding action (§ 6.5.6).

**Reversed 2026-11-19:** the owner folded removal into `Write`; there is no separate `Delete` right. The create-only caveat stays reserved and outside v1.

**What changed.** The A3 row of § 7.1; the Story 91 row of § 6.9; § 8.

### 10.5 A4 — one sequencer, terms, a bounded lease and writer-signed operations

> **Owner (gist):** One sequencer per Space, root-certified device keys, the root key kept offline. Design the handover now, so that a consensus-based failover can come later without migrating data.

**Decision adopted (option a, prepared for b1).**

- **One sequencer per Space**, chosen among root-certified owner devices; the root key stays offline.
- **A monotonic term number in every head** (P-CAP-17). The root signs a single-use term certificate that names one device and a term higher than any before it. Verifiers reject heads below the highest term they have seen.
- **A bounded lease**, for example 30 seconds, which the sequencer keeps renewing while it is alive. A planned handover releases the lease; an unplanned one waits until the lease plus the clock-skew allowance has run out. Together with terms, this makes handover split-brain-free without consensus.
- **Key release is a separate role** (P-CAP-19). Any owner device holding the key-release role may release keys, while only one device sequences.
- **Write operations are signed by the writer**, not by the sequencer (P-CAP-18). The head signature orders them but never replaces the writer's, so re-sequencing under a new term, or a later consensus layer, never invalidates them.
- **b1**, a Raft or kraft failover, is later a swap of who authorises the head signer, with no data migration. **b2**, true multi-writer, stays behind trigger 3 (A12).

**Open within A4.** Every new term needs a root signature, so until b1 an unplanned takeover, or resuming after a lapsed lease, is a root ceremony. How new terms are certified while the root stays offline is open (§ 7.7). Certificates signed in advance, for example, would travel with a lost device. The question goes into the Phase 4 canvas.

**What changed.** § 5.3 (the Manifest, Space root key and Key release terms; new Term certificate and Key-release role terms); § 5.4 (P-CAP-17 to P-CAP-19); the HA cluster bullet of § 6.5.2; the head and head acceptance of § 6.5.3; K1 in § 6.5.4; a new paragraph and step 1 of the staged path in § 6.5.5; the Story 79 row of § 6.9; § 6.12; the Phase 3 and Phase 4 rows of § 6.13; the W1 → b1 → b2 row of § 6.16; the A4 row of § 7.1; edge case 19 (§ 7.2); the sequencer risk of § 7.3; prototype 9 (§ 7.4); § 7.6; the multi-device owner item of § 7.7; AC 31; § 8.

### 10.6 A5 — no reciprocity

> **Owner (gist):** Store grants are one-sided. No reciprocity, and nothing in the design should prepare for a reciprocity ledger.

**Decision adopted.** A Store contract is a one-sided grant from the provider over its own disk (P-CAP-10). Contributing storage earns nothing, and no ledger, credit or accounting hook is designed for it.

**What changed.** The closing line of § 6.5.7; the A5 row of § 7.1; the scope-creep risk of § 7.3; § 8.

### 10.7 A6 — capability-chain privacy, deferred

> **Owner (gist):** Deferred: "too difficult for now".

**Decision adopted: deferred, decision pending.** The default stays **L0**: a holder presents its full chain to the verifier. A6 is not closed. R2's "cost: none" understated what a logging provider accumulates, so § 6.5.16 now records what L0 reveals and to whom. It also sets out a migration ladder, with what each rung hides and costs: L1 per-Space endpoint keys, L2 owner-signed receipts, and L3 BBS+ or zero-knowledge proofs. Two things are done now, while the decision waits:

- the holder-identity indirection in entitlements is designed in Phase 2, as cheap insurance for L1 (§ 6.13);
- the liveness receipt of A16 is the same object as an L2 receipt, so building the lease builds most of L2 (§ 6.5.14).

Trigger 9 (§ 6.14) states when A6 reopens.

**What changed.** New § 6.5.16; the chain row of § 6.5.8; the provider con of § 6.5.11; the chain-visibility bullet of § 6.5.13; the Inv2 and provider cells of D in § 6.7; the Story 79 and Story 96 rows of § 6.9; § 6.12; the Phase 2 row of § 6.13; trigger 9 (§ 6.14); the L0 → L3 row of § 6.16; the A6 row of § 7.1; the chain-visibility risk of § 7.3; § 7.6; the BBS+ item of § 7.7; AC 34; § 8.

### 10.8 A7 — K1 by default, K2 per Space

> **Owner (gist):** The default is accepted.

**Decision adopted.** K1 is the default: an owner device holding the key-release role releases epoch keys while it is online. K2, with pre-sealed envelopes on providers, is a per-Space option (§ 6.5.4).

**What changed.** § 6.5.4; the K1 → K2 row of § 6.16; the A7 row of § 7.1; § 8.

### 10.10 A9 — re-share write-through

> **Owner (gist):** The default is accepted.

**Decision adopted.** Upward-when-B-write: C's writes reach A only when B holds Write on `S_A`, and A sees them as B's writes, never as C's (§ 6.5.13). Otherwise they stay in `S_B`.

**What changed.** The A9 row of § 7.1; § 8.

### 10.11 A10 — live updates through re-shares

> **Owner (gist):** The default is accepted.

**Decision adopted.** B is the gateway of an isolated re-share. It re-publishes A's later changes into `S_B`, so they propagate only while B is online (§ 6.5.13, edge case 16).

**What changed.** The A10 row of § 7.1; § 8.

### 10.12 A11 — mint depth, deferred behind A6

> **Owner (gist):** First: does an intermediate minter's identity travel onward to everyone further down the chain? The depth question waits until chain privacy is decided.

**Decision adopted: deferred until A6 is decided.** The answer to the owner's question is yes. Verification needs the parent link (check 1 in § 6.5.2), so every capability carries its whole chain, and each verifier that a downstream holder contacts sees every minter above it (at L0). Until A6's receipt or ZK rungs land (§ 6.5.16), a depth cap is therefore the only cheap control over how far that identity travels. The pending choice, with none adopted:

1. a per-grant mint depth, with a default of 2;
2. a global cap;
3. unbounded, as R2 assumed.

Meanwhile Mint stays off by default (P-CAP-04). Wherever the owner grants it, chains stay as R2 left them: attenuated at every link, revocable by chain, and not depth-limited. A11 therefore no longer blocks the Phase 2 canvas, which should keep the per-grant option open (§ 8).

**What changed.** A bullet in § 6.5.2; the proposals under § 5.4; the Story 33 row of § 6.9; § 6.12; trigger 9 (§ 6.14); the Mint row of § 6.16; the A11 row of § 7.1; the capability-token row of § 7.9; AC 26; § 8, where A11 no longer gates the Phase 2 canvas.

### 10.13 A12 — offline multi-writer, deferred

> **Owner (gist):** Distributed offline multi-writer belongs to the future: postponed, not rejected.

**Decision adopted.** A12 is deferred, not rejected. Trigger 3 stays live, and W1 with disjoint-scope multi-writer stays the plan (§ 6.5.5).

**What changed.** The closing paragraph of the staged path in § 6.5.5; § 6.12; trigger 3 (§ 6.14); the W1 → b1 → b2 row of § 6.16; the A12 row of § 7.1; AC 28; § 8.

### 10.14 A13 — existence-privacy target and first contact

> **Owner (gist):** The default is accepted. First contact goes through a token in the invite.

**Decision adopted.** T0 now; T1 opt-in where the client can set its first DCID; T2 after prototype 13; T3 opt-in. First contact carries a token in the invite, or an allowlist entry. T2 is now defined honestly: it gives silence to active probers, not secrecy on the wire (§ 6.5.12, § 10.19).

**What changed.** The T2 row and the "Tension with P2 and HA" bullet of § 6.5.12; the T0 → T3 row of § 6.16; the A13 row of § 7.1; § 8.

### 10.15 A14 — fallback to an isolated Space on chain revocation

> **Owner (gist):** When a delegated chain is revoked, its recipient should be able to fall back to the re-sharer's own copy, as if the share had been an isolated re-share all along.

**Decision adopted (opt-in, P-CAP-21).**

- **At delegated-mint time**, the issuer B may opt in to a fallback. C then also receives a dormant capability on an `S_B`-style Space that B owns, and the mint record points to it.
- **On chain revocation**, of B's Mint or of B's Read (P-CAP-13 cascades either way), C switches to the fallback and keeps reading from B's own copy.
- **No re-encryption.** C already knows the origin in this mode, so re-wrapping the content keys under `S_B` keys suffices.
- **Read-family rights only.** C's writes land in `S_B` and do not travel upward (A9).
- **Freshness freezes at the revocation instant**, because B stops receiving new epochs from A.
- **Auditable.** B signs the activation, and it is recorded in `S_B`'s log.
- **No amplification.** The fallback grants C nothing that B did not already hold, and it lives entirely in B's Space, outside A's authority.

The honest limits: activation needs B online, and the fallback dies with B. A provider that stores both Spaces can link the reused ciphertext, which is acceptable because the mode was origin-revealing to begin with.

**What changed.** § 5.3 (the Fallback capability term); § 5.4 (P-CAP-21); the delegated re-share row of § 5.6; a paragraph, a comparison row and the Cost row in § 6.5.13; the lifecycle diagram of § 6.5.14; the delegated-minting cell of D in § 6.7; the Story 79 row of § 6.9; § 6.12; the re-share row of § 6.16; the A14 row of § 7.1; edge cases 20 and 22 (§ 7.2); fault injection in § 7.5; § 7.6; AC 30.

### 10.16 A16 — holder-side acceptance lease

> **Owner (gist):** Long-lived grants suit users, but the holder should have to re-accept them periodically. When nobody on the owner's side answers any more, the holder drops the grant and frees its storage.

**Decision adopted (P-CAP-15, P-CAP-16).** § 6.5.14 gives the full shape:

- grants stay long-lived, with a long expiry or none;
- the holder keeps a holder-signed local lease with a holder-configurable refresh interval (default 7–30 days) and a grace period, for example three attempts or seven more days;
- a refresh is a signed liveness receipt from any owner device of the Space, which checks the deny list and the grant log, so it does not depend on the minting device;
- dropping a lease is not revocation: revocation authority stays on the granting side, and the holder simply stops using and serving the grant. **(Corrected in owner review #527: the lapse ends the grant but does not delete the synced copy — the R3/R4 record had it freeing that storage, which is the holder's own decision.)**

The honest cost is that access lapses when no owner device is reachable for the whole grace window. The receipt is also the L2 rung of A6, so building it once serves both.

**What changed.** New § 6.5.14; § 5.3 (the Acceptance lease and Liveness receipt terms); § 5.4 (P-CAP-15, P-CAP-16); the Story 99 row of § 5.6; § 6.5.7; the availability cell of D in § 6.7; the Story 91 and 99 rows of § 6.9; § 6.12; the Phase 2 row of § 6.13; the A16 row of § 7.1; edge cases 11 and 21 (§ 7.2); prototype 15 (§ 7.4); the lease tests in § 7.5; § 7.6; the acceptance-leases row of § 7.9; AC 29; § 8.

### 10.17 A15 — co-ownership, noted and undecided

**Noted, not decided.** Co-ownership between people is not modelled. A Space has one root owner with several certified devices; true co-ownership would need a threshold root (MPC or Shamir secret sharing), which is new design work. The owner has not yet said whether it is a requirement. If it is, a threshold-root analysis must come before the Phase 4 canvas, because Phase 4 re-identifies Spaces and so fixes the root model (§ 8).

**What changed.** A bullet in § 6.5.2; the A15 row of § 7.1; § 8.

### 10.18 Loss, destruction and compromise of an owner device

> **Owner (gist):** A device destroyed beyond recovery, whose certificate nobody ever revokes, is a real case. What protects the Space then?

**Decision adopted.** § 6.5.15 states the threat. Minting is offline-verifiable, so a dead device with surviving key material is a dormant minting authority that nobody can distinguish from a live one. It then sets out five protections that do not rely on revocation:

- (i) short capability lifetimes;
- (ii) every mint recorded in the owner-signed head log, so that a verifier can check a presented capability against the grant log. Its availability and freshness cost is to be measured (prototype 16), not taken as settled;
- (iii) the sequencing lease as a single-use, root-signed term certificate, so a zombie cannot fork heads (P-CAP-17);
- (iv) event-independent periodic epoch rotation, whose cost belongs to trigger 7;
- (v) a device certificate alone never grants key release (P-CAP-19).

The residual is stated honestly: without the grant-log check, a stolen device key can mint until the capability lifetime expires. The operational rule (P-CAP-20) is to retire a device by re-minting its grants from a surviving device first, and only then revoking its certificate. Otherwise P-CAP-13 cascades and kills every grant that device ever issued. The alternative is a long-lived dedicated admissions device.

**What changed.** New § 6.5.15; § 5.3 (the Grant log and Term certificate terms); § 5.4 (P-CAP-17, P-CAP-19, P-CAP-20 and the proposals); § 6.5.2; § 6.5.5; § 6.5.6 (retirement, periodic rotation); § 6.12; the Phase 4 row of § 6.13; trigger 10 (§ 6.14); the grant-log row of § 6.16; edge cases 19 and 22 (§ 7.2); the dormant-authority risk of § 7.3; prototypes 9 and 16 (§ 7.4); fault injection in § 7.5; § 7.6; § 7.7; AC 31; § 8.

### 10.19 Three knock-token variants

> **Owner (gist):** Measure the knock token in its variants, including one that a captured ClientHello cannot replay.

**Decision adopted.** T2 gives silence to active probers, not secrecy on the wire. The whole ClientHello, token included, is cleartext to an on-path observer, because the Initial keys derive from a well-known salt (§ 6.5.12). Prototype 13 measures three variants:

1. **A token in an ALPN entry.** It works with today's best-effort inspection, but an on-path observer can replay it within its rotation window.
2. **A token in a TLS extension.** It needs the full ClientHello bytes from upstream, and it is replayable in the same way.
3. **A token in an extension bound to the client's key share.** A captured token cannot be moved into a fresh ClientHello. A byte-identical replay is rejected if the node keeps a replay cache of key shares for the token's validity window.

The replay test (§ 7.5) checks both properties of variant 3. Whether noq or iroh support TLS Encrypted Client Hello (ECH) is unknown, and is now an upstream question (§ 6.15, § 7.7).

**What changed.** The T2 row and a new "Knock-token variants" paragraph in § 6.5.12; iroh item 1 of § 6.15; prototype 13 (§ 7.4); the replay test in § 7.5; the ECH item of § 7.7; AC 33.

### 10.20 Growth laws and easier starts

> **Owner (gist):** Show where the design accumulates state that could grow without bound, and where each hard target has an easier start.

**Decision adopted.** Two new deliverables:

- **§ 7.9, growth laws and de-facto DoS.** One row per accumulating artefact, giving its growth law, its pruning rule, whether one actor can force unbounded growth cheaply, and the mitigation. Three rules are decided: the deny list is pruned once every descendant has expired (P-CAP-22); epoch keys are kept while content under them exists and destroyed by purge (P-CAP-23); and acceptance leases are pruned at expiry (P-CAP-15). Every other rule is marked open and assigned to a canvas (§ 8).
- **§ 6.16, easier starts and migration ladders.** For each hard target: the cheap start, the target and what the migration costs. Phase 4's re-identification and b2 have no cheap start, and the step from L2 to L3 has no cheap intermediate.

**What changed.** New § 6.16 and § 7.9; § 5.4 (P-CAP-22, P-CAP-23); § 6.5.6 (pruning and retention); the Phase 0 and Phase 2 rows of § 6.13; the growth risk of § 7.3; the growth and pruning property tests of § 7.5; AC 32; § 8.

### 10.21 Change log of the in-place edits made in R3

- **Title block:** the revision note; Status (decision recorded); Date; the Outline row mentions § 10.
- **Decision at a glance:** the confirmation of D; the rights bullet (Mint rests on the adopted Invariant 1); new bullets on Serve, acceptance leases and the deferred A6 and A11; the "Q&A round 2 (R3)" paragraph.
- **§ 5.3 Introduce:** the Manifest, Space root key, Deny list and Key release terms; new terms Term certificate, Key-release role, Grant log, Acceptance lease, Liveness receipt and Fallback capability.
- **§ 5.4 Proposed business rules:** P-CAP-14 to P-CAP-23 added; a "Proposals, not rules (R3)" paragraph for the mint-depth cap, the mandatory grant-log check and the certificate and role lifetimes.
- **§ 5.5 Rights vocabulary:** the Serve row (bundling, activation); a paragraph on Serve under the table. The Write and Delete rows are unchanged.
- **§ 5.6 Mapping:** the TrustCaps row, the Story 99 row and both re-share rows.
- **§ 6.5.2 Capabilities:** the Invariant 1 bullet (adopted); the HA cluster bullet (terms, lease, key-release role, writer-signed operations); new bullets on mint depth (A11), a destroyed device and co-ownership (A15).
- **§ 6.5.3 Manifest protocol:** the head carries the term; heads are accepted by (term, epoch, seq).
- **§ 6.5.4 E2EE:** K1 names the key-release role; K2 is settled as a per-Space option.
- **§ 6.5.5 Writes:** a new paragraph on terms, the bounded lease and writer-signed operations; step 1 of the staged path; the A12 paragraph.
- **§ 6.5.6 Revocation:** retiring a device; deny-list pruning; epoch-key retention and periodic rotation under purge; a note on R3's new events.
- **§ 6.5.7 Storage pooling:** step 1 (Serve bundled, activated by the provider); the three clocks of availability after the origin departs; the provider-set bullet (activated Serve); the acceptance-lease paragraph; A5 decided.
- **§ 6.5.8 Metadata residue:** the capability-chain row.
- **§ 6.5.11 Assessment of D:** the provider-visibility con.
- **§ 6.5.12 Existence privacy:** the T2 row (silence, not secrecy) and its caveat; the knock-token variants and the ECH question; the A13 reference.
- **§ 6.5.13 Re-share:** the chain-visibility bullet; the A14 fallback paragraph; a comparison row; the delegated cell of the Cost row.
- **New § 6.5.14, § 6.5.15 and § 6.5.16**, appended as the last subsections of § 6.5 so that existing numbers and cross-references stay valid.
- **§ 6.7 Scoring:** the Inv2, P2, availability, delegated-minting and provider cells of D; the Inv1 reading note; an R3 reading note.
- **§ 6.9 Stories:** rows 33, 79, 91, 96 and 99.
- **§ 6.12 Recommendation:** the Invariant 1 bullet; the closing sentence of "After the owner review (R2)"; new "After Q&A round 2 (R3)", with the adopted and deferred items and their costs.
- **§ 6.13 Migration sketch:** the Phase 0, 2, 3 and 4 rows.
- **§ 6.14 Falsification:** trigger 3; new triggers 9 and 10.
- **§ 6.15 Upstream:** iroh item 1 (ECH, key-share-bound tokens); the Willow strategy bullet.
- **New § 6.16:** easier starts and migration ladders.
- **§ 7.1 Ambiguities:** the heading and the last column header; the last cell of A1; A2–A13 rewritten with the answers; A14, A15 and A16 added.
- **§ 7.2 Edge cases:** 11 amended; 19–22 added.
- **§ 7.3 Technical risks:** the sequencer and scope-creep rows amended; rows for dormant minting authority, metadata growth and chain visibility added.
- **§ 7.4 Prototypes:** 9 and 13 amended; 15 and 16 added.
- **§ 7.5 Testing strategy:** fault injection extended; ClientHello replay, lease expiry and grace, and growth and pruning property tests added.
- **§ 7.6 Documentation gaps:** the Invariant 1 note; the spec list.
- **§ 7.7 Open questions:** the multi-device owner item; ECH, the grant-log check (cost and whether it becomes mandatory), certificate and role lifetimes, and BBS+ and ZK libraries added.
- **§ 7.8 Acceptance criteria:** the AC 26 and AC 28 notes; AC 29–34; the provenance note.
- **New § 7.9:** growth laws and de-facto DoS.
- **§ 8 Ready for REASONS Canvas:** the introduction; resolved items checked; A6, A11 and A15 open with their dependencies; prototypes 15 and 16; canvas owners for the open rules of § 7.9; certificate and role lifetimes.
- **§ 9:** an R3 note under the heading; row 2 of § 9.9 and its diagram edge. The rest of § 9 stays as the R2 record.
- **Unchanged:** the candidate set, the recommendation, every existing `path:line` citation and Appendix A (no new sources).

**R3 summary.**

- **Changed.** The owner confirmed Candidate D and adopted the restated Invariant 1. A2, A3, A4, A5, A7, A9, A10 and A13 are settled; A12 is deferred with trigger 3 still live. Two owner items are designed in: the A14 fallback and the A16 acceptance lease. The analysis adds a protection set and a retirement rule for a lost or destroyed owner device (§ 6.5.15), a chain-privacy ladder (§ 6.5.16), easier starts (§ 6.16), growth laws (§ 7.9) and rules P-CAP-14 to P-CAP-23.
- **Still open.**
  - A6 (chain privacy, at L0), and A11 (mint depth, behind A6).
  - A15 (co-ownership, not yet classified as a requirement).
  - Whether the grant-log check becomes mandatory, and what it costs (prototype 16).
  - Certificate and role lifetimes, and how new terms are certified while the root stays offline.
  - ECH support in noq and iroh.
  - The open rules of § 7.9.

---

## 11. Owner Q&A round 3 — decisions and design adjustments (R4)

In a third walkthrough the owner first asked for the foundations to be explained — what a term is for, who a sequencer and a verifier are, what the key-release role does, how devices of one owner are told apart — and then settled four design areas and deferred a fifth. Each subsection gives the gist of one exchange, the decision adopted and where the document changed. **The candidate choice is unchanged:** D stands, now with a bounded-window grant model. Gists paraphrase the walkthrough; only quotation marks mark the owner's own words.

### 11.1 Terms — a root ceremony only when the sequencing device changes

> **Owner (gist):** after having terms, sequencers and verifiers explained, he chose the cheapest variant with a reservation for the future: a ceremony only when the device changes, and no planning for a consensus failover. Raft "we may go there in the future, but only mention it".

**Decision adopted: variant 1 plus a reserved field.**

- **A term certificate names a device, not a moment.** A restart, a reboot or a lapsed lease resumes the same term on the same device; sequencing on a different device needs a new certificate, and therefore a root ceremony (P-CAP-17).
- **Certificates signed in advance are rejected.** They would travel with a lost device and hand a zombie the next term. The certificate format reserves an optional device set, unused today, so that automatic handover can be adopted later as a policy change rather than a format change.
- **b1 (Raft or kraft) is mentioned and not planned:** no phase, no story, no card. The writer-signed operations and the term in every head keep that path open without data migration.

**What changed.** P-CAP-17; § 6.5.5 (the terms and cost bullets); the A4 row of § 7.1; the multi-device-owner row of § 7.7; the sequencer-terms test of § 7.5; the W1 → b1 row of § 6.16; AC 36; § 8.

### 11.2 "No expiry" at the interface, bounded windows on the wire (A17)

> **Owner (gist):** from the user's perspective he wants to be able to grant something for any length of time, but the application and the protocol must force a refresh at a shorter interval. After three months without contact the app tells him the perpetual grant has gone dormant and he must press "extend"; the three months must be configurable, especially for advanced users.

**Decision adopted: a grant line of bounded capability windows** (§ 6.5.17, P-CAP-24…P-CAP-29).

- **The line is what the user sees; the window is what a verifier sees.** A line carries a stable line id, a cycle number and a `perpetual` or `until <date>` policy. Every window is a signed token whose validity never exceeds the configured maximum — three months by default, configurable between 7 days and 12 months, 12 months being the protocol maximum.
- **Renewal is automatic on contact**, and proactively at two thirds of a window. The holder does nothing while contact exists.
- **Dormancy, not revocation.** A window that expires without a successor leaves the line dormant; the holder drops the lease, and the owner's app offers an extension. **(Corrected in owner review #527: the lapse ends the grant but does not delete the synced copy — the R3/R4 record had it freeing the storage too, which is the holder's own decision.)**
- **Extension is explicit.** It carries the last expired cycle, a holder-signed nonce and a `resumed` marker, and it is recorded as an event. Revocation closes the line instead, and a closed line can never be extended.
- **Offline bundles** let the owner pre-issue up to four future windows, sealed to the holder, for periods when contact cannot be assumed.

**What changed.** New § 6.5.17; P-CAP-24 to P-CAP-29; § 5.3 (Grant line, Capability window, Dormancy and extension); the A17 row of § 7.1; edge cases 23 and 24 (§ 7.2); the dormant-line and window-expiry risks of § 7.3; prototype 17 (§ 7.4); the windows and dormancy tests of § 7.5; § 6.14's growth rows; the three new rows of § 7.9; AC 35; § 8.

### 11.3 No stored grant state

> **Owner (gist):** is it worth distinguishing dormant from closed at all, or should the old grant be closed and a new one opened on "extend"? He was thinking about minimising the data that must be kept.

**Decision adopted: no state stored, and the line id stays in the token.** `active`, `dormant` and `closed` are derived from the windows and the deny list (P-CAP-29); the line id, cycle and predecessor link are token fields, not records. Issuing a genuinely new grant per extension was rejected because the deny list would stop covering it: keeping the same line id makes "revoked never returns" a protocol property rather than an application promise. Retention of expired windows is 90 days by default, after which the line is forgotten and only a fresh grant replaces it (P-CAP-29, P-CAP-27, P-CAP-28).

**What changed.** P-CAP-28 and P-CAP-29; the "Nothing stores the state" paragraph and the extension paragraph of § 6.5.17; the capability-windows row of § 7.9.

### 11.4 Device certificates and the key-release role (A18)

> **Owner (gist):** how would renewal by "any owner device" actually work, what is the key-release role for, how are devices of one owner distinguished, and why distinguish them at all? He also observed that requiring a human click is unverifiable, and that certificate theft is device compromise, so renewal changes nothing.

**Decision adopted.** The owner was right on both counts, and the design changed accordingly:

- **A device certificate does not expire**; it is revoked explicitly (P-CAP-31). The trade-off is recorded: fewer root ceremonies, and a stolen certificate lives until revoked, bounded only by the maximum window of what it can mint.
- **The key-release role is a bounded capability**: 90 days by default, never longer than a window, issued and renewed **only by the current sequencer** under its live term, never to the issuing device itself, and never obtainable through Mint (P-CAP-30, P-CAP-19). Issuing it from "any owner device" was rejected in review because it opened a mutual-renewal ring: A renews B and B renews A for ever.
- **"Always a human click" is withdrawn as a rule.** No protocol can verify that a human pressed a button; the guarantee is structural — no self-renewal, sequencer-only issuance, bounded windows, every issuance and renewal logged — and the confirmation prompt is application policy, described as such.
- **Roles compose independently.** A device certificate, the sequencing term and the key-release role are separate; a device may hold any combination, and the root is a key rather than a role any device holds (§ 5.5).

**What changed.** P-CAP-19, P-CAP-30, P-CAP-31; the K1 bullet of § 6.5.4; the Lifetimes block, protection (v) and the detection paragraph of § 6.5.15; the Roles-versus-rights paragraph of § 5.5; the A18 row of § 7.1; § 7.7; the sequencer-terms test of § 7.5; AC 37; § 8.

### 11.5 The root and the recovery kit (A19)

> **Owner (gist):** what does "an offline medium" mean concretely; for now a single medium, with other options only mentioned, not planned; and is the seed a "recovery code"?

**Decision adopted.** The root is a key and is held on no online device; by default it lives on one offline medium and is used only in a ceremony (P-CAP-32). A split root (k-of-n) and a hardware key are recorded as future options and are explicitly not planned. A seed alone recovers authority but not content, because the root signs and the epoch keys are random: the recovery kit is therefore the seed **plus a key-service snapshot sealed under a key derived from the seed** (P-CAP-33), shown once at creation, permanent and non-regenerable, used only in a ceremony.

**Correction.** Three places said the root is "kept on owner devices only" (§ 5.3, § 5.6, § 6.5.4). That contradicted the R3 decision that the root stays offline, and it is corrected to "held on no online device".

**What changed.** § 5.3 (the root-key row and the Recovery kit entry); § 5.6; § 6.5.4; the root-and-recovery and detection paragraphs of § 6.5.15; P-CAP-32 and P-CAP-33; edge cases 25–27 (§ 7.2); the root and dormancy risks of § 7.3; prototypes 9 and 18 (§ 7.4); the recovery-drill test of § 7.5; § 7.7; the root storage and recovery rows of § 6.16; AC 38; § 8.

### 11.6 What this shares with a blockchain

> **Owner (gist):** "am I not drifting towards a blockchain here, just a private one between peers?"

**Decision adopted.** The question is answered in the document rather than in review notes: § 6.17 lists the primitives the design shares (signed append-only logs, monotonic terms, Merkle roots, a revocation register, offline verification) and the machinery it deliberately lacks (consensus, validators, global state, economics, a finality gadget), and it states the costs of that absence — no writes while the sequencer is offline, a ceremony on a device swap, no cross-Space atomicity.

**What changed.** New § 6.17; AC 39.

### 11.7 Co-ownership (A15) — deferred to a gate before Phase 4

> **Owner (gist):** "delay the analysis, we'll do it before phase 4".

**Decision adopted.** A15 is no longer "undecided with no date": the threshold-root analysis, and the question of whether co-ownership is a requirement at all, becomes a **gate before the Phase 4 canvas**, because Phase 4 re-identifies Spaces and so fixes the root model. No story, card or build before that gate.

**What changed.** The A15 row of § 7.1; the co-ownership bullet of § 6.5.2; § 8; AC 40.

### 11.8 Delivery, follow-ups and what is deliberately not planned

- **The follow-up the owner asked for after this round:** re-check whether extending an existing `iroh-*` crate (iroh-docs with per-peer authorisation and encryption, iroh-willow and willow25, iroh-blobs plus a capability-keyed gate, irpc for the ALPN) would be cheaper than the own protocol layer. It is recorded here as a follow-up to § 6.11 and § 6.15 and is **not** scheduled in this document.
- **Not planned, recorded only:** a consensus layer b1 (Raft or kraft); a split root (k-of-n) or a hardware key; true multi-writer b2, which remains behind trigger 3. None of the three gets a phase, a story or a card in R4.

### 11.9 Change log of the in-place edits made in R4

- **Title block:** the revision note (R4), Status, Date, Outline; a "Q&A round 3 (R4)" paragraph in the decision at a glance.
- **§ 5.3 Introduce:** the root-key row corrected; new Grant line, Capability window, Dormancy and extension, and Recovery kit entries.
- **§ 5.4 Rules:** P-CAP-17 and P-CAP-19 amended; P-CAP-24 to P-CAP-33 added; the proposals paragraph rewritten for R4.
- **§ 5.5 Rights vocabulary:** the Mint row excludes the key-release role; new "Roles versus rights (R4)" paragraph.
- **§ 5.6 Mapping:** the root is no longer described as living on owner devices.
- **§ 6.5.2 Capabilities:** the co-ownership bullet names the Phase 4 gate.
- **§ 6.5.4 E2EE:** K1 names the bounded, sequencer-issued role.
- **§ 6.5.5 Writes:** terms, the lease and the cost bullet rewritten for the ceremony-at-device-change rule.
- **§ 6.5.14 Leases:** the opening paragraph and the new "Two clocks" paragraph.
- **§ 6.5.15 Lost or destroyed device:** new Lifetimes, root-and-recovery-kit and Detection blocks; protection (v) now refers to P-CAP-30.
- **New § 6.5.17:** capability windows, grant lines and dormancy.
- **§ 6.16 Easier starts:** four new rows — capability windows, root storage, recovery kit, key-release issuance.
- **New § 6.17:** what the design shares with a blockchain.
- **§ 7.1 Ambiguities:** A4 completed, A15 deferred, A17–A19 added.
- **§ 7.2 Edge cases:** 23–27 added.
- **§ 7.3 Risks:** three rows added (root medium, dormancy, long offline periods).
- **§ 7.4 Prototypes:** 9 amended; 17 and 18 added.
- **§ 7.5 Testing:** windows and dormancy, unexpected terms, recovery drill; the sequencer-terms test no longer says a lapsed term is never resumed.
- **§ 7.7 Open questions:** the multi-device owner and lifetime items closed; the root and recovery item added.
- **§ 7.8 Acceptance criteria:** AC 35–40 and the provenance note.
- **§ 7.9 Growth laws:** the deny-list rule now applies to every capability; three new rows (capability windows, renewal traffic, offline bundles); renewals recorded as state, not events.
- **§ 8 Ready for canvas:** A15 gate, prototypes 17–18, lifetimes and term certification consumed from R4.
- **New § 11:** this section.
- **Unchanged:** the candidate set, the recommendation, every `path:line` citation and Appendix A.

### 11.10 R4 summary

- **Changed.** Grants become bounded windows under a perpetual line policy, with dormancy and an explicit extension, no stored state, and a 12-month protocol maximum. Terms are certified only when the sequencing device changes, with a reserved device-set field and no planning for a consensus failover. Device certificates never expire; the key-release role is bounded and issued only by the current sequencer, never to itself and never through Mint. The root lives on a single offline medium, no online device holds it, and the recovery kit carries the epoch keys. The document records what it shares with a blockchain, and A15 becomes a gate before the Phase 4 canvas.
- **Still open.** A6 (chain privacy, at L0) and A11 (mint depth, behind A6); whether the grant-log check becomes mandatory (prototype 16); ECH support in noq and iroh; the open pruning rules of § 7.9; how stale a recovery kit may be (prototype 18); and the co-ownership analysis, which is now a dated gate rather than an open-ended item.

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

---

## 12. R6 — co-ownership is not a requirement (2026-11-05)

The owner accepted the architecture in the decision atlas of 2026-11-05. **A15 is closed.**

**Verdict.** Co-ownership between people is not a requirement. Its use cases are covered by parts that already exist or are designed:

- **co-writing** — W1 edge capabilities (the bridge), and owner-minted Write rights after the protocol;
- **co-admitting people** — a delegated Mint right, bounded and revocable;
- **the same folder for several people** — isolated re-share: each participant owns their own Space (federation);
- **bus factor** — a Shamir-split recovery kit, which is succession, not shared governance.

**What a Mint holder cannot do.** Revoke grants it did not mint; rotate or release keys; purge; certify devices or terms; sequence; survive revocation of its own Mint (its subtree dies and A14 leaves its recipients read-only and frozen); recover the Space.

**Delegated Revoke (P-CAP-34).** A Space-wide Revoke right is delegation, not co-ownership: the owner mints it, it is sequenced like a write, it reaches every grant **except the control plane** (the root, device and term certificates, key-release roles, other Revoke holders), and its entries are final — revoking the revoker stops new entries and the owner repairs by re-minting. Invariant 1 gains one clarification: the granting side may hand over a _reduced_ revocation power, and nothing revokes upward.

**Purge stays owner-only (P-CAP-23 amendment).** Delegated purge is co-ownership, not delegation: it cannot be undone. The recoverable substitute for a delegate is a tombstone under Write (A3). Trigger 11(a) therefore narrows to purge, or rotation with no owner device online.

**Owner-device certification (P-CAP-35).** A certificate carries a tag `owner-device/v1` (distinct from capabilities), the anchor, the device key, a ceremony nonce and a proof of possession; only the root issues it, in a local ceremony (QR/USB), never over the network. Verifiers check signer, tag, PoP and revocation. No API or UI exposes "owner" or "device" as a grantable right, and no action creates a co-owner. `DeviceCertified` alerts every other owner device. **Owner answer (2026-12-10):** the device certificate is signed by `K`; `root_i` certifies only `K` and never signs a peer's wire. Reading: "root" in this row means the chain top, which R8 reading rule 3 (`:67`) defines as `K`.

**Split kit (P-CAP-32/33, stated honestly).** Only the seed is split (SLIP-0039, 2-of-3 or 3-of-5); the key-service snapshot is ciphertext, copied and sealed to a seed-derived **public** key (HPKE) so devices can reseal without the seed. Reconstruction is offline and only for succession, device loss or a lost root medium. Purge must reseal and request deletion of old snapshots — otherwise an old snapshot plus the seed reopens purged epochs. Shamir is a split kit, not a split root.

**Rejected.** 1-of-n owners (no attribution, no removal short of a new Space, breaks P-CAP-17's single sequencer and Invariant 1); a threshold root for now; ZK proofs of same plaintext across Spaces; delegated purge. If trigger 11(c) ever fires, FROST(Ed25519) keeps RFC 8032 verifiers unchanged, and Shamir remains the cold-recovery tool.

**Trigger 11 (recorded here; § 6.14 stops at 10).** A15 reopens if (a) a second person must purge, or rotate with no owner device online, without the owner; (b) the Space must outlive its holder with no single kit custodian — answered by the split kit; (c) nobody may act alone.

**Phase 4 canvas gains.** The Revoke right; the certificate rules; kit sealing; op ids scoped per Space; and a **root-succession record** naming a successor key — without it a lost root means a new Space, and any later threshold root forces a second re-identification. The device set stays root-only unless it gets quorum fencing.

**Tests.** A delegate cannot revoke control-plane entries; a purge by a non-owner is rejected; a delegated Read revocation triggers rotation; a post-purge snapshot holds no purged keys; a succession fork halts sync; a kit drill with a corrupt share; no `S_B` op id ever appears in `S_A`.

---

## 13. R7 — Serve is implied by Fetch, hence by Read (2026-11-13)

The owner reopened A2 after R6: _"if there aren't good arguments there, I'd like Read to grant permission to serve, and at most the recipient decides whether it also wants to serve (always permitted by virtue of holding Read)."_ The R3 argument was re-read against the rest of the design and did not survive it, so **A2 is re-decided: Read implies Serve, unconditionally.**

### 13.1 Why the R3 argument does not hold

The recorded argument (§ 7.1, row A2) was one sentence: _"A reader that re-serves ciphertext improves availability but shows up as a provider, and its NodeId becomes visible to requesters."_

That is an argument for a **holder-side activation toggle**, and the toggle was already part of the same decision (P-CAP-14: _"Holding Serve reveals nothing: a node appears in a Space's provider set only while its holder has serving activated"_). With the toggle in place, a Read holder that does not activate serving is invisible as a provider whether or not it was separately minted Serve. The separate grant therefore bought **no privacy**; it bought a second right to mint, attenuate, renew and revoke.

### 13.2 What the separate grant did buy, and where it goes

Two structural properties were carried by the separate grant. Neither needs it:

- **Granular revocation.** Serve could be withdrawn while Read stayed. Under R7 the same effect is reached by the holder's own toggle: a holder that stops serving is not serving, and the owner who wants it gone revokes Read, which is the right that actually grants access. Losing "revoke serving but keep reading" is the accepted cost.
- **Owner control of the provider set (storage pools, Story 99).** The owner minting Serve per provider knew exactly who holds its data. Under R7 that control moves to the **Store contract**, which is the provider's own grant over its own disk (P-CAP-10) and already carries quota, duration and audit terms. A pool is bounded by the contract, not by a narrower read grant. The owner also keeps the option of not granting Read to a peer at all.

**Rejected alternative:** a `no-serve` caveat on a Read grant (option a). It would have preserved per-grant control at the cost of keeping a second axis in the capability format, and the owner chose the simpler model.

### 13.3 What changes in the design

- **P-CAP-14** now states that Serve is implied by Fetch (hence by Read) and that serving is a holder-side activation toggle. The rule keeps its ID: it is the same rule, re-decided.
- **§ 5.5 rights vocabulary** drops Serve as a right of its own. The vocabulary becomes Discover, Fetch, Read, Write, Store, Mint, with Serve as a consequence of Fetch rather than a minted right. The Fetch row now says it implies Serve, which is what keeps P3 and Story 17 expressible: a backup peer holds Fetch and no key, and may still mirror onward.
- **§ 5.6** rows: TrustCaps, Story 99 availability, and both re-share rows now say "holds Fetch and activates serving" instead of "holds Serve and activates serving".
- **§ 6.5.7** step 1 mints Fetch (which implies Serve) and relies on the Store contract for bounds and audit; the provider-set bullet names Fetch holders with live Store contracts that have activated serving.
- **§ 6.7** P2 cell and **§ 6.9** Story 99 row follow the same wording.
- **§ 7.1** row A2 records the re-decision and points here.
- **§ 7.9** discovery records: unchanged in substance — an activated Serve still adds one provider record per Space, and the growth law is the same; only the right it derives from changed.
- **Knock tokens (T2, § 6.5.12)** are unchanged: they already derive from a live Fetch **or** Serve capability, and Read implies both, so the set of peers that can knock does not move.

### 13.4 Consequences to carry into the canvases

- **No Serve right in the capability format.** The Phase 2 canvas writes the rights enum without it. This is a simplification, not a deferral: there is nothing to add back later without reopening this decision.
- **Provider-set size is no longer bounded by minting.** Any Read holder may join the set by flipping its own switch. § 7.9 already records a per-Space cap on the provider set as **Open**; that cap becomes the only bound and should be decided with the Phase 2 canvas rather than left open.
- **P3 and Story 17 stay expressible, which is why the implication is anchored on Fetch.** A backup peer holds Fetch and no key material, and may mirror onward; a reader holds Read, which implies Fetch, so it may serve too. Anchoring the implication on Read alone would have made the backup peer — the one holder whose whole purpose is re-offering bytes — unable to serve without also being given decryption.
- **Story 99 (#213) and Story 91 (#205)** are worded against Serve as a separate grant; both need a wording pass when they are picked up. Neither is implemented, so no code changes.
- **The `blob_auth` gate** authorises per (Space, hash) against the session capability. Under R7 a Read holder is a legitimate provider, which is what the gate already allows; no change is required there, but the Phase 2 canvas must say so explicitly so nobody re-derives a Serve check.

---

## 14. R8 — the read path: identity, granularity and invariants (2026-11-16)

**Scope.** This revision settles **read and pull only**. Write, sequencing, term certificates, conflicts and `WriteOp`s are explicitly out of scope and get their own round. Everything below is decided; the open items are listed in § 14.7.

### 14.1 Space identity: a seed, a root, an identity key, device keys — and `S`, deferred

R3 left `SpaceId` as the Space root public key (§ 6.5.9). That makes the owner identifiable by anyone who knows the Space, which the owner rejected: a peer that holds a Space through a chain should not be able to learn who owns it without effort — no wire artifact names the owner.

```
seed                    offline, one ceremony, never on the wire
 └─ root_i             HKDF(seed, "space", i) — public only as the issuer of K_i's certificate
     └─ certifies K_i      random, public — this IS the Space's identity
         └─ K_i certifies device keys (and, later, S_i)
                 └─ a term-certified device signs heads and grants
```

**The replica is deferred (owner decision 2026-11-16).** The owner will not fix what a replica is until the read definition is settled, so **v1 has no replicas**: every node is a peer, some peers hold owner keys, and two owner devices serving the same Space are simply two providers that may hold different snapshots. There is no shared signing key, no group that produces one head, and nothing to recognise or hide.

What that leaves in place is the slot `S` would occupy. A head is signed by "a device certified up to `K`", and a capability is issued by "a device certified up to `K`" — the same chain shape that already carries capabilities. Whether `S` ever gets inserted into that slot is a later decision and changes the _contents_ of the chain, not its form.

- **Grants and heads are both signed by certified devices in v1.** That keeps P-CAP-13's cascade (revoking a device revokes everything that device signed) and P-CAP-20's re-mint-then-revoke retirement meaningful, and it removes the tension of a head signer that is neither an owner device nor a grantee.
- **`K` is the chain top for grants and heads.** Everywhere the plan says a capability "verifies up to the Space root" (§ 6.5.2 step 1, P-CAP-17), that phrase now means `K`.
- **`root_i` is a second-level authority** whose only jobs are certifying `K` and re-establishing `S` after a total device loss. It is public as a verification target and never signs a peer's wire.
- **One ceremony instead of N.** Deriving `root_i` from one owner seed removes the per-Space offline ceremony and the per-Space recovery kit (P-CAP-32/33), which at one Space per share would otherwise mean forty ceremonies for forty shares.
- **Blast radius, stated accurately.** seed + kit → authority _and_ content. seed alone → authority but not historical content (epoch keys are random and live in the key service). But the seed alone can **certify a device in any Space, become the sequencer and mint new epochs**, which is to say it reads **all future content everywhere**. That cost is inherent to any seeded design, not a consequence of this choice.
- **What the deferral means for the invariants.** R3 closes at its plain reading — a capability is usable only by the node it names — because there is no shape that needs an exception. MIR-1..4 do not constrain v1, since nothing in v1 can be a replica; they move to § 14.8 as deferred design, not as invariant rows. R2 has no subject at all in v1 and is stated as forward-looking.
- **Owner anonymity, stated accurately.** No wire artifact names the owner: `K` is random, `root_i` only certifies `K`, and the seed never leaves the offline medium. Two channels remain, and both are accepted rather than mitigated: every head is signed by a term-certified device key (P-CAP-17), so the sequencer's device key is public by construction — a pseudonym, not a person or a NodeId; and an observer of head propagation order can statistically single out owner devices, because the sequencer always holds the freshest `(term, seq)` first.

### 14.2 Sharing granularity: one Space per share

The owner's model, and it matches how the product is used: a user first picks what Kinhive may see at all (no grants involved), then picks a file, folder or drive to **share**. **Each share is a Space.**

**This needs a change to the code.** `validate_root_path` rejects anything that is not a directory (`fs/validation.rs:110-111`, "path must be a directory"), so single-file shares do not work today. The empty-key rejection (`sync/wire_path.rs:239`, `is_rejected_wire_key(&file_key_bytes(b""))`) means a file's manifest key is its basename, so no new key shape is needed once directories stop being mandatory.

**Why this is forced rather than preferred:** every boundary in the read path is already per-Space — the epoch key (§ 6.5.4), the head and quorum read, the dedup domain, the grant projection that authorises a fetch (`blob_auth.rs:332`), and purge (P-CAP-23). A per-path grant that was actually enforced would have to rebuild all five for each scope, and that reconstruction _is_ a Space.

**Why "one Space per root with selective grants inside" fails even with per-subtree keys:** one head and one `seq` per Space means a peer granted only `docs/` still **sees every change outside `docs/`**. Giving each share point its own head, secret and grant set fixes that, and that is a child Space.

**Consequence: `path scope` leaves Fetch and Read and survives only for Write.** On the read path nothing can enforce it — one epoch key opens every content key, and a provider sees only hashes, sizes and heads. On the write path the sequencer holds the keys and checks the scope when it orders an operation (§ 6.5.5 step 1), so the field is meaningful there. The field was never dead; it was a _write_ concept that had been copied into the read vocabulary.

**Owner decision, 2026-11-19:** Write keeps a path scope. The scope bounds what a holder may change, not what it may know — a scoped writer still reads the whole Space, and a boundary that hides content is a second Space. A move inside the scope is a create at the destination plus a tombstone at the source.

**A Space is born owned or frozen.** The kind is fixed at birth and is part of what a holder verifies before it accepts a grant: an owned Space carries a head chain, term certificates, leases and a deny list; a frozen Space has no head chain at all — its published root is final, its grants are termless, and the deny list, epochs, purge and quorum freshness do not exist there. Changing the kind is publishing the content as a new Space under a new secret; nothing converts in place.

**Overlap is allowed, independent, and a trap unless named.** `photos` and `photos/2026` may both be shared as separate Spaces, and nothing polices it: `validate_root_path` (`fs/validation.rs:64-125`) checks that the path is non-empty, resolves it against the nearest existing ancestor, and rejects an unsupported system mount type — but never asks whether it overlaps another share. A read-only mount is a **supported** source (`RootPathPurpose::ShareSource` allows it; only `DownloadTarget` requires writable), so "the publisher's layout is invisible" does not depend on it. Consequences: revoking a peer from `photos` does **not** stop it receiving new files through `photos/2026`; purging `photos/2026` does **not** make those bytes undecryptable; and a peer holding both has two heads with no ordering between them.

### 14.3 The `Mint` right is removed

`Mint` (delegated minting, P-CAP-04) existed to let a holder bind authority for a third party. Every reason for it fails under the settled model: an HA cluster's device key **is** an owner key (P-CAP-01); delegated re-share presupposes a shared origin, and sharing is always between two peers; Mint does not help a pool join while the owner is offline, because key release still waits for an owner device; and a peer group is owner-local, with each member getting its own capability.

**One consequence to state, because the sentence above assumes it:** passing content on requires **Read**, not Fetch. A Fetch-only holder has ciphertext and cannot derive the new Space's content keys, which are `KDF(secret, plaintext hash)` (§ 14.4) — it has neither the plaintext nor the secret. So "a peer that passes content on shares its own Space" is true only for readers, and a Fetch-only peer can mirror but never re-share.

Removing it retires A1 (holder delegation), A11 (mint depth), A14 (fallback on chain revocation), most of A6's ladder (the chain is always `owner key → grant`), the cascade machinery of P-CAP-13, and the delegation-graph row of § 6.5.8.

**Owner decision, 2026-11-19 (chat review of the write area): there is no delegation of `Write`.** A write grant is given by the owner of the Space to the peer it names, and the holder never passes it on or binds authority for a third party. This is the settled shape of the write path.

### 14.4 Deduplication is decided: keyed-convergent, per-Space

Content keys are derived from the **Space secret** and the plaintext hash, not random. The Space secret is a symmetric secret fixed when the Space is created, wrapped to `K`-certified devices alongside the epoch keys, and never rotated — rotating it would break every dedup reference in the Space at once. It is **not** the epoch key: epochs rotate (P-CAP-07), the secret does not. Who may hold it is listed as an open question in § 14.8; it gates R1 (a Fetch holder with the secret is a reader) and R5 (purge cannot unsay it). Identical files inside one Space share one blob. Equality of content is **not** revealed outside the Space it occurs in: a different Space secret yields a different key, a different ciphertext and a different hash.

The leak this accepts — equality inside the Space is visible to Read holders — is empty, because a Read holder can decrypt both files and compute the equality itself. This closes the prototype item that § 6.5.4 had left open.

**Three dedup levels, which the plan previously conflated:**

| Level                        | Cross-Space dedup? | Why                                                                        |
| ---------------------------- | ------------------ | -------------------------------------------------------------------------- |
| Ciphertext in the blob store | No                 | different Space secret → different ciphertext → different hash             |
| Download                     | Yes                | the client holds the plaintext from one Space and need not fetch the other |
| Materialised files           | Yes, if it chooses | it holds the plaintext and knows the two are identical                     |

Only a node holding **ciphertext** — a store holder or a Fetch-only peer — lacks cross-Space dedup, and that is unavoidable: a shared hash would be the content oracle M1a forbids.

### 14.5 Freshness is a quorum head read, not a call to the owner

A frozen Space has nothing to be fresh: its root verifies once, offline, against `K`, and no head exists to read.

§ 6.5.3 mitigated head withholding with "head timestamps and direct owner contact when the owner is online". That mitigation only works for the owner's own grantees: a holder deeper in the chain has no owner address, and asking would require learning who the owner is (§ 14.1). Replaced with:

- **Quorum head read.** Ask up to `T = 8` serving peers for their head and take the highest one by **`(term, seq)` lexicographically**, after verifying the signature chains to `K`. Term dominates, so a head from an older term never wins on a larger `seq`. **Two heads with the same `(term, seq)` and different roots are equivocation** — the reader halts that Space's sync, reports it, and refuses to pick a winner. This keeps the rule § 6.5.3 already stated; R8 only removed the owner-contact fallback. Above eight, sample eight at random — the sample size equals the threshold, never smaller, because a smaller sample makes detection collapse at the boundary.
- **With one known source, nothing is claimed.** A peer that joined through one node has a one-element quorum; the sync status reports how many serving peers were consulted, and freshness is declared unguaranteed rather than faked.
- **Accepted cost:** a withholding node can hold such a peer on an old state undetected.

### 14.6 The read/pull invariant set

Each invariant names its trust boundary, because an invariant without a boundary is unfalsifiable — the flaw in Inv1. `B1` owner→holder, `B2` holder→provider, `B3` provider→holder, `B4` holder↔holder.

| ID  | Invariant                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Bound |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- |
| R1  | A Fetch-only holder receives ciphertext, encrypted pages and heads, and no key material.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | B1    |
| R2  | **Forward-looking; vacuous in v1.** A holder that received its capability from a non-owner peer must not be able to determine the owner's identity _easily_. With `Mint` removed every capability comes from an owner key, so no such holder exists. "Identity" has to be operationalised before this is testable — the candidates are the owner's NodeId, a seed fingerprint, and the set of `root_i` public keys, and the test differs for each. It binds as soon as a non-owner can issue (the replica question, § 14.8). Timing correlation and head-possession order are outside the test's scope — they are the accepted residual of § 14.1.                                                                                                                                                                                                                                                                                                                                                | B1    |
| R3  | A capability is usable only by the node it names. **Closed in v1:** the replica is deferred (§ 14.1), so no shape needs an exception. Its tests live at the two places a capability is actually presented — grant verification and key release — not on the fetch path, which presents none (§ 14.7).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | B1    |
| R4  | Revocation is forward-only: after an epoch rotation the holder cannot decrypt what was sequenced after it, and keeps what it already had.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | B1    |
| R5  | **Narrowed in R8.** After a purge, neither the key service nor the manifest yields a key that decrypts the content, and no device holds one. It is **not** a universal: content keys are `KDF(Space secret, plaintext hash)` (§ 14.4), so anyone who retains the Space secret and knows a plaintext hash can re-derive the key forever. Purge removes the _stored path_ to the key, not the arithmetic.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | B1    |
| R6  | **A fetch carries no capability, and the hash is the capability** (decided 2026-11-16, § 14.7). Authorisation is one test, the same for every provider shape: serve unless the requester's NodeId is on the deny list in the newest head the provider holds. Nothing else is checked — no grant, no projection, no cap on the wire. The property that makes this safe is arithmetic rather than state: the blob is the **ciphertext**, its hash covers the ciphertext, and the content key is `KDF(Space secret, plaintext hash)`, so **a peer cannot even name a hash from a Space it is not a member of**. What the provider learns is that someone asked for a hash.                                                                                                                                                                                                                                                                                                                           | B2    |
| R7  | Nothing is published to public infrastructure unless the operator opts in. **Contradicted today** by the hardcoded `presets::N0` (`startup.rs:146`). The runtime plan replaces the preset with a relay mode (off, always, trusted) and a publication switch, both defaulting to the private setting; it lands in `specs/endpoint-runtime.md` with the code PR (#461).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | B2    |
| R8  | Fetched content is verified against the manifest hash; a provider cannot substitute or truncate.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | B3    |
| R9  | Freshness is detectable against at least two independent sources. **Testable form:** the sync status reports which NodeIds were sampled and at which `(term, seq)`, so a test asserts the report, not the adjective. With one known source the status says so and freshness is _declared_ unguaranteed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | B3    |
| R10 | Co-membership is discoverable only along edges the revealed peer chose. A node answers a catalog query only from a peer its own admission policy admits, and no query is forwarded. Serving a Space is not consent to be listed: no catalog answer and no message on a Space ALPN carries a NodeId other than its sender's or recipient's, except inside a record signed by the key that NodeId names. **Testable form:** the protocol defines no message that returns a member list, and a wire capture of any catalog or Space ALPN exchange contains no NodeId that is not the sender, the recipient, one already given to the requester, or the signer of the record carrying it. Outside the test, accepted: a peer can name another to a third party through any channel the protocol does not carry (free text, a call, a pasted link), and nothing prevents it.                                                                                                                           | B4    |
| M1a | **No content oracle.** A peer must never learn whether another peer holds a given piece of content outside a Space both are members of; a miss is indistinguishable from "not a member". **Already deliberate in code:** `authorize_blob_access` runs every lookup a refusal needs before deciding, both deny paths cost the same, the batch variant examines every hash with no early exit, and the variant and logged reason stay server-side (`blob_auth.rs:327-331`, `:342-384`). **Two qualifiers:** the claim holds against peers that are _outside_ the requester's own Spaces — a provider always learns the requester's NodeId and the hash it asked for (R6), so it can tell that the requester holds _something_; and it does not depend on Space-keying the gate, because today's gate allows when **any** share referencing the hash has a grant for that peer (`:342-358`). One-Space-per-share shrinks `BlobShareIndex` entries over time but is not what makes the property true. | B2    |
| R11 | Symlinks are resolved by the **publisher**, relative to the Space root; a target outside the root is skipped with a warning; an ignored target is skipped with a warning; cycles are broken. The wire carries no link type. **Today symlinks are silently dropped**: the walker uses `follow_links(false)` (`fs/scan.rs:135`) so walkdir reports the link's own type, and `if !entry.file_type().is_file() { continue; }` (`:142`) skips them before the size probe at `:159`. No resolution, no containment check, no warning — which is the gap against this invariant, not a size leak.                                                                                                                                                                                                                                                                                                                                                                                                        | B1    |
| R12 | Dedup per Space (§ 14.4).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | —     |
| R13 | A peer with Read on two Spaces recognises identical files by comparing plaintext hashes from the manifests, without fetching. A Fetch-only peer cannot.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | B1    |
| R14 | Hardlinks, reflinks, ZFS blocks and copy-paste are indistinguishable on the wire: one entry per path, one blob per hash, no inode or link-count field.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | B1    |

**Cross-cutting policies settled with the set:**

- **Serving after a lapse (M2).** A former holder keeps its bytes and can still serve them, because bytes cannot be unshared. It cannot serve anything newer: it cannot decrypt the manifest pages of a later epoch, so it never learns the hashes of content produced after its revocation, and what it does serve is re-verified against the head it presents. It cannot sign a head — in v1 heads are signed by `K`-certified devices, and this peer's capability is revoked, not some group key missing — so it can serve **content** but not **as the same Space**, and a peer tells the difference from `seq` alone. Since § 14.7 the serving decision is the same one test for everyone — deny list only, no grant — so a former holder needs no special rule; the app default is to stop serving anyway, and the protocol is designed assuming that default is ignored. No revocation notice and no epoch field are added to the **fetch**; the deny list lives in the head, which every provider that subscribes already holds.
- **Selection stays local (M3).** No mechanism exists to publish `.kinhive-select` and none is planned; announcing it is not forbidden, so a later version may add one without repealing this. The residue is named: selection **leaks through fetch patterns**, because a provider sees exactly which hashes are requested. Selection decides what is _fetched_; free (#406) decides what is _kept_.

### 14.7 Fetch authorisation: the hash _is_ the capability

R6 as first written said the provider decides a fetch "from its own grant projection". That is only possible when the provider is the peer that issued the grant — the owner's own node. It does not hold for the three shapes the rest of this document creates: a Fetch holder serving onwards (P-CAP-14), a former holder (M2), and — once the replica is designed — a replica member. The provider-not-granter case had no rule at all.

**The property that removes the need for one.** The blob is the **ciphertext**. Its hash covers the ciphertext. The content key is `KDF(Space secret, plaintext hash)` (§ 14.4). Therefore:

> A peer cannot **derive** a hash from content alone: without the Space secret there is no way to turn a plaintext into the ciphertext whose hash the store is keyed by. So a peer that has never been a member cannot name anything in the Space, and membership is a precondition for asking the first question.

**What this does _not_ prove, and the document must say so.** A peer that _was_ a member keeps every hash it ever learned, and a manifest that leaks hands over hashes without keys. Against those two, the hash is **not** a capability: the only check left is the deny list. So the deny list is a **best-effort serving policy for old ciphertext**, not a security boundary. The read path's hard boundary is **epoch rotation**, which is what actually protects everything sequenced after a revocation (§ 14.5, R4).

**The gap this leaves, stated plainly:** a revoked peer that knows a hash can still fetch that ciphertext from _any provider whose held head predates the denial_, and a provider that never held a head at all (a pure store node) serves it under quota alone. With the epoch key it already had, it can decrypt content it **never fetched before revocation**. That is a real confidentiality gap and it did not exist under a grant check.

**Why the trade is still right:** the grant check only ever bound the node that _issued_ the grant. Every other provider had no rule at all, so a revoked peer could already fetch from any non-granter with a stale projection. The deny list is therefore not a regression against the grant check as it would actually have worked — it is a strict improvement over "no rule on most nodes", bought by giving up the hard stop at the granter's own node. Nothing here restores that hard stop; only epoch rotation does, and it does it for new content only.

**Two evasions, named:** a peer can rotate its iroh NodeId and present as a new peer, and a NodeId entry has no capability to expire with. Both are bounded by the fact that a fresh NodeId knows no hashes and by per-NodeId rate limits, but neither is closed.

So the hash is a capability. Not a token that is checkable, but a value that cannot be produced without the material that membership confers.

**The rule, therefore, is one test, identical for every provider shape:**

1. Serve unless the requester's NodeId appears on the deny list of the newest head the provider holds.
2. Check nothing else. No grant, no projection, no capability on the wire, no per-requester state.

**Four consequences, each accepted deliberately:**

- **Revocation latency becomes head-propagation latency, for everyone.** Under a grant check, the granter stopped serving a revoked peer instantly. Now every provider waits for a head carrying the revocation notice. In practice this costs one head, because the granter _is_ the sequencer and is the party writing that notice.
- **A pure store node has no head to check.** It holds ciphertext without keys and never subscribes, so it cannot consult a deny list and serves under quota and rate limits alone. That is safe — it has no key to protect and what it hands out is undecryptable — but it means a revoked peer keeps consuming its bandwidth until the operator removes the bytes. Named, not hidden.
- **A leaked manifest becomes bandwidth, not access.** If a manifest is backed up, exposed by a bug or handed over by a compromised member, the attacker gains hashes but no keys, so it can fetch ciphertext it cannot read. Under a grant check it would have been refused outright. The mitigation is rate limiting per NodeId plus the Store quota, not an authorisation check: it is a waste problem, not a confidentiality problem.
- **The provider learns less than before.** It no longer learns that the requester holds a grant, only that someone asked for a hash. That strengthens M1a rather than weakening it.

**What this retires:** the projected-grant query on the hot fetch path (`projected_peer_grants_for_node`, `blob_auth.rs:343`). `authorize_blob_access` loses its grant branch and keeps one question — is this NodeId denied — which is also what makes the current deny paths cost the same amount of work.

**What it does not retire:** the deny list itself, which now carries the whole weight of revocation on the read path, and therefore has to reach every provider that does hold a head.

### 14.8 What this revision leaves open

- **Brokered introduction** for co-membership: a peer that is asked offers to introduce the asker to other members, each side consenting. Not forwarding, because a third party must not reveal an identity. Kept implementable by R10: an introduction carries the introduced peer's own signed record, never a bare NodeId.
- **Tahoe-style child links** (a parent Space wrapping a child's key): deferred until duplication from overlapping shares has been measured.
- ~~A provider that is not the granter.~~ **Closed in § 14.7:** the fetch path checks no grant at all, so the question "who issued the grant" never arises. A former holder, a Fetch holder serving onwards and a replica member all authorise by the same one test.
- **R2 has no subject in v1.** Kept in the table as forward-looking rather than deleted, so that whatever the replica turns out to be inherits a statement to test against.
- **The replica, in full (owner decision 2026-11-16: defer until the read definition is settled).** What is deferred is not only recognition but the concept: in v1 every node is a peer and none is a replica member. Four questions go with it —
  1. _recognition_: whether two NodeIds can be known to be the same set, and by whom;
  2. _snapshot consistency_: whether members may serve different `seq` and how staleness is reported;
  3. _convergence_: whether members reconcile among themselves and what they transfer;
  4. _ejection_: how a member stops producing accepted heads without changing the Space's identity.

  Also deferred with it: whether `S` exists at all as a layer, what a member may issue, and whether device certificates ever travel — the last one is what decides if two members are linkable.

- **Who holds the Space secret, and where.** § 14.4 defines content keys as `KDF(Space secret, plaintext hash)` but never says who holds the secret or where it lives. It gates three things at once: R1 (a Fetch holder that has the secret is a reader, silently), R5 (purge cannot unsay a derivation), and re-sharing (a Fetch-only peer holds ciphertext and cannot seed a new Space's content keys, so **passing content on requires Read**). The natural answer is that the secret travels with the epoch key on the same release, which would make Fetch-without-the-secret a property rather than an invariant — but that is a decision, not a consequence.
- **Coverage signal.** The owner cannot learn whether anyone mirrors a full Space, and selective sync narrows what a peer can pass on without anyone being able to measure it. Belongs with the re-share work.

### 14.9 What changed in this document

**Settled 2026-12-13 (#461), discovery.** § 14.6's R10 and § 7.9's Discovery-records row now say that serving publishes nothing by itself; the R7 row points at the runtime plan that replaces the preset; § 6.5.12 scopes T0 to an endpoint and defers it with public listing; § 14.8's brokered introduction is marked implementable through a signed record. § 13.3's "an activated Serve still adds one provider record per Space" is superseded by those rows and kept as the reasoning trail.

**Edited directly, because they are recommendations or glossary rather than reasoning:**

- **Before § 1:** a "How to read this document after R8" notice, because roughly forty passages in § 5–§ 8 still describe delegated minting as a live mechanism and were deliberately not rewritten (§ 14.3).
- **Summary block at the top:** the rights bullet (no `Mint`, `path scope` Write-only), the Serve bullet struck as withdrawn in R7, "mint policy" → "grant policy", the A11 bullet struck, and the R2 line annotated.
- § 5.3: the `Capability` and `Right` cells, the key-role row (seed/`root`/`K`/`S`/device), and the re-share-mode row (delegated withdrawn).
- § 5.4: P-CAP-01 (adds `S`), P-CAP-04 (superseded), P-CAP-13 (narrowed), P-CAP-21 (moot), P-CAP-32 and P-CAP-33 (one seed and one kit instead of one per Space).
- § 5.5: the `Mint` row removed from the table and from the mermaid diagram; the `Read` row notes no path scope; a paragraph framing the remaining Mint text as a reasoning trail.
- § 5.6: the delegated re-share row annotated.
- § 6.5.1 and § 6.12: the blob-gate bullet and the transport item — no capability and no grant check on the fetch; the deny list is the only test (§ 14.7).
- § 6.5.2 and § 6.5.13: supersession banners.
- § 6.5.3: freshness moves from owner contact to a quorum head read, with the corrected reason.
- § 6.5.4: the key-hierarchy table rebuilt for the seed/`root`/`K`/`S` shape; dedup decided (keyed-convergent), closing the prototype item.
- § 6.5.8: the delegation-graph row retired.
- § 6.5.9: the `domain/space.rs` row says `id` becomes `K`, not the root public key.
- § 6.12: the rights bullet and the "authorised per `(Space, hash)` from the session's capability" item.
- § 6.5.4: the `S` row marked deferred.
- § 7.1: A1, A11 and A14 marked moot.
- § 7.6: the spec instructions for `specs/authorization.md` and `specs/space-identity.md`.
- § 8: the items that kept `Mint` live, plus a new gate item saying R8 is not yet implemented.
- **The grant-lapse consequence, wherever it appeared** (owner review #527): the summary bullet, § 5.4 (P-CAP-15, P-CAP-26), § 6.5.7, § 6.5.14 (lapse, what the lapse ends, two clocks and the DROP node), § 6.5.17, the Story 91 row of § 6.9, the A16 row of § 7.1 and the lease test of § 7.5 now say a lapsed grant stops use, service and renewal but does not delete the synced copy — freeing that storage is the holder's own decision. § 10.16 and § 11.2 keep the R3/R4 records verbatim with the correction marked beside them.

**Not changed, deliberately:**

- **§ 9–§ 13** are the records of R2, R3, R4, R6 and R7 and keep their reasoning intact.
- **The remaining Mint passages** elsewhere in § 5–§ 8. They are covered by the notice before § 1. If this document is ever promoted or superseded wholesale, they should be deleted rather than annotated.

**Not changed here: `specs/`.** `specs/` are living specifications and describe behaviour that exists. R8 describes behaviour nothing implements, and § 5.4 already says proposed rules are "not normative until promoted into `specs/`". Promoting the invariant set now would make the specs describe unbuilt code. It belongs with the rung work, and #500 (an index of every invariant with link and completeness tests) is the vehicle.

---

## 15. R9 — owner-device standing replaces the key-release role (2026-12-17)

Owner instruction (2026-12-17): "zapisz jak opus rekomenduje." Adopted from Opus review 04.

**Decision.** The separate key-release role is removed. Key release is performed by a non-revoked owner device in standing that holds the current epoch key; the device holding the live term is always in standing. It is never obtainable through Mint. The current sequencer records each owner device's last authenticated contact. A device silent for longer than the standing window (default: the maximum window) loses standing. The sequencer then stops sequencing its mint records, delivering epoch keys to it and accepting its liveness receipts, until the owner re-admits it on the sequencer, which is an event. No non-sequencer device confers standing. Revoking an owner device rotates the epoch. K1 refuses a window whose issuing device is revoked or out of standing on the releasing device's record.

**Why.** The role gated only the releasing device, not a minting device: a zombie with a valid non-expiring device certificate could mint a Read window for a sock-puppet and ask an honest role-holding sequencer for the key; K1 checked chain, holder, deny list and mint policy, never the minter's role. It also disabled release on the sequencer in a two-device Space and lapsed into pure availability loss. Prior art has no separate key-release role; Signal, Tailscale and MLS bound the whole device by inactivity, and Keybase, Matrix and SSB rotate on revocation.

**Supersedes.** P-CAP-19 and P-CAP-30 are rewritten in § 5.4. Protection (v) (§ 6.5.15), K1 (§ 6.5.4), roles versus rights (§ 5.5), the sequencer-terms test (§ 7.5), edge case 19 (§ 7.2) and the phase/risk rows referring to the role are updated in place. § 11.4 is the historical record of R4 and is not rewritten; this section supersedes its reasoning. Superseded-in-R9 markers sit on the A18 decision (§ 7.1), the § 7.7 row, § 7.8 item 37 and the § 8 readiness item.

**Rung 4 effect.** Unchanged: the live-term holder releases and a superseded-term zombie releases nothing. The clause from the 2026-12-17 answer that "the separate role binds only from the second owner device onward" is void.
