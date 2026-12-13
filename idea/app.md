# App — the product and the promises

This file holds the product model in the owner's terms, the product facts that follow from it, and the promises our software makes on top of the protocol. `[client]` marks a promise about what our software does — behaviour, not a capability the protocol grants or removes. Statements without a class are product facts.

Nothing here cites a source. Provenance runs the other way: the detail layer traces its derived rules back to these statements.

## The model

kinhive syncs folders between devices and people. An owner picks what may be shared at all, then shares it; other peers hold copies, read what they are allowed to, and may help carry bytes further. At the network level every node is a peer; the differences are in what each peer is allowed to hold and do.

One share — a file, a folder or a drive — is one Space today, owned or frozen; whether a Space may grow beyond its first pick is an open door the write round must not forbid. Each Space has its own secret, and an owned Space its own members and its own history: access to one Space says nothing about any other, and publishing the same content again does not connect the two.

- **Owner** — the person an owned Space belongs to. The only source of permission: grants, revocations, writes becoming official. Acts through their own devices.
- **Member (reader)** — a peer the owner granted read access to. Receives what decrypts the content, sees changes as they come, may re-offer the bytes it holds.
- **Provider / pull holder** — a peer that stores or re-serves ciphertext: a backup peer, a mirror, a storage helper. Holds bytes it cannot read and can grant nothing.

One node can be several roles across different Spaces, and a member can choose to act as a provider — that choice is its own switch, not a permission.

A frozen Space keeps no owner role after publication: its holders are equal seeds, and readers and providers work there exactly as they do in an owned Space.

- **A re-publication may inherit the old one's readership, and only when the publisher chooses it.** A frozen Space published as the successor of another can carry the predecessor's readership forward — the people who could already read the old publication read the new one without being invited again. It never happens by itself and is never assumed. **[client]** Our software states the price at the moment that choice is made: the two publications then share their bytes, so whoever holds both can tell they carry the same content — without reading either.

## The product

- **Continuous folder sync, shared as Spaces.** Invite-based sharing, read-only joins, revocable write edges.
- **Co-ownership between people is not designed, and not forbidden.** Today one owned Space has one owner; what looks like sharing power is delegation the owner can take back — except recovery, which is succession, not shared governance.
- **Losing every device does not lose an owned Space.** A recovery kit made once restores the owner's authority and the content, under the same identity; if the kit is gone too, nothing restores it and the Space must begin again.
- **The master secret stays off anything that goes online.** One offline copy by default, custodian pieces when an owned Space is meant to outlive the owner, and it comes out only for a deliberate ceremony.

## Privacy and behaviour

- **Privacy first.** "Deny-by-default everywhere; content and metadata always behind entitlements; minimal information leakage to unauthorized peers; no open discovery of content; fail-closed on errors." The discovery clause bars mandatory or default open discovery — an opt-in the owner adds later is allowed. **[client]** Deny-by-default and fail-closed are promises about our software; what a hostile peer can obtain is bounded by the protocol base.
- **A node that was not invited does not answer.** No handshake, no refusal, no error — an uninvited probe meets silence. **[client]**
- **Existence privacy is tiered, and its residue is named.** The aim is to look like a dead port; traffic analysis, timing, and the metadata of relays and discovery stay observable, and that is accepted. **[client]**
- **Being named is the named peer's choice.** Our software names a peer to anyone else — in an invite, a hint or a listing — only when that peer agreed; what people tell each other outside our software cannot be stopped, and that is accepted. **[client]**
- **Access has no expiry the user can see.** A grant is not a countdown: it lasts as long as the owner's side keeps answering for it. **[client]**
- **A lapsed grant does not delete the copy.** When the owner's side stops answering, the grant ends; the synced bytes stay, and what happens to them is the client's own storage decision — not an automatic consequence of the lapse. **[client]**
- **kinhive is a polite peer.** Our node honours deny entries it has seen, respects other peers' rate limits and quotas, and backs off when the other side refuses. **[client]** — on the wire there is no duty to obey a limit: enforcement is always the serving side's self-defence, never the requester's obligation.

## Direction

- **kinhive builds its own protocol on iroh.** Other iroh-stack libraries are allowed only where they do not block the assumptions the protocol layer states. A direction statement, so it names today's substrate on purpose.
