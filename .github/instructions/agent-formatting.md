---
description: "Use when editing files that require formatting/linting policy enforcement (TypeScript, JavaScript, CSS, TSRX, Rust, and Markdown)."
name: "Agent Formatting and Linting"
applyTo: "**/*.{ts,tsx,mts,js,jsx,css,tsrx,rs,md}"
---

# Agent Formatting & Linting Instructions

This file defines formatting and linting standards that the AI agent should follow when editing files in this repository.

## Quick Reference for Agent

### When Editing TypeScript/JavaScript Files

1. **After ANY edit to `.ts`, `.tsx`, `.mts`, or `.css` files**:
   - Ensure **tabs** for indentation (not spaces)
   - Ensure **double quotes** for strings (not single quotes)
   - Organize imports: standard library → packages → relative imports
   - Remove unused variables and imports

2. **Auto-fix linting issues**:

   ```bash
   pnpm exec prettier --write packages/web/src/
   pnpm exec eslint --fix packages/web/src/
   ```

3. **Common patterns to follow**:

   ```typescript
   // ✅ Correct: double quotes, organized imports
   import { track } from "ripple";
   import { trpcClient } from "../api.ts";

   export const message = "Hello, world!";

   // ❌ Incorrect: single quotes, spaces
   import { trpcClient } from "../api.ts";
   import { track } from "ripple";

   export const message = "Hello, world!";
   ```

### When Editing Rust Files

1. **After ANY edit to `.rs` files**:

   ```bash
   cargo fmt --manifest-path packages/backend/Cargo.toml --all
   cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings
   ```

2. **No clippy warnings**: All warnings must be fixed or explicitly allowed with `#[allow(...)]` + comment

3. **Common patterns to follow**:

   ```rust
   // ✅ Correct: ? operator, proper error handling
   pub async fn handle_request(id: String) -> anyhow::Result<()> {
       let doc = state.docs.open(id).await?;
       Ok(())
   }

   // ❌ Incorrect: unwrap in production, panics
   pub async fn handle_request(id: String) {
       let doc = state.docs.open(id).await.unwrap();
   }
   ```

### When Editing Ripple Components (.tsrx files)

1. **Prettier formatting** — Use `pnpm exec prettier --write 'packages/web/src/**/*.tsrx'`
2. **ESLint** — Use `@tsrx/eslint-plugin` + `@tsrx/eslint-parser`
3. **Tracked state and props (Ripple 0.6 / TSRX 0.7)**:

   ```tsrx
   // ✅ Correct — component state
   const count = track(0);
   count.value = count.value + 1;

   // ✅ Correct — component props; live values arrive as Reactive<T>
   export function Foo({ name, onClick }: { name: Reactive<string>; onClick: () => void }) @{
     <button onClick={onClick}>{read(name)}</button>
   }

   // ✅ Correct — hook getter read inside a reactive scope
   const shares = track(() => useShares().shares);

   // ❌ Incorrect — lazy destructuring was removed in Ripple 0.6
   let &[count] = track(0);
   ```

## Files Requiring Formatting

| Pattern                        | Tool               | Auto-Fix                            | Check                         |
| ------------------------------ | ------------------ | ----------------------------------- | ----------------------------- |
| `**/*.ts`                      | Prettier + ESLint  | `prettier --write` + `eslint --fix` | `prettier --check` + `eslint` |
| `**/*.tsx`                     | Prettier + ESLint  | `prettier --write` + `eslint --fix` | `prettier --check` + `eslint` |
| `**/*.mts`                     | Prettier + ESLint  | `prettier --write` + `eslint --fix` | `prettier --check` + `eslint` |
| `**/*.css`                     | Prettier           | `prettier --write`                  | `prettier --check`            |
| `**/*.ripple`                  | N/A                | N/A                                 | N/A (migrated to .tsrx)       |
| `**/*.tsrx`                    | Prettier           | `prettier --write`                  | `prettier --check`            |
| `**/*.md`                      | Prettier           | `prettier --write`                  | `prettier --check`            |
| `packages/backend/src/**/*.rs` | cargo fmt + clippy | `cargo fmt`                         | `cargo clippy --`             |

## Post-Session Verification

After completing file edits, the agent should verify formatting:

### For quick verification:

```bash
# Check frontend formatting (no changes)
pnpm exec prettier --check packages/web/src/
pnpm exec eslint packages/web/src/

# Check backend formatting
cargo fmt --manifest-path packages/backend/Cargo.toml --all -- --check
cargo clippy --manifest-path packages/backend/Cargo.toml -- -D warnings
```

### For automatic fixing:

```bash
# Auto-fix frontend
pnpm exec prettier --write packages/web/src/
pnpm exec eslint --fix packages/web/src/

# Auto-fix backend
cargo fmt --manifest-path packages/backend/Cargo.toml --all
```

## Critical Rules

🚫 **MUST NOT**:

- Use single quotes in TypeScript/JavaScript (unless in comments or strings)
- Mix tabs and spaces for indentation
- Leave unused imports or variables
- Use `unwrap()` in Rust production code without explicit justification
- Ignore clippy warnings
- Leave `.tsrx` files with inconsistent formatting

✅ **MUST DO**:

- Run formatters after every file edit
- Fix all linting warnings before committing
- Organize imports properly
- Add explanatory comments for `#[allow(...)]` attributes
- Verify no compilation errors after changes

## See Also

- `.github/copilot-instructions.md` - Main project guidelines
- `.github/instructions/web.instructions.md` - Web-specific rules and boundaries
- `.github/instructions/backend.instructions.md` - Backend-specific rules and boundaries
- `lefthook.yml` - Automatic pre-commit formatting/linting hook configuration

This file is the canonical formatting and linting policy.

---

**Last Updated**: April 5, 2026
