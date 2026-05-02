# UI Terminology & UX Redesign

## Context

Current UI uses P2P/library-specific jargon that's unfriendly to non-technical users:

- "Ticket" (Iroh concept) → confusing
- "Peers" → technical
- "Join a share" → unclear action
- "Entitlement" → internal concept leaking to UI
- "Share" (as noun) → ambiguous (is it the action or the thing?)
- "Node" → P2P jargon

## Terminology Mapping

| Current (P2P jargon)          | Proposed (consumer-friendly) | Rationale                                              |
| ----------------------------- | ---------------------------- | ------------------------------------------------------ |
| Share (noun)                  | Shared Folder                | Google Drive, Dropbox, OneDrive all use this           |
| Ticket                        | Invite Link                  | OneDrive uses "sharing link", GDrive uses "share link" |
| Generate Read Ticket          | Get view-only link           | GDrive: "Viewer"; OneDrive: "Can view"                 |
| Generate Write Ticket         | Get edit link                | GDrive: "Editor"; OneDrive: "Can edit"                 |
| Join via Ticket               | Add shared folder            | OneDrive: "Add shortcut to shared folder"              |
| Peers                         | People / Members             | GDrive: "People with access"; OneDrive: "Has Access"   |
| Node Health                   | Device Status                | Consumer language                                      |
| Issued Tickets                | Shared Links                 | OneDrive: "Manage access"                              |
| Joined Tickets                | Folders shared with me       | GDrive: "Shared with me"                               |
| Entitlement                   | (hidden from UI)             | Internal auth concept — no user-facing label needed    |
| Revoke (peer)                 | Remove access                | GDrive/OneDrive: "Remove"                              |
| Revoke (ticket)               | Disable link                 | OneDrive: "Remove link"                                |
| Share capability (Read/Write) | Access level (View/Edit)     | Industry standard                                      |
| Mounts                        | Storage                      | Keep "Mounted Storage" → "Storage"                     |

## UI Flow Redesign (Phase 1 — Terminology)

- [x] Rename "Shares" tab → "Folders"
- [x] Rename "Tickets" tab → "Links" or "Sharing"
- [x] Rename "Peers" tab → "People"
- [x] Rename "Mounts" tab → "Storage"
- [x] Rename "Overview" / "Node Health" → "Status" / "Device"
- [x] Update all button labels per mapping table
- [x] Update modal titles: "Join Ticket" → "Add Shared Folder"
- [x] Update form labels: "Paste one-time ticket" → "Paste invite link"
- [x] Rename "Generated Read Ticket" → "View-only link"
- [x] Rename "Issued Tickets" heading → "Active Links"
- [x] Rename "Joined Tickets" heading → "Shared with me"

## UI Flow Redesign (Phase 2 — Layout & Interactions)

- [ ] Combine ticket generation into a "Share" button on each folder (like GDrive's share icon)
- [ ] Show "People with access" inline in folder details (not a separate tab)
- [ ] Use "Copy link" as primary action (not showing raw ticket string in textarea)
- [ ] Add permission level dropdown (View / Edit) next to the copy-link button
- [ ] Show link expiration and constraints as badges, not raw JSON fields
- [ ] Replace constraint editor with friendly toggles (e.g., "Expires in: 7 days", "Max uses: 1")
- [ ] Add "Shared with me" section on main page (currently buried in Tickets tab)
- [ ] Move "Create Shared Folder" to be more prominent (FAB or top-bar button)

## UI Flow Redesign (Phase 3 — Visual Polish)

- [ ] Design share dialog similar to Google Drive's sharing modal
- [ ] Add user avatars/identicons for connected people (derived from endpoint IDs)
- [ ] Show sync status with friendly labels: "Up to date", "Syncing...", "Offline"
- [ ] Replace technical sync state labels (idle, syncing) with progress indicators
- [ ] Add empty states with helpful illustrations ("No shared folders yet — create one!")

## Acceptance Criteria

- [x] No P2P/library jargon visible in the UI (ticket, peer, node, entitlement, share mode)
- [x] A non-technical user can understand what each action does without explanation
- [x] Terminology is consistent with established consumer file-sharing products
- [x] Backend API names remain unchanged (mapping happens in frontend only)
