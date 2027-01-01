## 2027-01-01 — fix(deps): adapt blob_auth SmallVec to smallvec 2.0 (Dependabot #122)

- Scope: `packages/backend/src/protocol/blob_auth.rs` (the `ShardMap` type alias `SmallVec<[ShareId; 1]>` → `SmallVec<ShareId, 1>` and its module-doc line) and `packages/backend/tests/memory_budget.rs` (one doc comment); the `smallvec` `1.16.7` → `2.0.0` bump itself is Dependabot PR #122 (`packages/backend/Cargo.toml`, `Cargo.lock`).
- Why lightweight: API adaptation to a Dependabot dependency bump — smallvec 2.0 changed the generic signature to `SmallVec<Item, const INLINE: usize, Heap = Allocator = Global>`, so the 1.x `[ShareId; 1]` array type argument fails to compile (rustc E0107). No business logic, wire format or behaviour change.
- Risk check: the inline capacity stays one `ShareId` (the common single-share case still allocates nothing); `cargo fmt --all --check`, `cargo clippy --workspace -- -D warnings`, `cargo clippy --workspace --tests -- -D warnings`, `cargo nextest run --workspace --lib` (424 passed) and the `memory_budget_blob_share_index` tests were run on the branch.
- Follow-up: none.
