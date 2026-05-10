# REASONS Canvas: AppTicket — Embedded Entitlement ID

## Requirements

- **R1**: Ticket strings returned by `shareTicket` must be self-contained — each entitlement's ticket string embeds the entitlement ID so the joiner pastes a single string.
- **R2**: The `shareJoin` endpoint must accept the combined `<DocTicket>#<entitlementId>` format, parsing both parts server-side.
- **R3**: The `entitlement_id` field in `ShareJoinInput` becomes optional for backward compatibility with clients that split the string themselves.
- **R4**: The ALPN entitlement claim protocol is unchanged — only the raw DocTicket string is sent over the wire.

## Environment

- **Backend**: Rust (axum), iroh-docs `DocTicket` type with base32-encoded string representation (prefix `doc`).
- **Frontend**: Ripple `.tsrx` components, TypeScript, OpenAPI-generated types.
- **Protocol**: QUIC ALPN `/kinhive/entitlement-claim/1` — JSON `EntitlementClaimRequest { ticket, entitlement_id }`.
- **Existing format**: Frontend concatenates `${ticket}#${entitlementId}` for display, splits on `#` when joining. This Canvas moves that logic to the backend.

## Architecture

```mermaid
sequenceDiagram
    participant Owner as Owner UI
    participant OB as Owner Backend
    participant JB as Joiner Backend
    participant Joiner as Joiner UI

    Owner->>OB: POST /api/shareTicket
    OB-->>Owner: TicketResponse { ticket, entitlements[{ ticket: "doc...#ent-id" }] }
    Owner->>Joiner: Copy & paste entitlement ticket string
    Joiner->>JB: POST /api/shareJoin { ticket: "doc...#ent-id" }
    Note over JB: Parse: raw_ticket="doc...", ent_id="ent-id"
    JB->>OB: ALPN claim { ticket: "doc...", entitlement_id: "ent-id" }
    OB-->>JB: EntitlementClaimResponse { ok: true }
    JB->>JB: docs.import(DocTicket)
```

## Scope

### In scope

- Add `ticket: Option<String>` to `EntitlementRecord` (combined string, populated on issuance)
- Parse combined format in `share_join` handler (split on last `#`)
- Make `entitlement_id` optional in `ShareJoinInput`
- Update frontend to use per-entitlement ticket from response
- Update frontend to send combined string as-is (no client-side split)

### Out of scope

- Protocol changes (ALPN format unchanged)
- Custom ticket prefix (e.g., `app:` prefix) — not needed since `#` separator is unambiguous
- Multi-entitlement UI (only first entitlement's ticket shown currently)
- Ticket encryption or signing

## Obligations

- `EntitlementRecord.ticket` is `Option<String>` — only populated in issuance responses, not in listings
- `share_join` uses `rfind('#')` to split, handling edge cases (no `#`, trailing `#`)
- Raw DocTicket string (not combined format) is stored in ticket_store and sent over ALPN
- OpenAPI schema updated via auto-generation (pre-commit hook)

## Norms

- Follows existing handler patterns: parse input → validate → execute → respond
- No new dependencies added
- Backend verification: `cargo fmt`, `cargo clippy -D warnings`, `cargo test`
- Frontend verification: `pnpm test:unit`

## Safeguards

- **Backward compatibility**: `entitlement_id` field is optional — old clients sending it explicitly still work
- **Invalid format**: Missing `#` or empty entitlement part → requires explicit `entitlement_id` field or returns 400
- **ALPN safety**: Only raw DocTicket sent over wire — combined format never leaves the HTTP API boundary
