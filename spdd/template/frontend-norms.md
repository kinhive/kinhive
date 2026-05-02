# Frontend Norms (Ripple / TSRX / Express)

## Coding Standards

- File extensions: `.tsrx` for components, `.mts` for TypeScript, `.css` for styles
- Formatting: Prettier (tabs, double quotes) — `pnpm exec prettier --write`
- Linting: ESLint with typescript-eslint + @tsrx/eslint-plugin
- Strings: double quotes (not single)
- Indentation: tabs (not spaces)

## Reactivity Conventions

- State: `let &[x] = track<T>(value)` — lazy destructuring, read/write `x` directly
- Props: `export component Foo(&{ a, b }: { a: T; b: U })` — lazy destructuring
- Hooks: return tracked objects with getter accessors, consumer uses `const &{ x } = useHook()`
- Events: React-style camelCase — `onClick`, `onChange`, `onInput`
- Text: double-quoted string literals — `"Hello"` (not `{'Hello'}`)

## Compiler Pitfalls (MUST respect)

- Text on own line is dropped — always inline with parent tag or use expression
- Mixed text+expression fails — use template literals: `` {`text${expr}`} ``
- Vite plugin: `import { ripple } from "@ripple-ts/vite-plugin"` (named, NOT default)
- Import extensions: `.tsrx` files use `.mts` extension in import paths

## Architecture

- Proxy: `src/server.mts` forwards /api requests to backend
- Port isolation: dev=3000/46815, test=3001/46816 — NEVER mix

## UI Terminology

- Share → Shared Folder / Folder (tab: "Folders")
- Ticket → Link / Invite Link (tab: "Links")
- Peers → People (tab: "People")
- Node Health → Device Status
