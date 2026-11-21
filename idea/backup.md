# Backup area — ideas

The backup path is everything about a Space's bytes living on peers that cannot
read them: holding a copy, offering it onward, and what "the copy exists" can
honestly promise. This file says what must always be true there. How it is done
lives in the detail layer.

The model — what the app is, what a Space is, and the roles — opens `app.md`;
this file uses that vocabulary without restating it.

## What a backup peer may hold and re-offer

- **Bytes, not keys.** A backup peer holds ciphertext it cannot read. No
  authority ever passes through it — it can grant nothing, in the Space it
  mirrors or anywhere else.
- **Keeping a copy is an access level of its own.** Holding a Space's bytes for
  safekeeping is not a lesser read and not a permission asked for each time: a
  peer may fetch the bytes and keep them without ever receiving what decrypts
  them.
- **The copy is a copy.** Holding a Space's bytes brings nothing of the Space
  with them: not membership — that still begins with an invitation — not a say
  in its history, not a share of its owner's authority.
- **Holding implies the right to re-offer.** A peer that holds the bytes may
  serve them onward; whether it actually serves is its own switch — a choice it
  makes and can unmake — never a second permission the owner grants.
- **A copy has no guest list.** Serving checks no grant: whoever holds bytes may
  offer them to whoever asks, and the only gate on a copy's onward flow is
  refusal — the deny entries a holder has seen — never a permission each server
  must hold. _(derived — needs owner confirmation)_
- **A copy can come home.** The same offer that carried the bytes out can carry
  them back: a backup peer can serve the owner's own side again, and needs
  nothing extra to do it. _(derived — needs owner confirmation)_
- **Holding never becomes sharing.** A pull-only peer can mirror its copy but
  cannot pass the content on as a share: starting a new Space needs read, and
  holding ciphertext is not read.

## How availability survives the owner's absence

- **In an owned Space, availability is the owner's policy.** A grant renews at a
  bounded interval while the owner's side answers for it; when the owner's side
  stops answering, the holder lets the grant go — it stops using it, serving it
  and renewing it — and a mirrored copy stops being served. An owned Space's
  reachability ends with the side that answered for it.
- **Holding a copy never stands in for the owner.** Backup peers keep bytes
  alive; they cannot keep an owned Space governed. When the owner is gone for
  good, the Space's only path is the succession the kit was made for: authority
  moves to a successor under the same identity, and no amount of held copies
  replaces it.
- **Continuity with no owner is what the frozen shape buys.** A frozen Space is
  published once to a fixed set of holders; its grants never expire, every
  holder is an equal seed, and nothing needs an owner after the freeze. The
  price is named, not hidden: no revocation, no membership control, no purge.
- **The shape is chosen at publication and never added later.** A Space is born
  owned or frozen and keeps the shape it was born with; continuity past the
  owner's absence cannot be attached afterward — changing a Space's shape means
  publishing its content as a new Space.

## The honest limits

- **Bytes already held cannot be recalled.** Revocation and lapse are
  forward-looking: what a peer already holds stays held, in either shape of
  Space.
- **No holder can be made to delete.** When a grant ends the bytes stay on the
  peer's disk, and what happens to them is the holder's own storage decision —
  permission reaches the wire, never the disk.
- **[client] Our software stops serving a lapsed grant; a stranger's copy may
  still move.** Our holder honours the lapse and stops offering the copy.
  Whether any other holder stops is out of protocol reach — a copy that exists
  can still be served onward, and that is accepted — but what such a copy serves
  is only ever what it already held, never anything newer.
- **A copy that stops being served cannot be made to serve again.** Serving is
  the holder's switch in both directions; no grant can force a disk to stay
  online or to come back.
- **A copy may keep only part of a Space — and nothing measures which part.** A
  peer that keeps pieces can only ever pass on the pieces it keeps; how much of
  a Space any copy really covers is not something any peer can see.
