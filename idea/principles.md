# Principles — the owner-stated base

Every statement here is the owner's, traced to where she said it. Nothing here was
invented by an analysis; analysis-derived rules live in the detail layer and are
marked `derived — needs owner confirmation` if they ever appear here.

These are product truths, not mechanisms. They name no key, token, crate or wire
format, and they are meant to survive any of those changing.

Each normative statement carries one of two classes. **[protocol]** holds
structurally — a hostile fork cannot break it without breaking verification.
**[client]** is a promise about what our software does: behaviour, not a capability
the protocol grants or removes. Statements without a class are product facts.

## Trust and authority

- **Each Space's owner is the only source of permission for that Space.** "Permissions
  must NEVER propagate peer-to-peer. A grant is a local, owner-authored edge;
  revocation authority stays strictly on the granting side." An isolated re-share
  creates a new Space owned by the re-sharer, so the origin's grants and revocations
  never reach into it. Revocation ends future access; it does not take back what was
  already read. **[protocol]** — who may grant or revoke; **[client]** — how promptly
  a holder acts on a revocation it has seen. (brief § 1.2; restated wording approved
  in R3; owner review, #525)
- **Co-ownership between people is not designed, and not forbidden.** Today one
  Space has one owner; what looks like sharing power is delegation the owner can
  take back — except recovery, which is succession, not shared governance. (R6;
  owner review, #527)
- **Losing every device does not lose a Space.** A recovery kit made once restores
  the owner's authority and the content, under the same identity; if the kit is
  gone too, nothing restores it and the Space must begin again. (R4 § 11.5 and
  § 6.5.15; R8 § 14.1; #525 § 8.3)
- **The master secret stays off anything that goes online.** One offline copy by
  default, custodian pieces when the Space is meant to outlive the owner, and it
  comes out only for a deliberate ceremony. (R4 § 11.5; R6 § 12)

## Privacy

- **Privacy first.** "Deny-by-default everywhere; content and metadata always
  behind entitlements; minimal information leakage to unauthorized peers; no open
  discovery of content; fail-closed on errors." (brief § 1.2; the discovery clause
  bars mandatory or default open discovery — an opt-in the owner adds later is
  allowed; owner review, #525) Deny-by-default and fail-closed are **[client]**; what
  a hostile peer can obtain is bounded by **[protocol]**.
- **A node that was not invited does not answer.** No handshake, no refusal, no
  error — an uninvited probe meets silence. **[client]** (R2 § 9.2, tier T0)
- **Existence privacy is tiered, and its residue is named.** The aim is to look
  like a dead port; traffic analysis, timing, and the metadata of relays and
  discovery stay observable, and that is accepted. **[client]** (R2 § 9.2 and
  § 6.5.12; owner review, #527)
- **A re-share carries nothing of its origin.** C's Space is B's own: its keys, its
  history and its membership are separate, and no wire artifact names A — unless C
  knows A through other trust. **[protocol]** (R2 § 9.3; isolated-by-default
  re-confirmed in R5)
- **The origin is not hidden from observation.** Who re-shared from whom can
  sometimes be inferred from timing and the order of possession, and that is
  accepted. (owner review, #527; R2 § 9.3 and the R5 note)
- **A Space's identity does not name its owner.** Whoever holds the Space should not
  be able to learn who owns it without effort: no wire artifact names the owner.
  Two residues are accepted and named: the sequencing device's key is a public
  pseudonym, and tracing the owner from the timing of newest-version possession is
  possible. **[protocol]** (R8 § 14.1; owner review, #527: hiding the sequencer
  key is not planned)

## The product

- **Continuous folder sync, shared as Spaces.** Invite-based sharing, read-only
  joins, revocable write edges. (brief § 1.2)
- **One share is one Space.** Her model of the product: pick what kinhive may see,
  then pick a file, folder or drive to share — each share is its own Space today; whether a
  Space may grow beyond its first pick is an open door the write round must not forbid.
  (R8 § 14.2; owner review, #527)
- **Access is held, not asked for.** The owner compared the candidate models and
  confirmed the held-permission design: a member acts on what it was given
  rather than asking the owner each time. **[protocol]** (brief § 1.3, P1;
  decision after R3 and #523)
- **Helpers stay blind.** Peers that store or re-serve content hold ciphertext
  only: they must not be able to read it, and no authority ever passes through
  them — only an owner decision can bind a capability. Re-serving the bytes
  themselves is not something the protocol can prevent, and that is accepted: an
  onward recipient gains bytes, not keys. **[protocol]** (brief § 1.3, P2 and
  consequence 4)
- **Backup is pull without read.** Pulling is an access level of its own from the
  start: a peer may fetch content — and mirror it onward — without ever receiving
  what decrypts it, whether or not it can also read. **[protocol]** (brief § 1.3,
  P3; owner review, #527: pull-only ships from day one, and multi-source fetching
  uses it even where read exists)
- **Holding implies the right to re-offer.** Anyone who holds content may serve it;
  whether they actually do is their own switch, not a second permission.
  **[protocol]** (R7)
- **Access has no expiry the user can see.** A grant is not a countdown: it lasts
  as long as the owner's side keeps answering for it. **[client]** (R3 A16, R4 A17)
- **Silence ends the grant and frees the space.** When the owner's side stops
  answering, the holder lets the grant go and frees the storage it was keeping for
  it. **[protocol]** — the bounded renewal underneath; **[client]** — letting go
  and freeing storage. (R3 A16, R4 A17)
- **A Space can outlive its owner by being frozen.** A Space may be published
  once — keys handed to a fixed set of holders — after which nothing needs the
  owner: every holder is then an equal seed of ciphertext, and a frozen Space is
  meant to live forever. Its grants never expire, so the renewal rule above does
  not reach it; the price is named, not hidden — no revocation, no membership
  control and no purge after the freeze. **[protocol]** (owner decision, #525; the mechanics
  wait for #539)
- **kinhive is a polite peer.** Our node honours deny entries it has seen, respects
  other peers' rate limits and quotas, and backs off when the other side refuses.
  **[client]** — on the wire there is no duty to obey a limit: enforcement is
  always the serving side's self-defence, never the requester's obligation. (owner
  review, #525)

## Direction

- **kinhive builds its own protocol on iroh.** Other iroh-stack libraries are
  allowed only where they do not block the assumptions above. (owner decision, confirmed in
  review #527; a direction statement, so it names today's substrate on purpose)

---

_Provenance prefixes used above: "brief" = the owner's analysis brief quoted in R8
§ 1.2–1.3; "Rn" = owner review/Q&A rounds recorded in R8 § 9–§ 14. The detail layer
traces every derived rule back to one of these statements._
