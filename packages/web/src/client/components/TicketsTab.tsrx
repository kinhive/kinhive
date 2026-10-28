import type { IssuedTicket, Share, TicketStatus } from "../api-contracts.mts";
import { t, tf } from "../i18n/index.mts";

function maxUsesOf(ticket: IssuedTicket): number | null {
  for (const constraint of ticket.constraints) {
    if (constraint.type === "max_uses") return constraint.max;
  }
  return null;
}

function policyLabel(ticket: IssuedTicket): string {
  const max = maxUsesOf(ticket);
  if (max === 1) return t("reuse.single");
  if (max != null) return tf("links.policy.maxUses", { max });
  return t("links.policy.reusable");
}

// A single-use link carries no use count: it can only ever be used once.
function usesLabel(ticket: IssuedTicket): string {
  const max = maxUsesOf(ticket);
  if (max === 1) return "";
  return ` · ${t("links.uses")} ${ticket.useCount}`;
}

function expiryLabel(ticket: IssuedTicket): string {
  if (!ticket.expiresAt) return "";
  return ` · ${t(
    "links.expires",
  )} ${new Date(ticket.expiresAt).toLocaleString()}`;
}

function statusLabel(status: TicketStatus): string {
  switch (status) {
    case "pending":
      return t("links.status.active");
    case "claimed":
      return t("links.status.used");
    default:
      return t("links.status.off");
  }
}

export component TicketsTab(&{
  issuedTickets,
  ticketsError,
  onRevokeTicket,
  shares,
}: {
  issuedTickets: IssuedTicket[];
  ticketsError: string | null;
  onRevokeTicket: (id: string) => void;
  shares: Share[];
}) {
  const sharesById = new Map(shares.map((share) => [share.id, share]));

  function shareName(shareId: string): string {
    const s = sharesById.get(shareId);
    return s?.name ?? s?.rootPath ?? shareId.slice(0, 8);
  }

  <div class="panel p-5 space-y-4">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("links.title")}
    </h2>
    if (ticketsError) {
      <p class="text-sm text-rose-700">{ticketsError}</p>
    }
    if (issuedTickets.length === 0) {
      <div class="empty-state space-y-2">
        <p class="text-base font-semibold text-(--color-text-heading)">
          {t("links.emptyTitle")}
        </p>
        <p class="text-sm text-(--color-text-secondary)">
          {tf("links.emptyBody", { invite: t("folder.invite") })}
        </p>
      </div>
    } else {
      <div class="space-y-2">
        for (const ticket of issuedTickets; key ticket.id) {
          <div class="ticket-row">
            <div class="min-w-0">
              <p class="text-sm font-medium text-(--color-text-heading)">
                {`${
                  ticket.mode === "Read"
                    ? t("links.viewOnlyLink")
                    : t("links.editLink")
                } · ${statusLabel(ticket.status)}`}
              </p>
              <p class="text-xs text-(--color-text-muted)">
                {`${t("links.folder")} ${shareName(
                  ticket.shareId,
                )} · ${policyLabel(ticket)}${usesLabel(ticket)}${expiryLabel(
                  ticket,
                )}`}
              </p>
              <p class="text-xs font-mono text-(--color-text-muted) truncate">
                {ticket.ticket.slice(0, 16) + "…"}
              </p>
            </div>
            <button
              class="action-danger"
              onClick={() => {
                onRevokeTicket(ticket.id);
              }}
              disabled={ticket.status !== "pending"}
            >
              {t("links.disable")}
            </button>
          </div>
        }
      </div>
    }
  </div>
}