- **There is no measurable promise that a copy exists.** The owner cannot learn
  whether anyone mirrors a whole Space; a Space can thin to no reachable copies
  and nobody is told. Even a frozen Space's "lives forever" means only that
  nothing expires — every holder may walk away at will, and if all do, the
  Space is gone.

## What must never happen

- A pull-only holder receives what decrypts. Keeping or serving a Space's bytes
  never upgrades itself into reading them.
- Holding a copy becomes permission in the Space it mirrors — a backup peer
  grants nothing, and its holding never widens into membership, authority or a
  say in the Space's history.
- A backup arrangement quietly becomes a second authority, or a holding binds
  forever without being named — where a holding is meant to be termless (a
  frozen Space) that is stated when the grant is accepted, never smuggled in
  later.
- A pull-only peer passes content into a new Space — a mirror of ciphertext is
  all it can ever produce.
- **[client]** Our software shows backup it cannot verify — a coverage claim, a
  mirror count, a "safely backed up" that nothing measured. Where coverage is
  unknowable the software says so or stays silent.

## What this area does not decide

Each of these is a door left open, with the constraint that holds even while it
stays open:

- **Partial holding.** A Space kept by many peers in pieces — a collection no
  single node holds in full — stays an open door, deliberately unforeclosed. The
  standing constraint: a peer that keeps a piece can only ever pass on that
  piece, and the coverage limit above only sharpens as copies get more partial.
- **Proof of possession.** Whether a peer must ever prove it really holds what
  it declares stays shelved — kept implementable, designed nowhere. The standing
  constraint: a claim to hold is a claim, and clients treat it as one.
- **The replica.** Whether owner-side peers can hold and serve a Space as one
  recognised set stays deferred in the detail layer, which names the four
  questions it must answer. The standing constraint: today every node is a peer
  and nothing is a replica member.
- **Who holds the Space's own secret.** A reader receives what decrypts; a pull
  holder never does. Whether anything else ever holds the Space's own secret
  stays open. The standing constraint: whoever holds it is a reader — it must
  never reach a peer that was only asked to keep bytes.
- **Coverage as a product feature.** Whether copy-count or coverage is ever
  measured and shown stays open. The standing constraint: until it is measured,
  nothing may display it — the never-list above already holds.
- **Storage pooling.** Contributed disk between strangers — quotas, accounting,
  rented space — is a different future area. It shares this file's
  ciphertext-only boundary and nothing else; it is not another name for partial
  holding.

## Open questions (owner)

1. **May the owner ask a peer to keep a copy, or only let it happen?** Options:
   (a) **recommended** — the owner may express backup intent to a peer, always
   with that peer's consent; the serve switch stays its own either way;
   (b) backup stays purely holder-chosen and the owner never expresses intent. A
   copy the owner can ask for turns backup from accident into intent.
2. **What does our software do with a copy kept for backup whose grant has
   lapsed?** Options: (a) **recommended** — a copy held for backup's sake
   outlives the grant by default; freeing it stays the holder's choice, never
   automatic; (b) no special treatment — a lapsed copy is a lapsed copy,
   whatever it was kept for. A backup copy that evaporates on lapse defeats the
   reason it was kept.
3. **Should backup coverage ever become something the software shows?** Options:
   (a) **recommended** — yes, once coverage is measurable, and nothing is shown
   before then; (b) never — coverage stays unmeasured by design. "The copy lives
   on" is only worth showing if it is measured; the never-list already bars
   faking it meanwhile.
4. **The statements marked `derived` above** — confirm them or keep them marked?
   Options: (a) **recommended** — confirm; both follow from pull and re-offer as
   already settled; (b) keep them marked until the detail layer lands the pieces
   they rest on. They are consequences rather than new decisions, so confirming
   records what the settled rules already imply.

---

_The detail layer points here, not the other way round: the pull, serve and
lapse rules — and the enforced gates that land with them — trace back to the
statements above. `README.md` names the documents that hold them._
