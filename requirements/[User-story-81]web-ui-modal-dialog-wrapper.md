# User Story 81: Accessible shared modal wrapper on native dialog

## Status

State: Done
Readiness: PR #66 merged 2026-10-28. Evidence (2026-10-28, re-run 2026-10-29 against the merged bundle at master 7067770): `Modal.tsrx` unit tests (showModal on open, `aria-labelledby`, Escape/close-button close, busy guard, focus into the dialog and back to the trigger) and the `ui-smoke` e2e suite with the finding 5 `test.fail` markers removed — dialog role and name, Escape close with focus return, Tab containment, 390px bottom sheet no taller than 92dvh with the primary action bottom-most and no horizontal overflow, and an icon-only 44x44 close control (23 passed desktop / 22 passed mobile per project run, project skips only).

Progress: Implemented in `components/Modal.tsrx` (native `<dialog>` opened with
`showModal()`); the Share, Join, folder-details, remove-confirmation and command-palette
overlays render through it and no bespoke overlay markup remains. Verified by the
`Modal.tsrx` unit tests (showModal on open, `aria-labelledby`, Escape/close-button close,
busy guard, focus into the dialog and back to the trigger) and by the `ui-smoke` e2e suite
running green with the finding 5 `test.fail` markers removed: dialog role and name, Escape
close with focus return, Tab containment, a 390px bottom sheet no taller than 92dvh with the
primary action bottom-most and no horizontal overflow, and an icon-only 44x44 close control.

## Story

As a Kinhive user, including one using a keyboard or a screen reader, I want the Share and Join
dialogs to behave like real dialogs, so that I can close them with Escape, keep focus inside while
they are open and understand what they are on a small screen.

## Problem

From the UI/UX review (`spdd/analysis/ui-redesign/redesign-proposal.md`, published on branch
`docs/ui-redesign-proposal`):

- **Finding 5 (Med) — modals are not dialogs.** The Share and Join modals have no `role="dialog"`
  and no `aria-modal`; pressing Escape does nothing; the overlay intercepts clicks on the page
  (confirmed in Playwright) without trapping focus, so keyboard focus can wander behind it.
- Each modal hand-rolls its own overlay, header and close control, including an eyebrow label
  ("Create", "Add Folder") and a redundant top "Close" text button.
- On a 390px viewport the modals are centred desktop boxes rather than a mobile-friendly sheet, and
  the footer actions inherit the inconsistent button sizes recorded in finding 6.

## Desired Outcome

- **One shared wrapper** `packages/web/src/client/components/Modal.tsrx` built on native `<dialog>`
  opened with `showModal()`, giving top-layer rendering, focus containment, Escape-to-close and a
  `::backdrop` for free.
- Props: `title`, `isOpen`, `onClose`, `busy`. The dialog's `aria-labelledby` points at the rendered
  title id. While `busy`, close actions are disabled so an in-flight submit is not abandoned.
- **Close control**: a 44px icon button (`.btn btn-ghost btn-icon` from Story 80) with an accessible
  name; the eyebrow labels and the top "Close" text button are removed — the title alone names the
  dialog.
- **Focus**: on open, focus moves into the dialog (first field); on close, focus returns to the
  trigger button.
- **Mobile (<640px)**: rendered as a bottom sheet (`margin: auto 0 0`, full width, `max-height: 92dvh`,
  top corners rounded with `--radius-card`); footer stacks with the primary action last
  (`flex-col-reverse sm:flex-row sm:justify-end`).
- The Share (`CreateShareForm.tsrx`) and Join (`JoinShareForm.tsrx`) flows, and any other overlay in
  `App.tsrx`, use the wrapper; no hand-rolled overlays remain.

## Migration Plan

1. Depends on Story 80 (tokens and `.btn`). Implement `components/Modal.tsrx` with the props above,
   following the Ripple conventions in `.github/instructions/web.instructions.md`.
2. Add the dialog and bottom-sheet styles to `packages/web/src/client/tailwind.css` using the
   Story 80 tokens.
3. Move the Share and Join modals in `packages/web/src/client/App.tsrx` onto the wrapper; remove the
   eyebrow labels and the text "Close" button.
4. Remove the now-unused bespoke overlay markup and styles.
5. Labels and titles keep their current text here; terminology alignment is Story 83.

## Verification

- e2e: `packages/web/e2e/ui-smoke.spec.mts`. The "known UX defects" tests for finding 5 (dialog role,
  Escape close, overlay behaviour) are marked `test.fail` and must turn green with this story;
  remove their `test.fail` markers in the same PR.
- Frontend unit tests for `Modal.tsrx`: opens via `showModal()` when `isOpen` flips, calls `onClose`
  on Escape and on the close button, ignores close while `busy`, sets `aria-labelledby`.
- Manual keyboard pass: Tab cycles inside the dialog, Escape closes, focus returns to the trigger.
- `pnpm test:frontend`, `pnpm lint`, `pnpm format:check`, `pnpm build`.

## Risks

- **Ripple reactivity vs imperative `showModal()`**: opening/closing must be driven from an effect
  tied to `isOpen`, and the native `close` event must sync back via `onClose` to avoid state drift.
- **Browser support** for `<dialog>` is broad in evergreen browsers; the jsdom-style test
  environment may lack `showModal()` and need a small test shim.
- **Escape during submit** could abandon a request; mitigated by the `busy` prop.

## Out of Scope

- Copy changes to modal titles, fields and submit buttons (Story 83).
- Removing the Join modal developer preview note (Story 83).
- Filtering mount suggestions inside the modals (Story 84).
- The FAB/action sheet entry point from the layout model (follow-up after Story 82).

## Acceptance Criteria

1. [x] **Given** the Share or Join modal is open
       **When** the accessibility tree is inspected
       **Then** it is a native `<dialog>` opened modally (implicit `role="dialog"`, `aria-modal` true)
       labelled by its visible title via `aria-labelledby`.

2. [x] **Given** a modal is open and not busy
       **When** the user presses Escape or activates the close icon button
       **Then** the modal closes and focus returns to the button that opened it.

3. [x] **Given** a modal is open
       **When** the user presses Tab repeatedly
       **Then** focus never reaches elements behind the dialog.

4. [x] **Given** a modal is busy submitting
       **When** the user presses Escape
       **Then** the modal stays open until the request settles.

5. [x] **Given** a 390px viewport
       **When** a modal opens
       **Then** it renders as a full-width bottom sheet no taller than 92dvh with the primary action
       as the bottom-most footer button, and causes no horizontal overflow.

6. [x] **Given** the modal header
       **When** it renders
       **Then** there is no eyebrow label and no text "Close" button; the close control is an icon
       button at least 44x44 with an accessible name.

7. [x] **Given** the web client source
       **When** this story is done
       **Then** every modal in `App.tsrx` and its components uses `Modal.tsrx` and no bespoke overlay
       remains.

8. [x] **Given** `packages/web/e2e/ui-smoke.spec.mts`
       **When** it runs after this story
       **Then** the finding 5 defect tests pass without `test.fail`.
