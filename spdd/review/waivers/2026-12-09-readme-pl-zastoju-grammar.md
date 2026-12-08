## 2026-12-09 — docs(readme): Polish genitive in the BLOB_RECLAIM_STALL_INTERVALS row

- Scope: `README.pl.md` — one word in the environment table (owner review on #627, `README.pl.md:239`).
- Why lightweight: docs-only grammar fix; "zastoja" is not a word, the genitive of "zastój" is "zastoju". No code, spec, generated file or runtime path touched.
- Risk check: none — the word is the same length, so the table padding is unchanged; `pnpm format:check` still covers the file.
- Follow-up: none.
