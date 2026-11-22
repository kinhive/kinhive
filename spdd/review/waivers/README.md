# Lightweight waiver entries

One file per lightweight commit — never a shared log. A new entry is a new file, so two parallel branches cannot conflict on it.

<!-- prettier-ignore -->
Name: `YYYY-MM-DD-<kebab-title>.md` (the date is the entry date, not a deadline).
Content: copy `spdd/template/lightweight-waiver-entry.md` — the H2 heading, then
Scope / Why lightweight / Risk check / Follow-up.

`bash scripts/spdd-archive.sh waivers` moves entries older than `SPDD_ARCHIVE_AFTER_DAYS` into `spdd/archive/lightweight-waiver-YYYY-MM.md` (concatenated verbatim, month by month).
