# Kinhive web UI — mobile/UX redesign & terminology proposal

Evidence: live app https://host-a-30123.dyn.example/ inspected with headless Chromium at 1280×900 and 390×844
(screenshots in `shots/`). Mock: `redesign-mock.html` (`shots/mock-390.png`, `mock-390-drawer.png`, `mock-1280.png`).

> Stack note: the client is **Ripple/TSRX + Tailwind v4** (`packages/web/src/client/App.tsrx`, `tailwind.css`), not Preact.
> Recommendations below are written for that stack.

## Verdict: ITERATE (do not rebuild)

Functionality, data flow and the design-token layer (`--color-*` in `tailwind.css`) are sound. Problems are
layout (no mobile breakpoint strategy below `xl`), interaction a11y (modals), and copy. All fixable inside
`App.tsrx` + `tailwind.css` + ~5 components, no backend contract changes.

## Measured findings (390px unless noted)

| #   | Sev  | Finding                                                                                                                                          | Evidence                                                                                      |
| --- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| 1   | High | Horizontal overflow: `scrollWidth` 404 (header) / 512 (Folders tab) > 390                                                                        | Join button at x=307 w=98; share ID `<code>` doesn't wrap                                     |
| 2   | High | Nav = 6 stacked 332×42 buttons in a card; first content at **y=507** (60% of viewport)                                                           | `aside.panel` h=330                                                                           |
| 3   | High | Header 145px tall: H1 "Filesharing Control Plane" wraps to 3 lines (h=96); buttons wrap "Share / a / Folder" → 86×83 and 98×81                   | `.action-*` have no `white-space:nowrap`, header `flex justify-between` without wrap strategy |
| 4   | High | Theme toggle squashed to **18×32** (flex-shrink)                                                                                                 | `.theme-toggle` w=2rem, no `flex-shrink:0`                                                    |
| 5   | Med  | Modals: no `role="dialog"`/`aria-modal`, Escape does nothing, overlay blocks the page                                                            | Playwright: overlay intercepts clicks; Esc no-op                                              |
| 6   | Med  | Inconsistent sizes: `.action-*` 39–41px, `.action-danger` ~35px, quick-select chips 30px, nav 42px, toggle 32px                                  | DOM measurements                                                                              |
| 7   | Med  | Dev copy shown to users: "Link Details (preview stage) — Backend link-introspection endpoint is planned…"                                        | Join modal                                                                                    |
| 8   | Med  | Quick-select offers files (`hostname`, `hosts`, `resolv.conf`) as folder destinations; Storage lists `/etc/*` bind mounts with `/dev/mapper/...` | Share/Join modals, Storage tab                                                                |
| 9   | Med  | Label drift: "Share a Folder" opens "New Shared Folder"; "Join Shared Folder" opens "Add Shared Folder" with submit "Add Folder"                 | modals                                                                                        |
| 10  | Low  | Desktop: Activity column (320px) and nav panel (728px tall) mostly empty; 3 equal-weight columns flatten hierarchy                               | 1280 screenshot                                                                               |
| 11  | Low  | Contradictory link meta: "single-use · Uses: 5"                                                                                                  | Links tab                                                                                     |
| 12  | Low  | Nav lacks `<nav>` landmark and `aria-current`                                                                                                    | App.tsrx                                                                                      |

## Redesign

### Layout model

```mermaid
flowchart LR
  subgraph Mobile["< 1024px"]
    H1[Sticky header 56px: ☰ · Kinhive · theme] --> C1[Single column content, 16px gutter]
    C1 --> F[FAB '+ Dodaj' → action sheet]
    H1 -. tap ☰ .-> D[Left drawer 84vw max 300px + scrim]
  end
  subgraph Desktop["≥ 1024px"]
    H2[Header 56px: Kinhive · theme · Dodaj z linku · Udostępnij folder] --> G[Grid 240px nav | content | 300px activity]
  end
```

