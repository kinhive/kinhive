# Backup area — ideas

The backup path is everything about a Space's bytes living on peers that cannot read them: holding a copy, offering it onward, and what "the copy exists" can honestly promise. This file says what must always be true there. How it is done lives in the detail layer.

The model — what the app is, what a Space is, and the roles — opens `app.md`; this file uses that vocabulary without restating it.

## What a backup peer may hold and re-offer

Two uses drive the pull-only level: a copy kept for safekeeping on a trusted peer, and an extra place to pull the same bytes from on an untrusted one.

- **Bytes, not keys.** A backup peer holds ciphertext it cannot read. No authority ever passes through it — it can grant nothing, in the Space it mirrors or anywhere else.
- **Keeping a copy is an access level of its own.** Holding a Space's bytes for safekeeping is not a lesser read and not a permission asked for each time: a peer may fetch the bytes and keep them without ever receiving what decrypts them.
- **Pull-only is a choice only for a peer that could do more.** A peer that could read may still keep and offer a copy as bytes alone — the whole Space or pieces of it — without ever using what decrypts it. A peer whose only right is pull has no such choice: pull-only is its necessity, not a level it picked — the only alternative is to ignore the grant.
- **The copy is a copy.** Holding a Space's bytes brings nothing of the Space with them: not membership — that still begins with an invitation — not a say in its history, not a share of its owner's authority.
- **Holding implies the right to re-offer.** A peer that holds the bytes may serve them onward; whether it actually serves is its own switch — a choice it makes and can unmake — never a second permission the owner grants.
- **A copy has no guest list.** Serving checks no grant: whoever holds bytes may offer them to whoever asks, and which requests it answers is its own choice, made on the same basis a reader's is. The only gate on a copy's onward flow is refusal — the deny entries a holder has seen — never a permission each server must hold.
- **A copy can come home.** The same offer that carried the bytes out can carry them back: a backup peer can serve the owner's own side again, and needs nothing extra to do it.
- **Holding never becomes sharing.** A pull-only peer can mirror its copy but cannot pass the content on as a share: sharing content needs read, and holding ciphertext is not read. The most it could seed a new Space with is the same ciphertext as an unnamed blob — a mirror under a new name, never a share of the content.
- **A backup is offered, not asked for.** A copy arrangement starts with the peer that will hold it offering space — "you may keep bytes with me" — never with the owner requesting it; the consent is the holder's either way.

## How availability survives the owner's absence

- **In an owned Space, availability is the owner's policy.** A grant renews at a bounded interval while the owner's side answers for it; the bound doubles as the signal of absence — a lapse is how a holder learns the side answering may be gone. On it the holder lets the grant go — it stops using it, serving it and renewing it — a mirrored copy stops being served, and what it still holds is its own to keep or clear. An owned Space's reachability ends with the side that answered for it.
- **Holding a copy never stands in for the owner.** Backup peers keep bytes alive; they cannot keep an owned Space governed. When the owner is gone for good, an owned Space's only path is the succession the kit was made for: authority moves to a successor under the same identity, and no amount of held copies replaces it.
- **Continuity with no owner is what the frozen shape buys.** A frozen Space is published once — to an initial set of holders declared at publication, possibly empty — after which nothing needs an owner: its grants never expire, every holder is an equal seed, a holder may pass what it received to anyone it chooses, and whom a node serves is its own, always-changeable list. The price is named, not hidden: no revocation, no membership control, no purge.
- **The shape is chosen at publication and never added later.** A Space is born owned or frozen and keeps the shape it was born with; continuity past the owner's absence cannot be attached afterward — changing a Space's shape means publishing its content as a new Space.

## The honest limits

