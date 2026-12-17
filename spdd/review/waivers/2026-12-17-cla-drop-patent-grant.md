## 2026-12-17 — docs: drop the patent grant from the CLA

- Scope: `CLA.md`
- Why lightweight: wording-only change to the unmerged CLA; no product code, spec or API touched.
- Risk check: section 3 (patent license) removed and remaining sections renumbered 3-6; plain-language summary no longer mentions patents; `grep -i patent CLA.md` returns nothing.
- Follow-up: update the PR description to match; mention in `CLA.md` history if patent terms are ever reconsidered.