- **< 1024px**: header = burger (44×44) + brand + theme (44×44). Nav moves into an off-canvas drawer.
  Primary actions move into a bottom-right FAB "+ Dodaj" that opens a 2-item sheet
  ("Udostępnij folder", "Dodaj z linku"). Activity becomes a card at the end of Przegląd (Overview) only.
- **≥ 1024px**: persistent left nav (no card chrome, sticky), content capped at ~960px, Activity right rail
  only at ≥1280px. Header carries both actions (primary = "Udostępnij folder").
- Drop the subtitle "Filesharing Control Plane" — brand only.

### Sizing & rhythm tokens (add to `:root` in `tailwind.css`)

```css
:root {
	--space-1: 4px;
	--space-2: 8px;
	--space-3: 12px;
	--space-4: 16px;
	--space-5: 24px;
	--space-6: 32px;
	--gutter: var(--space-4);
	--tap: 44px;
	--header-h: 56px;
	--radius-control: 10px;
	--radius-card: 12px;
}
@media (min-width: 768px) {
	:root {
		--gutter: var(--space-5);
	}
}
```

Rules: one horizontal gutter (`--gutter`) for header, main, cards; card padding = `--space-4`; vertical gap
between cards = `--space-4`; between groups = `--space-5`. Replace ad-hoc `p-3/p-4/p-5 md:p-6/md:p-8`.

### Buttons (replace `.action-primary/secondary/danger`, keep names as aliases during migration)

```css
@layer components {
	.btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: var(--space-2);
		min-height: var(--tap);
		min-width: var(--tap);
		padding: 0 var(--space-4);
		border-radius: var(--radius-control);
		border: 1px solid transparent;
		font-size: 0.9375rem;
		font-weight: 600;
		line-height: 1;
		white-space: nowrap;
		flex-shrink: 0;
	}
	.btn-primary {
		color: #fff;
		background: linear-gradient(
			125deg,
			var(--color-accent),
			var(--color-accent-dark)
		);
	}
	.btn-secondary {
		background: var(--color-secondary-bg);
		border-color: var(--color-secondary-border);
		color: var(--color-text-primary);
	}
	.btn-danger {
		background: var(--color-danger-bg);
		border-color: var(--color-danger-border);
		color: var(--color-danger);
	}
	.btn-ghost {
		background: transparent;
		color: var(--color-text-secondary);
	}
	.btn-icon {
		padding: 0;
		width: var(--tap);
	}
	.btn:disabled {
		opacity: 0.55;
		cursor: not-allowed;
	}
	.btn:focus-visible {
		outline: 3px solid var(--color-accent-focus);
		outline-offset: 2px;
	}
	.chip {
		min-height: 36px;
		padding: 0 var(--space-3);
	}
	@media (pointer: coarse) {
		.chip {
			min-height: var(--tap);
		}
	}
}
```

Migration: Tailwind v4 can't `@apply` custom component classes, so alias by selector list
(`.btn, .action-primary, .action-secondary, .action-danger { … }`, `.btn-primary, .action-primary { … }`) until call sites are renamed.

- `ThemeToggle`: use `.btn btn-ghost btn-icon` (fixes 18px squash; `flex-shrink:0`).
- Danger stays the same height as other buttons (44px) — differentiate by color, not size.
- In cards on mobile: actions in a 2-col grid (`grid grid-cols-2 gap-2`), full-width; on desktop `inline-flex` right-aligned.
- Modal footer on mobile: stacked, primary last/bottom (`flex-col-reverse sm:flex-row sm:justify-end`).

### Overflow fixes

- Every grid/flex child holding text: `min-w-0`. Grid column: `minmax(0,1fr)` (already `1fr` → use `minmax`).
- IDs/paths: `.mono-truncate { display:block; max-width:100%; overflow:hidden; text-overflow:ellipsis; white-space:nowrap }`
  plus a copy button; paths: `overflow-wrap:anywhere`.
- `body { overflow-x: clip }` only as a last-resort guard, not as the fix.

### Navigation component (`components/AppNav.tsrx`, new)

