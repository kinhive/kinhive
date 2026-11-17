# Principles — the owner-stated base

Every statement here is the owner's, traced to where she said it. Nothing here was
invented by an analysis; analysis-derived rules live in the detail layer and are
marked `derived — needs owner confirmation` if they ever appear here.

These are product truths, not mechanisms. They name no key, token, crate or wire
format, and they are meant to survive any of those changing.

## Trust and authority

- **The owner is the only source of permission.** "Permissions must NEVER propagate
  peer-to-peer. A grant is a local, owner-authored edge; revocation authority stays
  strictly on the granting side." (brief § 1.2; restated wording approved in R3)
- **Co-ownership between people is not a requirement.** One Space has one owner.
  What looks like sharing power is always delegation the owner can take back —
  except recovery, which is succession, not shared governance. (R6)

## Privacy

- **Privacy first.** "Deny-by-default everywhere; content and metadata always
  behind entitlements; minimal information leakage to unauthorized peers; no open
  discovery of content; fail-closed on errors." (brief § 1.2)
- **The node itself is not advertised.** The goal is to hide the node's very
  existence from port scans and probes. (R2 review)
- **Re-sharing reveals nothing about the origin.** "C must see only B's share and
  nothing about A, unless C knows A through other trust." (R2 review; re-confirmed
  isolated-by-default in R5)
- **A Space's identity does not name its owner.** Whoever holds the Space must not
  be able to learn who owns it. (R8 § 14.1)

## The product

- **Continuous folder sync, shared as Spaces.** Invite-based sharing, read-only
  joins, revocable write edges. (brief § 1.2)
- **One share is one Space.** Her model of the product: pick what kinhive may see,
  then pick a file, folder or drive to share — each share is its own Space. (R8 § 14.2)
- **Access is capability-shaped by preference.** Owner-mintable, attenuable,
  non-forgeable, revocable; a capability held by a peer never becomes that peer's
  authority over others. (brief § 1.3, P1)
- **Helpers stay blind.** Peers that store or re-serve content hold ciphertext
  only: they must not be able to read it, and they must not be able to grant
  anything. (brief § 1.3, P2 and consequence 4)
- **Backup is pull without read.** A peer may fetch content for backup — and mirror
  it onward — without ever receiving what decrypts it. (brief § 1.3, P3)
- **Holding implies the right to re-offer.** Anyone who holds content may serve it;
  whether they actually do is their own switch, not a second permission. (R7)
- **Grants last, the wire refreshes.** To the user a grant can be for any length of
  time, but underneath it must renew at a bounded interval; when the owner's side
  stops answering, the holder lets the grant go and frees its storage. (R3 A16,
  R4 A17)

## Direction

- **kinhive builds its own protocol on iroh.** Other iroh-stack libraries are
  allowed only where they do not block the assumptions above. (this card's brief)

---

*Provenance prefixes used above: "brief" = the owner's analysis brief quoted in R8
§ 1.2–1.3; "Rn" = owner review/Q&A rounds recorded in R8 § 9–§ 14. The detail layer
traces every derived rule back to one of these statements.*
