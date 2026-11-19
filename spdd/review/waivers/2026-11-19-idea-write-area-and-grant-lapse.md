# Lightweight Waiver Entry

## 2026-11-19 — docs(idea): write-area invariants and the grant-lapse correction

- Scope: `idea/write.md` (new), `idea/README.md`, `spdd/analysis/GGQPA-XXX-20261118-[Analysis]-invariant-layers-and-idea-base.md`, `spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md`. No code, no `specs/` contract changes, no new normative IDs.
- Why lightweight: docs only. Delivers roadmap step (b) of the idea layer — the write-area idea file, drafted for owner review — and pays the debt the same analysis recorded against it: R8 § 6.5.14 / P-CAP-15 still described a lapsed grant as deleting what the holder mirrored, while owner review #527 decided a lapse ends the permission but leaves the synced copy, freeing that storage being the holder's own decision. Every passage repeating the old consequence is aligned the same way; the § 10.16 and § 11.2 records keep their verbatim text with the correction marked beside them.
- Risk check: prose-only edits. The idea file carries no citations, and every statement either traces to an O-id in the #527 analysis § 2.1 or is marked `derived — needs owner confirmation` inline; nothing derived is promoted. `pnpm check:spec-links` unaffected — no `specs/` change and no new `§` reference: `idea/` is outside the gate's scanned roots and `spdd/` findings are advisory-only. `prettier` verified by inspection (the README table was re-padded to the new column width).
- Follow-up: owner review promotes or adjusts the derived statements (the § 6 Q2 answer of the #527 analysis).