- Single source of nav items: `const NAV: { id: WorkspaceTab; label: string; group?: string }[]` in `navigation.mts`;
  reused by `App.tsrx` and `CommandPalette.tsrx` (today both hardcode the list).
- Markup: `<nav aria-label="Główna nawigacja"><ul><li><button aria-current={active ? "page" : undefined}>`.
- Mobile: header `<button aria-label="Menu" aria-expanded aria-controls="app-nav">`; drawer = `<nav id="app-nav" data-open>`
  with scrim; on open focus the current item, on close return focus to burger; Escape + scrim click close;
  selecting an item closes the drawer; `inert` on `<main>` while open.
- Desktop (`lg:`): same `<nav>` rendered statically (`lg:sticky lg:top-[calc(var(--header-h)+24px)]`), no card background,
  items 40px (pointer devices), groups "Foldery" / "Dostęp", "Ustawienia" pinned to bottom, count badges.
- Later: reflect tab in URL hash (`#/folders`) so back button and deep links work.

### Modals (`components/Modal.tsrx`, new shared wrapper)

Use native `<dialog>` + `showModal()` (gives focus trap, Escape, `::backdrop`, top-layer). Props: `title`, `isOpen`, `onClose`, `busy`.
Set `aria-labelledby` to the title id. On < 640px render as bottom sheet: `dialog { margin: auto 0 0; width: 100%; max-height: 92dvh; border-radius: 16px 16px 0 0 }`.
Remove the eyebrow labels ("Create", "Add Folder") — title alone. Drop the redundant top "Close" text button for a 44px ✕ icon button.

### Information hierarchy

1. Przegląd (Overview): status line first ("Online · 1 folder · 0 oczekujących"), then "Moje foldery" list (top 3), then
   "To urządzenie" with technical details (Device ID, relay, addresses, watchers) collapsed in `<details>`.
2. Folder card: name + access badge → path → actions. Hide the 64-char share ID behind "Szczegóły" (or truncate + copy).
3. Zaproszenia (Links): group by folder; show status as a pill ("Aktywny", "Wykorzystany", "Wyłączony"); fix "single-use · Uses: 5".
4. Ustawienia: move Storage here as "Lokalizacje na dysku", filter to directories, hide device paths (`/dev/mapper/...`) behind details.
5. Remove developer copy from production UI (Join modal preview note).

## Terminology dictionary (PL product · EN code/fallback)

Keep `WorkspaceTab` ids and API names unchanged; put labels in `src/client/i18n/pl.mts` / `en.mts` (`as const` objects,
typed by `keyof typeof en`) and update `.github/instructions/web.instructions.md` → "UI Terminology".