- **Bytes already held cannot be recalled.** Revocation and lapse are forward-looking: what a peer already holds stays held, in either shape of Space.
- **No holder can be made to delete.** When a grant ends the bytes stay on the peer's disk, and what happens to them is the holder's own storage decision — permission reaches the wire, never the disk.
- **[client] A copy kept for backup outlives the grant that carried it.** Our software does not free a held copy when its grant lapses; freeing it stays the holder's own choice, never automatic.
- **[client] Our software stops serving a lapsed grant; a stranger's copy may still move.** Our holder honours the lapse and stops offering the copy. Whether any other holder stops is out of protocol reach — a copy that exists can still be served onward, and that is accepted — but what such a copy serves is only ever what it already held, never anything newer.
- **A copy that stops being served cannot be made to serve again.** Serving is the holder's switch in both directions; no grant can force a disk to stay online or to come back.
- **A copy may keep only part of a Space — and nothing measures which part.** A peer that keeps pieces can only ever pass on the pieces it keeps; how much of a Space any copy really covers is not something any peer can see.
- **There is no measurable promise that a copy exists.** The owner cannot learn whether anyone mirrors a whole Space; a Space can thin to no reachable copies and nobody is told. Even a frozen Space's "lives forever" means only that nothing expires — every holder may walk away at will, and if all do, the Space is gone.

## What must never happen

- A pull-only holder receives what decrypts. Keeping or serving a Space's bytes never upgrades itself into reading them.
- Holding a copy becomes permission in the Space it mirrors — a backup peer grants nothing, and its holding never widens into membership, authority or a say in the Space's history.
- A backup arrangement quietly becomes a second authority, or a holding binds forever without being named — where a holding is meant to be termless (a frozen Space) that is stated when the grant is accepted, never smuggled in later.
- A pull-only peer passes content into a new Space — a mirror of ciphertext is all it can ever produce.
- **[client]** Our software shows backup it cannot verify — a coverage claim, a mirror count, a "safely backed up" that nothing measured. Where coverage is unknowable the software says so or stays silent.

## What this area does not decide

Each of these is a door left open, with the constraint that holds even while it stays open:

- **Partial holding.** A Space kept by many peers in pieces — a collection no single node holds in full — stays an open door, deliberately unforeclosed. The standing constraint: a peer that keeps a piece can only ever pass on that piece, and the coverage limit above only sharpens as copies get more partial.
- **Proof of possession.** Whether a peer must ever prove it really holds what it declares — a whole Space, a fragment of one, a single file — stays shelved: kept implementable, designed nowhere, wanted most where no owner remains to answer. The standing constraint: a claim to hold is a claim, and clients treat it as one.
- **The replica.** Whether owner-side peers can hold and serve a Space as one recognised set stays deferred in the detail layer, which names the four questions it must answer. The standing constraint: today every node is a peer and nothing is a replica member.
- **Who holds the Space's own secret.** A reader receives what decrypts; a pull holder never does. For a frozen Space the release is settled: it gives a reader what decrypts and never the Space's own secret. Whether anything else ever holds it stays open. The standing constraint: whoever holds it is a reader — it must never reach a peer that was only asked to keep bytes.
- **Coverage as a product feature.** Coverage and copy-count become something the software shows — decided — but only once they are honestly measured; how to measure them stays open (the proof-of-possession door). The standing constraint: until it is measured, nothing may display it — the never-list above already holds.
- **Asking a friend for space.** Whether the owner may ever initiate a backup arrangement — asking a peer to keep a copy as a friendly favour — stays open; today the initiative sits only with the peer offering its space. The standing constraint: the holder consents either way, and serving stays its own switch.
- **The owner hinting where a copy re-serves.** Whether the granting owner may suggest peers a holder could serve to — an application-level courtesy, never a protocol gate, meant only to add a download source — stays open. The standing constraint: serving checks no grant, and whom a copy answers is the holder's choice.
- **The lapse default as a client setting.** Whether our software ever exposes what a lapse does to a held copy as a configurable default stays open. The standing constraint: freeing stays the holder's own choice, never automatic.
- **Storage pooling.** Contributed disk between strangers — quotas, accounting, rented space — is a different future area. It shares this file's ciphertext-only boundary and nothing else; it is not another name for partial holding.

---

_The detail layer points here, not the other way round: the pull, serve and lapse rules — and the enforced gates that land with them — trace back to the statements above. `README.md` names the documents that hold them._
