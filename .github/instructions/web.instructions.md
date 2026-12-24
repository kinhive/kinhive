---
description: "Use when working on Ripple frontend files (.tsrx), Express proxy code, web tests, or UI behavior in packages/web. Covers tracked values, reactive props, server proxy constraints, and frontend test expectations."
name: "Web Guidelines"
applyTo: "packages/web/**"
---

# Web Guidelines

## Ripple Reactivity (v0.6 / TSRX 0.7)

- Files use `.tsrx` extension (not `.ripple`).
- Components are functions with a TSRX statement body: `export function Foo({ a }: Props) @{ ... }`; use `@if` / `@for` for template control flow.
- Component state uses `track`: `const x = track<T>(value)`, then read and write `x.value`. Derived values use `track(() => ...)` and are read through `.value`.
- Component props are plain objects evaluated once. A prop that must follow a change is passed as a `Tracked` or `Derived` handle: type it `Reactive<T>` (`packages/web/src/client/utils/reactive.mts`) and read it with `read(prop)` in markup, effects and handlers. Static call sites and tests can keep passing plain values.
- Pass a live handle to a child (`prop={prop}`) or a derived for an expression (`prop={track(() => expr)}`); do not pass a snapshot when the child must update. Inside keyed `@for` loops, pass per-item props as deriveds (`track(() => item.field)`).
- Hook return values keep getter accessors (`get x() { return x.value; }`). Wrap a hook field in `track(() => hook.x)` when passing it as a reactive child prop, or read the getter directly inside a reactive scope.
- Use React-style camelCase events: `onClick`, `onChange`, `onInput` (not `onclick`).

### Compiler Pitfalls

- **Text on own line is dropped**: A double-quoted text literal on its own line inside a tag is silently dropped. Always inline text with a parent tag or use an expression.
- **Mixed text+expression fails**: `"text"{expr}` syntax is not supported. Use template literals: ``{`text${expr}`}``.
- **Live props need handles**: A child reading a plain prop snapshot never updates; declare the prop `Reactive<T>` and pass a `Tracked`/`Derived` or wrap the expression in `track(...)`.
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

User-facing text must use consumer-friendly language, **not** P2P/library jargon. Backend API names remain unchanged — mapping happens only in the frontend.

All user-facing strings live in the terminology dictionary `packages/web/src/client/i18n/`: `pl.mts` carries the shipped Polish product labels and `en.mts` the English code/fallback values (identical key sets, typed by `keyof typeof en`). Components read labels through `t()`/`tf()` from `i18n/index.mts` and never hardcode a label the dictionary defines. Tab and group labels change only in `packages/web/src/client/navigation.mts`. Every key has a Polish label in `pl.mts`; the English values in `en.mts` are the code/fallback copy.

| Internal / API Term    | Key                                                        | Shipped Label (PL)                                   | Fallback (EN)                               |
| ---------------------- | ---------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------- |
| Share (noun)           | `folder.*`, `list.*`                                       | folder / Folder                                      | settled                                     |
| Ticket                 | `links.*`                                                  | Link / Invite Link                                   | settled                                     |
| Join via Ticket        | `action.addFromLink`, `join.*`                             | Dodaj z linku / Dodaj folder z linku                 | Add from link / Add folder from link        |
| Share a Folder         | `action.shareFolder`, `share.*`                            | Udostępnij folder / Udostępnij                       | Share folder / Share                        |
| Peers                  | `nav.people`, `people.*`                                   | Osoby z dostępem                                     | People with access                          |
| Participant (one peer) | `peers.person`                                             | Urządzenie                                           | Device                                      |
| Revoke (peer)          | `people.revoke`                                            | Odbierz dostęp                                       | Remove access                               |
| Revoke (ticket)        | `links.disable`                                            | Wyłącz link                                          | Turn off link                               |
| Capability: Read/Write | `access.view`, `access.edit`                               | Tylko podgląd / Może edytować                        | View only / Can edit                        |
| Node Health / Node Id  | `device.this`, `device.id`, `device.tech`                  | To urządzenie / ID urządzenia / Szczegóły techniczne | This device / Device ID / Technical details |
| Issued Tickets         | `links.title`                                              | Aktywne zaproszenia                                  | Active invites                              |
| Joined Tickets         | `nav.shared`                                               | Udostępnione mi                                      | Shared with me                              |
| Overview               | `nav.overview`                                             | Przegląd                                             | Overview                                    |
| Mounts                 | `nav.settings`, `storage.*`                                | Lokalizacje                                          | Locations                                   |
| Settings section       | `settings.locations`                                       | Lokalizacje                                          | Locations                                   |
| Overview status line   | `overview.online`, `overview.offline`, `overview.checking` | Online / Brak połączenia / Sprawdzanie…              | Online / Offline / Checking…                |
| Overview status counts | `overview.folders`, `overview.pending`                     | Foldery / Oczekujące                                 | Folders / Pending                           |
| Overview folder list   | `overview.allFolders`                                      | Wszystkie foldery                                    | All folders                                 |

Effective rules (the analysis table in `spdd/analysis/ui-redesign/redesign-proposal.md` is authoritative where it differs from older labels):

- Polish product labels ship (`pl.mts` active); English values live in `en.mts` as the code/fallback dictionary.
- "folder" (not "share") for the thing being shared; "link" (not "ticket") for the sharing mechanism; "people" (not "peers") for connected users/devices — settled.
- Never expose "ticket", "peer", "node", "entitlement" or "mount" in user-facing strings (API identifiers such as `issuedTicketId`, `peerId`, `nodeId`, `/api/mountsList` and code identifiers are not user-facing text).
- Trigger, dialog title and submit of one flow share a dictionary family (`action.*`/`share.*`, `action.addFromLink`/`join.*`) so labels cannot drift apart.
- Invite meta derives from API constraints and shows only the status words Active / Used / Turned off (`links.status.*`); a single-use link never shows a use count.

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
