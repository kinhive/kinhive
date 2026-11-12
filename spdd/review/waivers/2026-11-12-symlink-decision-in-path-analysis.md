## 2026-11-12 — docs(spdd): settle the symlink open question in the cross-OS path analysis

- Scope: spdd/analysis/GGQPA-XXX-202610250035-[Analysis]-cross-os-path-policy.md
- Why lightweight: Documentation-only amendment recording an owner decision. Open question 1 of the analysis ("follow symlinks that point inside the root, or refuse them all") is answered: refuse them all, and the answer now carries its reasoning. The threat-matrix row that still framed the item as an open product decision is updated to match. No code, spec statement, API contract or test changes.
- Risk check: The analysis is a design record, not an enforced contract; the behaviour it now describes is already what DOC-KEY-006 and `sync::safe_root` implement, so the document moves toward the code rather than away from it. No normative rule id was added, renamed or renumbered, so no bound test citation moves.
- Follow-up: none. Replicating a symlink as its own wire entry — the alternative the decision names — is a separate story if it is ever wanted, and is explicitly out of scope for Story 71.
