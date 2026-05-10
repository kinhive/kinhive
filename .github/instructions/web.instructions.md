---
description: "Use when working on Ripple frontend files (.tsrx), Express proxy code, web tests, or UI behavior in packages/web. Covers &[] reactive destructuring, server proxy constraints, and frontend test expectations."
name: "Web Guidelines"
applyTo: "packages/web/**"
---

# Web Guidelines

## Ripple Reactivity (v0.3.42 / TSRX)

- Files use `.tsrx` extension (not `.ripple`).
- Component state uses lazy destructuring: `let &[x] = track<T>(value)`, then read/write `x` directly.
- Component props use lazy destructuring: `export component Foo(&{ a, b }: { a: T; b: U })`.
- Hook return values use lazy destructuring at call site: `const &{ x, y } = useHook()`.
- Hooks themselves return plain tracked objects (no `.value` at call site).
- Use React-style camelCase events: `onClick`, `onChange`, `onInput` (not `onclick`).

### Compiler Pitfalls

- **Text on own line is dropped**: A double-quoted text literal on its own line inside a tag is silently dropped. Always inline text with a parent tag or use an expression.
- **Mixed text+expression fails**: `"text"{expr}` syntax is not supported. Use template literals: ``{`text${expr}`}``.
- **Hooks must return getters**: For `&{}` destructuring consumers to work, hooks must return objects with getter accessors (`get x() { return x.value; }`), not plain values.
- **Vite plugin import**: Use `import { ripple } from "@ripple-ts/vite-plugin"` (named export, NOT default).
- **Import extensions**: `.tsrx` files importing from TypeScript use `.mts` extension in the import path.
- Text children use double-quoted strings: `"Hello"` (not `{'Hello'}`).

## Web Server and Proxy

- Keep proxy behavior in packages/web/src/server.mts focused on forwarding /api requests to backend.
- Respect environment-driven ports and avoid hardcoded dev/test values in source.

## Testing and E2E Interaction

- Keep frontend test updates aligned with behavior changes in UI and proxy paths.
- Preserve E2E assumptions: test orchestration is in test_search_ui.spec.ts, not Playwright webServer config.
- Avoid introducing changes that mix dev and test ports.

## Style and Tooling

- All TypeScript source files in `packages/web/src/` use `.mts` extension (not `.ts`), except generated `.d.ts` declarations.
- Prettier handles formatting for all frontend files (`.mts`, `.tsrx`, `.css`, `.json`).
- ESLint handles linting for `.mts` and `.tsrx` files (`typescript-eslint` + `@tsrx/eslint-plugin`).
- `lefthook` runs `prettier --write` + `eslint --fix` on commit via `stage_fixed: true`.

## UI Terminology

User-facing text must use consumer-friendly language, **not** P2P/library jargon.
Backend API names remain unchanged — mapping happens only in the frontend.

| Internal / API Term    | User-Facing Label      | Context                       |
| ---------------------- | ---------------------- | ----------------------------- |
| Share (noun)           | Shared Folder / Folder | Tab: "Folders"                |
| Ticket                 | Link / Invite Link     | Tab: "Links"                  |
| Generate Read Ticket   | Get view-only link     | ShareDetails action           |
| Generate Write Ticket  | Get edit link          | ShareDetails action           |
| Join via Ticket        | Add Shared Folder      | Header button / modal title   |
| Peers                  | People                 | Tab: "People"                 |
| Node Health            | Device Status          | OverviewTab heading           |
| Node Id                | Device ID              | OverviewTab label             |
| Issued Tickets         | Active Links           | TicketsTab section            |
| Joined Tickets         | Shared with me         | TicketsTab section            |
| Overview               | Status                 | Tab: "Status"                 |
| Mounts                 | Storage                | Tab: "Storage"                |
| Revoke (peer)          | Remove access          | PeersTab button               |
| Revoke (ticket)        | Disable                | TicketsTab button             |
| Capability: Read/Write | Access: View/Edit      | ShareDetails, IssueTicketForm |

When adding new UI text, follow these conventions:

- Prefer verbs users understand: "Create", "Add", "Remove", "Disable" over "Issue", "Revoke", "Join".
- Never expose "ticket", "peer", "node", "entitlement", or "mount" in user-facing strings.
- Use "folder" (not "share") when referring to the thing being shared.
- Use "link" (not "ticket") when referring to the sharing mechanism.
- Use "people" (not "peers") when referring to connected users/devices.

## Semantic HTML and Accessibility

- Prefer semantic elements over generic containers when structure has meaning:
  - Use `header`, `main`, `section`, `nav`, `aside`, `footer` for page regions.
  - Use `form`, `fieldset`, and `legend` for grouped form controls.
  - Use `ul`/`ol` + `li` for lists of items (tickets, events, shares), not repeated generic blocks.
  - Use `article` for independently meaningful feed/list entries when appropriate.
- Use `button` for actions and `a` for navigation; do not emulate clicks with non-interactive tags.
- Keep heading hierarchy meaningful (`h1` to `h6`) and avoid skipping levels without reason.
- Associate labels with controls (`label` + input/textarea/select), and keep accessible names explicit.
- For modal/dialog UIs:
  - Use semantic dialog patterns (`dialog` where supported) or `role="dialog"` + `aria-modal="true"`.
  - Ensure focus is moved into the dialog on open and restored to trigger on close.
  - Provide Escape-to-close behavior unless there is a strong reason not to.
- Treat semantics as a first-class requirement in reviews; avoid "div for everything" unless there is no semantic alternative.

## References

- Root guidelines: .github/copilot-instructions.md
- Canonical formatting/linting policy: .github/instructions/agent-formatting.md
- Quick start and commands: README.md
- Project structure and conventions: docs/05-project-structure-and-guidelines.md
- OpenAPI discovery workflow: docs/06-openapi-frontend-discovery.md
