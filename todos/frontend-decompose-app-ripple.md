# Decompose App.ripple into Tab Components

## Context
- `App.ripple` is a 501-line god component containing ALL tab rendering, ALL polling orchestration (5 pollers), command palette logic, modal management, and data fetch coordination.
- The project already has working component extraction patterns (`ShareDetails.ripple`, `IssueTicketForm.ripple`, etc.).
- Each tab's content is independent — they share state through tracked values but don't cross-reference each other's DOM.

## Phase 1: Extract tab components
- [ ] Create `OverviewTab.ripple` — metric cards + node health panel
- [ ] Create `TicketsTab.ripple` — issued/joined ticket lists with revoke
- [ ] Create `PeersTab.ripple` — peer sessions with revoke
- [ ] Create `MountsTab.ripple` — mounted storage display
- [ ] Pass only needed tracked values as props to each tab

## Phase 2: Extract orchestration
- [ ] Create `useNodeInfo.ripple` hook — node info polling (8s)
- [ ] Create `useMounts.ripple` hook — mounts polling (15s)
- [ ] Create `useTickets.ripple` hook — tickets polling (8s)
- [ ] Create `usePeers.ripple` hook — peers polling (8s)
- [ ] Create `useActivity.ripple` hook — activity polling (5s)
- [ ] Follow the existing `useShares.ripple` pattern

## Phase 3: Extract command palette
- [ ] Create `CommandPalette.ripple` — standalone modal with Ctrl/Cmd+K handling
- [ ] Remove command palette logic from App.ripple

## Phase 4: Cleanup
- [ ] Verify `App.ripple` is primarily layout + component composition
- [ ] Remove unused `Header.ripple` (dead code — header is inlined in App)
- [ ] All frontend tests pass
- [ ] E2E tests pass

## Acceptance Criteria
- [ ] `App.ripple` is under 150 lines
- [ ] Each tab component is independently testable
- [ ] No visual regressions (E2E tests pass)
- [ ] Unused `Header.ripple` removed
