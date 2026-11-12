## 2026-11-12 — test(backend): cover the empty-file put on the re-share write path

- Scope: packages/backend/tests/reshare_write_forward.rs
- Why lightweight: Test-only addition closing the one gap the #413 review left open. `stage_content` returns `Ok(0)` for a `Complete { size: 0 }` blob and `BlobSource::new(..., 0)` feeds `write_atomic_from_chunks` zero bytes, which asserts `written == expected_len` as `0 == 0` — so the behaviour was believed correct but no test put an empty file through the re-share path. The new test proves it: a zero-byte `put` over an existing non-empty file truncates it to zero bytes on the receiver. No production code changes.
- Risk check: The test exercises the existing path end to end through two live peers; it asserts the receiver's file length reaches 0 within a bounded wait and fails loudly otherwise. It passed against the unchanged branch head, so it documents current behaviour rather than demanding new behaviour.
- Follow-up: none.
