# Protocol — the structural base

Every statement here holds structurally: a hostile fork cannot break it without
breaking verification. These are product truths, not mechanisms — they name no
key, token, crate or wire format, and they are meant to survive any of those
changing.

Nothing here cites a source. Provenance runs the other way: the detail layer
traces its derived rules back to these statements.

## Trust and authority

- **Each Space's owner is the only source of permission for that Space.** "Permissions
  must NEVER propagate peer-to-peer. A grant is a local, owner-authored edge;
  revocation authority stays strictly on the granting side." An isolated re-share
  creates a new Space owned by the re-sharer, so the origin's grants and revocations
  never reach into it. Revocation ends future access; it does not take back what was
  already read.
- **Access is held, not asked for.** The owner compared the candidate models and
  confirmed the held-permission design: a member acts on what it was given rather
  than asking the owner each time.
- **Helpers stay blind.** Peers that store or re-serve content hold ciphertext only:
  they must not be able to read it, and no authority ever passes through them — only
  an owner decision can bind a capability. Re-serving the bytes themselves is not
  something the protocol can prevent, and that is accepted: an onward recipient
  gains bytes, not keys.
- **Holding implies the right to re-offer.** Anyone who holds content may serve it;
  whether they actually do is their own switch, not a second permission.
- **Grants last, the wire refreshes.** To the user a grant can be for any length of
  time, but underneath it renews at a bounded interval; when the owner's side stops
  answering, the holder lets the grant go — it stops using it, serving it and
  renewing it.
- **A Space can outlive its owner by being frozen.** A Space may be published once —
  keys handed to a fixed set of holders — after which nothing needs the owner: every
  holder is then an equal seed of ciphertext, and a frozen Space is meant to live
  forever. Its grants never expire, so the renewal rule above does not reach it; the
  price is named, not hidden — no revocation, no membership control and no purge
  after the freeze.

## Privacy

- **Nothing is shared unless it is granted.** Content and metadata always sit behind
  entitlements, and what a hostile peer can obtain is bounded here — never left to
  our client's good behaviour.
- **A re-share carries nothing of its origin.** C's Space is B's own: its keys, its
  history and its membership are separate, and no wire artifact names A — unless C
  knows A through other trust. The origin is not hidden from observation: who
  re-shared from whom can sometimes be inferred from timing and the order of
  possession, and that is accepted.
- **A Space's identity does not name its owner.** Whoever holds the Space should not
  be able to learn who owns it without effort: no wire artifact names the owner. Two
  residues are accepted and named: the sequencing device's key is a public pseudonym,
  and tracing the owner from the timing of newest-version possession is possible.
  Hiding the sequencer key is not planned.

## Access levels

- **Backup is pull without read.** Pulling is an access level of its own from the
  start: a peer may fetch content — and mirror it onward — without ever receiving
  what decrypts it, whether or not it can also read. Multi-source fetching uses it
  even where read exists.