| Area     | Current                                         | Proposed PL                     | Proposed EN                | Code key                      | Rationale                                                  |
| -------- | ----------------------------------------------- | ------------------------------- | -------------------------- | ----------------------------- | ---------------------------------------------------------- |
| App      | Kinhive / Filesharing Control Plane          | Kinhive                      | Kinhive                 | `app.title`                   | "Control plane" is infra jargon                            |
| Tab      | Status                                          | Przegląd                        | Overview                   | `nav.overview`                | Page shows a summary, not just status                      |
| Tab      | Folders                                         | Moje foldery                    | My folders                 | `nav.folders`                 | Contrasts with "Shared with me"                            |
| Tab      | Shared with me                                  | Udostępnione mi                 | Shared with me             | `nav.shared`                  | Keep — Drive/Dropbox convention                            |
| Tab      | Links                                           | Zaproszenia                     | Invites                    | `nav.links`                   | Users send invites; "link" is the medium                   |
| Tab      | People                                          | Osoby z dostępem                | People with access         | `nav.people`                  | Says _why_ they're listed                                  |
| Tab      | Storage                                         | Ustawienia → Lokalizacje        | Settings → Locations       | `nav.settings`                | Rare, admin-ish; not a primary job                         |
| Group    | Workspace                                       | Foldery / Dostęp                | Folders / Access           | `nav.group.*`                 | Groups by job                                              |
| Action   | Share a Folder                                  | Udostępnij folder               | Share folder               | `action.shareFolder`          | Same verb on button, title, submit                         |
| Modal    | New Shared Folder / Create                      | Udostępnij folder / Udostępnij  | Share folder / Share       | `share.title`, `share.submit` | One label per action end-to-end                            |
| Action   | Join Shared Folder                              | Dodaj z linku                   | Add from link              | `action.addFromLink`          | Says what the user has (a link)                            |
| Modal    | Add Shared Folder / Add Folder                  | Dodaj folder z linku / Dodaj    | Add folder from link / Add | `join.title`, `join.submit`   | Consistent with trigger                                    |
| Field    | Folder Name                                     | Nazwa                           | Name                       | `field.name`                  | Context already says "folder"                              |
| Field    | Local Folder (required) / Destination directory | Folder na tym urządzeniu        | Folder on this device      | `field.localPath`             | Same concept, one name; required via `aria-required` + `*` |
| Field    | Invite Link                                     | Link zaproszenia                | Invite link                | `field.inviteLink`            |                                                            |
| Field    | Quick Select Storage                            | Sugerowane lokalizacje          | Suggested locations        | `field.suggested`             |                                                            |
| Button   | Browse                                          | Wybierz…                        | Choose…                    | `action.choose`               |                                                            |
| Card     | Share / Details                                 | Zaproś / Szczegóły              | Invite / Details           | `folder.invite`               | "Share" on an already-shared folder is ambiguous           |
| Badge    | EDIT / VIEW                                     | Może edytować / Tylko podgląd   | Can edit / View only       | `access.edit/view`            | Sentence-case, no all-caps                                 |
| Links    | Active Links                                    | Aktywne zaproszenia             | Active invites             | `links.title`                 |                                                            |
| Links    | Disable                                         | Wyłącz link                     | Turn off link              | `links.disable`               | Object in label                                            |
| People   | Remove access                                   | Odbierz dostęp                  | Remove access              | `people.revoke`               |                                                            |
| Overview | Device Status / Device ID                       | To urządzenie / ID urządzenia   | This device / Device ID    | `device.*`                    |                                                            |
| Overview | Relay / Known addresses / Active watchers       | Szczegóły techniczne (zwinięte) | Technical details          | `device.tech`                 | Hide jargon by default                                     |
| Activity | No lifecycle events yet.                        | Nic się jeszcze nie wydarzyło.  | No activity yet.           | `activity.empty`              | "lifecycle" is jargon                                      |
| Theme    | Switch to dark mode                             | Przełącz na tryb ciemny         | Switch to dark mode        | `theme.toDark`                |                                                            |

## Tests delivered

`packages/web/e2e/ui-smoke.spec.mts` + `packages/web/playwright.config.mts`, run with `pnpm test:e2e:ui-smoke`
(env: `UI_BASE_URL`, `UI_BASIC_AUTH_USER`, `UI_BASIC_AUTH_PASS`, `PLAYWRIGHT_BROWSERS_PATH`). Projects: desktop 1280, mobile 390.
"Known UX defects" tests are `test.fail` — they turn red once the redesign fixes them, signalling to drop the marker.
Labels live in constants at the top of the spec so the terminology change is a one-place edit.

## Rollout (PR-sized)

1. Tokens + `.btn` + overflow fixes (findings 1, 3, 4, 6) — CSS-only, low risk.
2. `Modal.tsrx` on native `<dialog>` (5).
3. `AppNav` drawer + `navigation.mts` shared with CommandPalette (2, 12).
4. i18n dictionary + copy cleanup (7, 9, 11) — update `web.instructions.md` terminology table.
5. Hierarchy: Overview restructure, Storage → Settings, filter mount suggestions (8, 10).

Rejected: bottom tab bar (6 destinations > 5-tab limit and needs 2 actions too); component library swap (Ripple
ecosystem is thin, tokens already exist); full rewrite (backend contract and logic are fine).
