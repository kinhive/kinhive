# User Story 53: Trust Management UI

## Status

- State: Draft
- Readiness: Backend API available (Story 18 Phase 4), ready for design
- Priority: Medium (usability — trust management currently API-only)
- Depends on: Story 18 Phase 4 (trust API endpoints — Done)
- SPDD Classification: Full (new UI feature with behavioral changes)

## Story

As a peer operator,
I want a UI to manage per-space directional trust grants,
so that I can control who can discover my spaces, sync from me, and receive content announcements.

## Problem

Story 18 implemented the backend trust API (`POST/DELETE /api/trust/grant`, `GET /api/trust/grants`, `GET /api/trust/discoverable`), but there is no frontend to manage trust grants. Users would need to call the API directly, which is impractical.

The existing peer management UI (`PeersTab`, `SharePeerList`) operates at the global peer level with simple revocation. It doesn't expose per-space trust capabilities (`can_discover`, `can_sync_from`, `can_announce_to`).

## Design

### UI Location

Trust management should be accessible in two places:

1. **Per-share trust settings** — Within `ShareDetails`, a new "Trust" section showing which peers have been granted trust for this space, with controls to add/modify/revoke
2. **Global trust overview** — A new `TrustTab` showing all outgoing trust grants across all spaces, and a "Discoverable" section showing spaces discoverable to the current node

### Components

#### TrustTab (new top-level tab)

```
┌─────────────────────────────────────┐
│ Trust Management                     │
├─────────────────────────────────────┤
│ Outgoing Grants                      │
│ ┌─────────────────────────────────┐ │
│ │ Peer: abc123  │ Space: My Files │ │
│ │ ☑ Discover  ☑ Sync  ☐ Announce │ │
│ │                    [Revoke]     │ │
│ └─────────────────────────────────┘ │
│ ┌─────────────────────────────────┐ │
│ │ Peer: def456  │ Space: Photos   │ │
│ │ ☑ Discover  ☐ Sync  ☑ Announce │ │
│ │                    [Revoke]     │ │
│ └─────────────────────────────────┘ │
│                                      │
│ [+ Grant Trust]                      │
├─────────────────────────────────────┤
│ Discoverable to Me                   │
│ ┌─────────────────────────────────┐ │
│ │ From: xyz789  │ Space: Docs     │ │
│ │ Can sync: Yes │ Announces: No   │ │
│ └─────────────────────────────────┘ │
└─────────────────────────────────────┘
```

#### ShareTrustSection (within ShareDetails)

Shows trust grants for the current share only. Supports inline editing of capabilities and adding new grants.

#### TrustGrantForm (modal/form)

Form to create a new trust grant:

- Peer selector (from known peers or manual NodeId input)
- Space selector (from owned shares)
- Capability checkboxes: Discover, Sync From, Announce To

### API Integration

| Endpoint                      | Hook Function            | Component                             |
| ----------------------------- | ------------------------ | ------------------------------------- |
| `GET /api/trust/grants`       | `useTrustGrants()`       | `TrustTab`, `ShareTrustSection`       |
| `GET /api/trust/discoverable` | `useTrustDiscoverable()` | `TrustTab`                            |
| `POST /api/trust/grant`       | `grantTrust(input)`      | `TrustGrantForm`, `ShareTrustSection` |
| `DELETE /api/trust/grant`     | `revokeTrust(input)`     | `TrustTab`, `ShareTrustSection`       |

### API Contract Types (new in api-contracts.mts)

```typescript
interface TrustGrant {
	granteeNodeId: string;
	spaceId: string;
	canDiscover: boolean;
	canSyncFrom: boolean;
	canAnnounceTo: boolean;
}

interface DiscoverableEntry {
	granterNodeId: string;
	spaceId: string;
	canSyncFrom: boolean;
	canAnnounceTo: boolean;
}

interface TrustGrantInput {
	granteeNodeId: string;
	spaceId: string;
	canDiscover?: boolean;
	canSyncFrom?: boolean;
	canAnnounceTo?: boolean;
}

interface TrustRevokeInput {
	granteeNodeId: string;
	spaceId: string;
}
```

### Mutation Policy

Following the existing pattern:

```typescript
trustGrant: {
  invalidates: ['trust-grants', 'trust-discoverable'],
  optimistic: false,
}
```

### UI Terminology

| Internal        | User-facing        |
| --------------- | ------------------ |
| Trust grant     | Permission         |
| can_discover    | Can discover       |
| can_sync_from   | Can sync           |
| can_announce_to | Gets announcements |
| Grantee         | Peer               |
| Revoke          | Remove permission  |

## Acceptance Criteria

### Phase 1: Trust Overview (TrustTab)

- [ ] New `TrustTab` component showing outgoing grants and discoverable entries
- [ ] `useTrustGrants()` hook fetching from `GET /api/trust/grants`
- [ ] `useTrustDiscoverable()` hook fetching from `GET /api/trust/discoverable`
- [ ] Revoke button per grant calls `DELETE /api/trust/grant`
- [ ] Empty state messaging when no grants exist
- [ ] Loading and error states

### Phase 2: Grant Creation

- [ ] `TrustGrantForm` modal for creating new trust grants
- [ ] Peer selector with known peers + manual NodeId input
- [ ] Space selector from owned shares
- [ ] Capability checkboxes with clear labels
- [ ] Validation: at least one capability must be selected
- [ ] Success/error feedback

### Phase 3: Per-Share Trust Section

- [ ] `ShareTrustSection` within `ShareDetails` showing grants for current space
- [ ] Inline capability toggle (checkbox change → `POST /api/trust/grant` with updated caps)
- [ ] Add grant button scoped to current space

### Phase 4: Polish

- [ ] Auto-polling for trust grants (same interval as peers: 8s)
- [ ] Consistent styling with existing components (action-row, action-danger)
- [ ] Accessibility: keyboard navigation, ARIA labels for checkboxes
- [ ] Storybook stories for TrustTab and ShareTrustSection

## Risk Assessment

| Risk                                   | Severity | Mitigation                                                    |
| -------------------------------------- | -------- | ------------------------------------------------------------- |
| Peer NodeId is not user-friendly       | Medium   | Show truncated ID with copy button; long-term: peer nicknames |
| Too many trust grants overwhelm the UI | Low      | Pagination or grouping by peer/space                          |
| Capability names are confusing         | Medium   | Tooltips explaining each capability                           |

## Scope Out

- Peer nicknames/aliases (separate feature)
- Bulk trust operations (grant trust to all peers for a space)
- Trust recommendation engine ("this peer syncs from you but can't discover you")
- Mobile-responsive layout (desktop-first)
