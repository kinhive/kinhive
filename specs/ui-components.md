# UI Components Specification

Living specification for frontend component behavior.

---

## Command Palette

The command palette provides keyboard-driven navigation and actions.

### Visibility and Toggle

- The palette is hidden by default.
- `Ctrl+K` opens the palette; pressing `Ctrl+K` again closes it.
- Clicking the overlay backdrop closes the palette.
- Running any command closes the palette automatically.

### Filtering and Actions

- When open, all registered command actions are displayed.
- Typing in the input filters commands by text match.
- Navigation commands invoke the `onNavigate` callback.
- "Share a Folder" invokes `onOpenCreate`.
- "Join Shared Folder" invokes `onOpenJoin`.

---

## Error Display

A reusable error component for displaying error states.

- Renders the provided error message text.
- Displays a warning icon alongside the message.

---

## Overview Tab

Dashboard tab: a status summary first, then the user's folders, then device internals.

### Status Line

- The first element on the tab is a status line with the online state, the folder count and the
  pending invite count.

### My Folders

- Lists at most three of the user's folders, each with its name and access badge.
- A "All folders" action opens the full folder list.
- When there are no folders, shows the shared empty-state title.

### This Device

- Renders the "This device" heading; technical details (Device ID, relay, addresses, watchers)
  sit inside a `<details>` element collapsed by default.
- When `nodeInfoError` is set, shows the error message inside the details.
- When neither is available, shows a "fetching" loading message inside the details.

---

## Share Card

Displays a single shared folder with access badge and actions.

### Layout

- Order on the card: name with access badge, then path, then actions. The full share ID is not
  shown on the card (it lives in the folder details view).

### Capability Badge

- Shows "Can edit" badge (green) when `capability` is `Write`.
- Shows "View only" badge (neutral) when `capability` is `Read`.

### Conflict Badge

- When `conflictCount` is greater than zero, displays a danger-styled badge with the count and "conflict(s)" label.
- When `conflictCount` is zero or not provided, no conflict badge is shown.

### Actions

- "Invite" and "Details" buttons both invoke `onViewDetails`.

---

## Share Details

Modal for managing a specific shared folder.

### Sync Conflicts

- Loads sync conflicts for the share from `GET /api/shareConflicts?shareId=X`.
- When conflicts exist, displays a count heading and a list of conflict items.
- Each conflict item shows `relativePath`, `details`, and a `kind` badge.
- Conflict list refreshes on the same 2-second polling interval as peer/sync data.
- When no conflicts exist, the conflict section is hidden.

---

## Tickets Tab

Displays the issued invites with management actions.

### Layout

- Invites are grouped under a heading per folder, in first-appearance order.
- Shows empty-state messages when no invites exist.
- Shows error messages when invite data cannot be loaded.

### Issued Invites

- Each invite row shows its mode (view-only or edit), a status pill (Active / Used / Turned off),
  its reuse policy, and a truncated ticket reference.
- A single-use invite never shows a use count.
- Each invite has a "Turn off link" button, disabled unless the invite is active.
- Clicking "Turn off link" invokes the `onRevokeTicket` callback with the ticket ID.

### Spec Links

- Ticket display and revocation: see `specs/ticket-lifecycle.md § "Ticket Issue / Revoke"`.

---

## Peers Tab

Displays connected peers with revocation controls.

### Layout

- Renders a heading for the peers section.
- Shows loading state while peers are being fetched.
- Shows error messages when peer data fails to load.
- Shows empty-state message when no peers are connected.

### Peer Entries

- Renders an entry for each connected peer.
- Each peer entry includes a "Revoke" button.
- Clicking "Revoke" invokes the `onRevokePeer` callback.

### Spec Links

- Peer revocation enforces whitelist: see `specs/authorization.md § "Whitelist Enforcement"`.

---

## Settings

The Settings view hosts the "Locations" section with the folder locations visible to this device.

### Layout

- Renders the "Locations" heading.
- Shows loading state while locations are being fetched.
- Shows error messages when location data fails to load.
- Shows empty-state message when no directory locations exist.

### Location Entries

- Lists directory locations only; file bind mounts are never listed.
- Each entry shows its target path and a read-only/read-write badge.
- Device paths (source and filesystem type) sit behind a `<details>` element collapsed by default.

---

## Hooks

Custom hooks encapsulate data-fetching and mutation logic for each domain entity.

### useShares

- `refreshShares` populates the shares list on success.
- `refreshShares` sets `lastError` on failure.
- `createShare` calls the API then refreshes the shares list.
- `createShare` sets `lastError` and rethrows on API failure.
- `joinShare` correctly splits `ticket#entitlementId` format.
- `joinShare` works when no entitlement ID is present.
- `removeShare` calls the API then refreshes the list.
- `removeShare` sets `lastError` and rethrows on failure.

### useTickets

- `refreshTickets` fetches both issued and joined tickets in parallel.
- `refreshTickets` sets error when either fetch fails.
- `revokeIssuedTicket` calls the API then refreshes.
- `revokeIssuedTicket` sets error on failure.

### usePeers

- `refreshPeers` populates peers and clears loading state.
- `refreshPeers` sets error and clears loading on failure.
- `revokePeer` calls the API then refreshes.
- `revokePeer` sets error on failure.

### useActivity

- `refreshActivity` populates events on success.
- `refreshActivity` sets error on failure.

### useNodeInfo

- `nodeInfo` starts as `null`.
- `refreshNodeInfo` populates info on success.
- `refreshNodeInfo` sets error on failure.

### useMounts

- `refreshMounts` populates mounts and clears loading.
- `refreshMounts` sets error and clears loading on failure.

### Spec Links

- Ticket hooks: see `specs/ticket-lifecycle.md § "Ticket Issue / Revoke"`.
- Peer hooks: see `specs/authorization.md § "Peer Revocation"`.

---

## Optimistic Mutations (Cache Policies)

Frontend applies optimistic updates to the cache before server confirmation, with automatic rollback on failure.

### Share Mutations

- `createShare` optimistically inserts the new share; rolls back on API failure.
- `removeShare` optimistically removes the share; persists removal on success.

### Ticket Mutations

- Revoking a ticket optimistically marks it as revoked; rolls back on failure.

### Peer Mutations

- Revoking a peer optimistically removes the peer entry; rolls back on failure.

### Join Mutations

- `joinShare` optimistically adds a joined-ticket entry; rolls back on failure.

### Spec Links

- Ticket mutation: see `specs/ticket-lifecycle.md § "Ticket Issue / Revoke"`.
