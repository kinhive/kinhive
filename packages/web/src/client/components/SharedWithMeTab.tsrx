import type { JoinedTicket } from "../api-contracts.mts";
import { t, tf } from "../i18n/index.mts";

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
        {t("nav.shared")}
      </h2>
      <p class="text-sm text-(--color-text-secondary) mt-1">
        {t("shared.desc")}
      </p>
    </div>
    if (ticketsError) {
      <p class="text-sm text-rose-700">{ticketsError}</p>
    }
    if (joinedTickets.length === 0) {
      <div class="empty-state space-y-2">
        <p class="text-base font-semibold text-(--color-text-heading)">
          {t("shared.emptyTitle")}
        </p>
        <p class="text-sm text-(--color-text-secondary)">
          {tf("shared.emptyBody", { action: t("action.addFromLink") })}
        </p>
      </div>
    } else {
      <div class="space-y-2">
        for (const ticket of joinedTickets; key ticket.id) {
          <div class="ticket-row">
            <div class="min-w-0">
              <p class="text-sm font-medium text-(--color-text-heading)">
                {`${t("shared.folder")} ${shortId(ticket.shareId)}`}
              </p>
              <p class="text-xs text-(--color-text-muted)">
                {`${t("shared.localDest")} ${
                  ticket.rootPath || t("shared.noDest")
                }`}
              </p>
              <p class="text-xs font-mono text-(--color-text-muted) truncate">
                {`${t("shared.linkToken")} ${shortId(ticket.ticket)}`}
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
