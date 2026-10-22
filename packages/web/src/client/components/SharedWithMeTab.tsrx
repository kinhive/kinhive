import type { JoinedTicket } from "../api-contracts.mts";

function shortId(value: string): string {
  return value.length > 16
    ? `${value.slice(0, 8)}...${value.slice(-4)}`
    : value;
}

export component SharedWithMeTab(&{
  joinedTickets,
  ticketsError,
}: {
  joinedTickets: JoinedTicket[];
  ticketsError: string | null;
}) {
  <div class="panel p-5 space-y-4">
    <div>
      <h2 class="text-lg font-semibold text-(--color-text-heading)">
        "Shared with me"
      </h2>
      <p class="text-sm text-(--color-text-secondary) mt-1">
        "Folders you joined from someone else's invite link appear here."
      </p>
    </div>
    if (ticketsError) {
      <p class="text-sm text-rose-700">{ticketsError}</p>
    }
    if (joinedTickets.length === 0) {
      <div class="empty-state space-y-2">
        <p class="text-base font-semibold text-(--color-text-heading)">
          "No incoming folders yet"
        </p>
        <p class="text-sm text-(--color-text-secondary)">
          "Use Join Shared Folder when someone sends you an invite link. Joined
          folders will show their local destination here."
        </p>
      </div>
    } else {
      <div class="space-y-2">
        for (const ticket of joinedTickets; key ticket.id) {
          <div class="ticket-row">
            <div class="min-w-0">
              <p class="text-sm font-medium text-(--color-text-heading)">
                {`Shared folder ${shortId(ticket.shareId)}`}
              </p>
              <p class="text-xs text-(--color-text-muted)">
                {`Local destination: ${
                  ticket.rootPath || "choose a destination when joining"
                }`}
              </p>
              <p class="text-xs font-mono text-(--color-text-muted) truncate">
                {`Link token ${shortId(ticket.ticket)}`}
              </p>
            </div>
            <p class="text-xs text-(--color-text-muted) shrink-0">
              {new Date(ticket.joinedAt).toLocaleString()}
            </p>
          </div>
        }
      </div>
    }
  </div>
}
