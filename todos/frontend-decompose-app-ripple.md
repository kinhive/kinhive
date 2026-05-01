# Decompose App.ripple into Tab Components

## Context
- `App.ripple` was a 501-line god component containing ALL tab rendering, ALL polling orchestration (5 pollers), command palette logic, modal management, and data fetch coordination.
- The project already has working component extraction patterns (`ShareDetails.ripple`, `IssueTicketForm.ripple`, etc.).
- Each tab's content is independent — they share state through tracked values but don't cross-reference each other's DOM.

## Phase 1: Extract tab components ✅
- [x] Create `OverviewTab.ripple` — metric cards + node health panel
- [x] Create `TicketsTab.ripple` — issued/joined ticket lists with revoke
- [x] Create `PeersTab.ripple` — peer sessions with revoke
- [x] Create `MountsTab.ripple` — mounted storage display
- [x] Pass only needed tracked values as props to each tab

## Phase 2: Extract orchestration ✅
- [x] Create `useNodeInfo.ripple` hook — node info polling (8s)
- [x] Create `useMounts.ripple` hook — mounts polling (15s)
- [x] Create `useTickets.ripple` hook — tickets polling (8s)
- [x] Create `usePeers.ripple` hook — peers polling (8s)
- [x] Create `useActivity.ripple` hook — activity polling (5s)
- [x] Follow the existing `useShares.ripple` pattern

## Phase 3: Extract command palette ✅
- [x] Create `CommandPalette.ripple` — standalone modal with Ctrl/Cmd+K handling
- [x] Create `ActivityStream.ripple` — activity sidebar component
- [x] Remove command palette logic from App.ripple

## Phase 4: Cleanup ✅
- [x] Verify `App.ripple` is primarily layout + component composition
- [x] No `Header.ripple` exists (confirmed — header is inlined in App)
- [x] All frontend tests pass (47/47)
- [x] Frontend builds successfully
- [x] Added `**/*.ripple` to biome.json ignore to prevent Biome from mangling Ripple syntax
- [ ] E2E tests pass (require full stack — not tested)

## Acceptance Criteria
- [x] `App.ripple` is ~191 lines (layout + composition + modal wiring)
- [x] Each tab component is independently testable
- [ ] No visual regressions (E2E tests pass — requires full stack)
- [x] No dead `Header.ripple` to remove
