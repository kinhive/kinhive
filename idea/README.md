# idea/ — the idea layer

The idea layer is the small set of owner-stated, stable, non-technical principles everything else is built on. It says **what must always be true**, never **how it is made true**. If a design choice would force one of these statements to change, the design is wrong — or the statement goes back to the owner.

## The membership test

A statement belongs here only when **all four** hold:

1. **Owner-stated** — traceable to an owner quote or decision in the record, not to analysis inference.
2. **Non-technical** — no mechanism, wire field, key shape or code identifier.
3. **Stable** — still true if the stack, crypto or crate set changed tomorrow.
4. **General** — applies to the product or a whole area, not to one flow.

Anything failing a clause lives in the detail layer. A derived rule can be promoted only with the owner's confirmation and is marked `derived — needs owner confirmation` until then.

## Files

| File          | Contents                                                                                     |
| ------------- | -------------------------------------------------------------------------------------------- |
| `protocol.md` | The structural base: trust, authority, privacy and access that hold against a fork           |
| `app.md`      | The product model, product facts, and the `[client]` promises our software makes             |
| `read.md`     | Read-area ideas: what a member gets, and what must never happen on the read path             |
| `write.md`    | Write-area ideas: who may change a Space, and what must never happen on the write path       |
| `backup.md`   | Backup-area ideas: what a backup peer may hold and re-offer, and the honest limits of copies |

## The detail layer (lives elsewhere, unchanged)

Derived rules, keyed to the ideas they serve:

- `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md` — the protocol decision record: R1–R14, M1a, M2/M3, P-CAP-01…35, the four replica questions of § 14.8.
- `spdd/analysis/GH-539-202611210430-[Analysis]-frozen-space.md` — the frozen kind's record: its proposal rows (FRZ-1, FRZ-2 — not normative until promoted) and the § 14-row references into R8 it rests on.
- `specs/` + `specs/invariants.md` — today's enforced, test-bound gates (`AUTH-*`, `DOC-KEY-*`, `TRUST-*`, …).
- `packages/protocol/WIRE.md` — the wire contract.

## House rules

- Plain language. No cryptography, protocol internals or code identifiers.
- **A bare _Space_ means both kinds, and only both.** An owned Space and a frozen Space behave in opposite ways; a claim that holds for one names that kind in the sentence. A file whose statements cannot hold for both says so at the top — `write.md` does.
- No IDs with bound tests — test-binding is the detail layer's job and `specs/invariants.md` enforces it there.
- The base carries no citations. Provenance runs one way: the detail layer and the analysis inventory trace back to these statements, never the reverse. Anything inferred is marked `derived — needs owner confirmation`.
- Proposal and rationale: `spdd/analysis/GGQPA-XXX-20261118-[Analysis]-invariant-layers-and-idea-base.md`.
