import type { IssuedTicket, JoinedTicket } from "../api-contracts.mts";

export component TicketsTab(&{
  issuedTickets,
  joinedTickets,
  ticketsError,
  onRevokeTicket,
}: {
  issuedTickets: IssuedTicket[];
  joinedTickets: JoinedTicket[];
  ticketsError: string | null;
  onRevokeTicket: (id: string) => void;
}) {
  <div class="panel p-5 space-y-4">
    <h2
      class="text-lg font-semibold text-[var(--color-text-heading)]"
    >"Issued Tickets"</h2>
    if (ticketsError) {
      <p class="text-sm text-rose-700">{ticketsError}</p>
    }
    if (issuedTickets.length === 0) {
      <p
        class="text-sm text-[var(--color-text-muted)]"
      >"No issued tickets yet."</p>
    } else {
      <div class="space-y-2">
        for (const t of issuedTickets; key t.id) {
          <div class="ticket-row">
            <div class="min-w-0">
              <p class="text-sm font-medium text-[var(--color-text-heading)]">
                {`${t.mode} ticket · ${t.status} · ${t.constraintsLabel}`}
              </p>
              <p class="text-xs text-[var(--color-text-muted)]">
                {`Uses: ${t.useCount}`}
              </p>
              <p
                class="text-xs font-mono text-[var(--color-text-muted)] truncate"
              >
                {t.ticket}
              </p>
            </div>
            <button
              class="action-danger"
              onClick={() => {
                onRevokeTicket(t.id);
              }}
              disabled={t.status !== "pending"}
            >"Revoke"</button>
          </div>
        }
      </div>
    }
  </div>

  <div class="panel p-5 space-y-4">
    <h2
      class="text-lg font-semibold text-[var(--color-text-heading)]"
    >"Joined Tickets"</h2>
    if (joinedTickets.length === 0) {
      <p
        class="text-sm text-[var(--color-text-muted)]"
      >"No joined tickets yet."</p>
    } else {
      <div class="space-y-2">
        for (const t of joinedTickets; key t.id) {
          <div class="ticket-row">
            <div>
              <p class="text-sm font-medium text-[var(--color-text-heading)]">
                {`Share ${t.shareId}`}
              </p>
              <p class="text-xs text-[var(--color-text-muted)]">
                {`Destination: ${t.rootPath || "none provided"}`}
              </p>
            </div>
            <p class="text-xs text-[var(--color-text-muted)]">
              {new Date(t.joinedAt).toLocaleString()}
            </p>
          </div>
        }
      </div>
    }
  </div>
}
