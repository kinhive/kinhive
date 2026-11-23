# Protocol — the structural base

Every statement here holds structurally: a hostile fork cannot break it without breaking verification. These are product truths, not mechanisms — they name no key, token, crate or wire format, and they are meant to survive any of those changing.

Nothing here cites a source. Provenance runs the other way: the detail layer traces its derived rules back to these statements.

## Trust and authority

- **Each Space's owner is the only source of permission for that Space.** "Permissions must NEVER propagate peer-to-peer. A grant is a local, owner-authored edge; revocation authority stays strictly on the granting side." An isolated re-share creates a new Space owned by the re-sharer, so the origin's grants and revocations never reach into it. Revocation ends future access; it does not take back what was already read.
- **Access is held, not asked for.** The owner compared the candidate models and confirmed the held-permission design: a member acts on what it was given rather than asking the owner each time.
- **Helpers stay blind.** Peers that store or re-serve content hold ciphertext only: they must not be able to read it, and no authority ever passes through them — only an owner decision can bind a capability. Re-serving the bytes themselves is not something the protocol can prevent, and that is accepted: an onward recipient gains bytes, not keys.
- **Holding implies the right to re-offer.** Anyone who holds content may serve it; whether they actually do is their own switch, not a second permission.
- **Grants last, the wire refreshes.** In an owned Space a grant can be for any length of time to the user, but underneath it renews at a bounded interval; when the owner's side stops answering, the holder lets the grant go — it stops using it, serving it and renewing it.
- **A Space is born owned or frozen, and keeps the shape it was born with.** An owned Space is governed: its owner orders change, its grants refresh, and revocation ends future access. A frozen Space is published once — its keys handed to an initial set of holders declared at publication, possibly empty — after which nothing needs an owner: every holder is an equal seed of ciphertext, the content never changes, and its grants never expire. The declared set is the distribution at publication, not a protocol object: afterwards key material moves holder-to-holder as a bearer artefact, and whom a node serves is its own, always-changeable list.

  The price is named, not hidden: after the freeze there is no revocation, no membership control and no purge. Changing a Space's shape means publishing its content as a new Space.

## Privacy

- **Nothing is shared unless it is granted.** Content and metadata always sit behind entitlements, and what a hostile peer can obtain is bounded here — never left to our client's good behaviour.
- **A re-share carries nothing of its origin.** C's Space is B's own: its keys, its history and its membership are separate, and no wire artifact names A — unless C knows A through other trust. The origin is not hidden from observation: who re-shared from whom can sometimes be inferred from timing and the order of possession, and that is accepted.
- **A Space's identity does not name its owner.** Whoever holds the Space should not be able to learn who owns it without effort: no wire artifact names the owner. Two residues are accepted and named: the sequencing device's key is a public pseudonym, and tracing the owner from the timing of newest-version possession is possible. Hiding the sequencer key is not planned.

## Access levels

- **Backup is pull without read.** Pulling is an access level of its own from the start: a peer may fetch content — and mirror it onward — without ever receiving what decrypts it, whether or not it can also read. Multi-source fetching uses it even where read exists.
