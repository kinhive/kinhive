# Read area — ideas

The read path is everything about getting shared content onto another device:
joining, pulling, decrypting, staying fresh. This file says what must always be
true there. How it is done lives in the detail layer.

## What the app is

kinhive syncs folders between devices and people. An owner picks what may be
shared at all, then shares it; other peers hold copies, read what they are allowed
to, and may help carry bytes further. At the network level every node is a peer;
the differences are in what each peer is allowed to hold and do.

## What a Space is

One share — a file, a folder or a drive — is one Space. A Space has its own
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
- **A Space has an official history** — owner-signed states ("heads") that let a
  holder verify freshness and spot equivocation without calling the owner.
- **Deny-by-default, fail-closed.** Anything not granted is refused, and an error
  refuses rather than guesses.
- **The owner's authority survives device loss** — a kept-offline root plus a
  recovery kit; day-to-day devices can be replaced.

## Pointers to the detail layer

- Read/pull rule set (R1–R14, M1a, M2/M3): R8 § 14.6 in
  `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`.
- Today's enforced read gates: `specs/authorization.md`, indexed in
  `specs/invariants.md`.
