# Read area — ideas

The read path is everything about getting shared content onto another device:
joining, pulling, decrypting, staying fresh. This file says what must always be
true there. How it is done lives in the detail layer.

Provenance: every statement here traces to the § 2.1 inventory in the #527 analysis
(O1–O18) unless it is marked `derived — needs owner confirmation`. The inventory
carries the citations; this file does not repeat them.

## What the app is

kinhive syncs folders between devices and people. An owner picks what may be
shared at all, then shares it; other peers hold copies, read what they are allowed
to, and may help carry bytes further. At the network level every node is a peer;
the differences are in what each peer is allowed to hold and do.

## What a Space is

One share — a file, a folder or a drive — is one Space today; whether a Space may grow
beyond its first pick is an open door the write round must not forbid. A Space has its own
members, its own history and its own secret: access to one Space says nothing
about any other, and overlapping shares overlap only on the owner's disk.

## The roles

- **Owner** — the person the Space belongs to. The only source of permission:
  grants, revocations, writes becoming official. Acts through their own devices.
- **Member (reader)** — a peer the owner granted read access to. Receives what
  decrypts the content, sees changes as they come, may re-offer the bytes it holds.
- **Provider / pull holder** — a peer that stores or re-serves ciphertext: a backup
  peer, a mirror, a storage helper. Holds bytes it cannot read and can grant
  nothing.

One node can be several roles across different Spaces, and a member can choose
to act as a provider — that choice is its own switch, not a permission.

## What a member gets

- **A Space stays in step across the devices that hold it.** Every holder sees the
  same Space, kept current, with no server in the middle.
- **Entry begins with an invitation.** A peer joins a Space because the owner's
  side invited it. Knowing a Space exists — or holding a piece of its bytes — is
  not membership.
- **Joining gives use, not authority.** An invitation grants pull at least and
  read at most; write is a separate grant the owner keeps.
- **Permission is held, not asked for.** A member acts on what it was given; it
  does not go back to the owner each time.
- **Grants are given in pieces.** What the owner hands out is always a part of
  access — and a part once held can never make itself bigger.
- **A grant belongs to the peer it was made for.** Copied into anyone else's
  hands it is nothing; the owner's permission reaches only the peer it names.
- **Access can stop at pull.** Pull is a level of its own from the first release:
  a peer may hold a Space's bytes, and offer them onward, without ever receiving
  what decrypts them — and a reader pulls too, often from several holders at once.
- **A Space's state follows from what happened to it.** Holders that saw the same
  history arrive at the same result. _(derived — needs owner confirmation)_
- **A grant can be bounded** — by use, by time, or by taking it back — and a grant
  taken back ends whatever grew from it.

## What must never happen

- A peer gives another peer permission. Only the owner grants; nobody else's
  holding becomes authority.
- A ciphertext-only holder receives key material. Pulling bytes never upgrades
  itself into reading them.
- A stranger learns that a Space — or the node — exists.
- A member of one share sees the owner's other shares, or learns who the owner
  is from the share itself.
- A re-share exposes the origin: the recipient sees only the re-sharer's share.
- A revoked member reads anything produced after the revocation. (Honest limit:
  bytes already held cannot be un-held — revocation is forward-looking, not a
  recall.)
- Content arrives altered. What a peer fetches is checked against what the owner
  published.

## What it rests on

- **Our own protocol on iroh** — the owner's direction; other iroh-stack
  libraries only where they do not block these principles.
- **Encryption is end-to-end, keys travel apart from bytes.** Transport never
  sees plaintext; permission to pull and permission to read are different things.
- **A Space has an official history.** A holder can verify that what it sees is current and
  can spot an owner-side equivocation without calling the owner.
- **Deny-by-default, fail-closed.** Anything not granted is refused, and an error
  refuses rather than guesses.
- **The owner's authority survives device loss.** A recovery kit made once restores
  authority and content under the same identity, and day-to-day devices can be
  replaced; the master secret itself stays offline and comes out only for a
  ceremony.

---

_The detail layer points here, not the other way round: the read/pull rule set
and today's enforced read gates trace back to the statements above. `README.md`
names the documents that hold them._
