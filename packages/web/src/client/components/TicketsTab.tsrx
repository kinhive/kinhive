import type { IssuedTicket, Share, TicketStatus } from "../api-contracts.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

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

function statusPillClass(status: TicketStatus): string {
  switch (status) {
    case "pending":
      return "bg-(--color-success-bg) text-(--color-success) border-(--color-success-border)";
    case "claimed":
      return "bg-(--color-secondary-bg) text-(--color-text-nav) border-(--color-border-strong)";
    default:
      return "bg-(--color-danger-bg) text-(--color-danger) border-(--color-danger-border)";
  }
}

// Revocation is valid from pending and claimed; expired and revoked answer with their current state.
function isRevocable(status: TicketStatus): boolean {
  return status === "pending" || status === "claimed";
}

// Invites group under their folder in first-appearance order.
function groupTicketsByShare(tickets: IssuedTicket[]): {
  shareId: string;
  tickets: IssuedTicket[];
}[] {
  const groups: { shareId: string; tickets: IssuedTicket[] }[] = [];
  const groupByShare = new Map<string, IssuedTicket[]>();
  for (const ticket of tickets) {
    let groupTickets = groupByShare.get(ticket.shareId);
    if (!groupTickets) {
      groupTickets = [];
      groupByShare.set(ticket.shareId, groupTickets);
      groups.push({ shareId: ticket.shareId, tickets: groupTickets });
    }
    groupTickets.push(ticket);
  }
  return groups;
}

export function TicketsTab({
  issuedTickets,
  ticketsError,
  onRevokeTicket,
  shares,
}: {
  issuedTickets: Reactive<IssuedTicket[]>;
  ticketsError: Reactive<string | null>;
  onRevokeTicket: (id: string) => void;
  shares: Reactive<Share[]>;
}) @{
  const sharesById = new Map(read(shares).map((share) => [share.id, share]));

  function shareName(shareId: string): string {
    const s = sharesById.get(shareId);
    return s?.name ?? s?.rootPath ?? shareId.slice(0, 8);
  }

  // Invites group under their folder in first-appearance order.
  const groups = groupTicketsByShare(read(issuedTickets));

  <div class="panel p-5 space-y-4">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("links.title")}
    </h2>
    @if (read(ticketsError)) {
      <p class="text-sm text-rose-700">{read(ticketsError)}</p>
    }
    @if (read(issuedTickets).length === 0) {
      <div class="empty-state space-y-2">
        <p class="text-base font-semibold text-(--color-text-heading)">
          {t("links.emptyTitle")}
        </p>
        <p class="text-sm text-(--color-text-secondary)">
          {tf("links.emptyBody", { invite: t("folder.invite") })}
        </p>
      </div>
    } @else {
      <div class="space-y-4">
        @for (const group of groups; key group.shareId) {
          <section class="space-y-2">
            <h3 class="text-sm font-semibold text-(--color-text-heading) truncate">
              {shareName(group.shareId)}
            </h3>
            @for (const ticket of group.tickets; key ticket.id) {
              <div class="ticket-row">
                <div class="min-w-0">
                  <p class="flex items-center gap-2 text-sm font-medium text-(--color-text-heading)">
                    <span>
                      {ticket.mode === "Read"
                        ? t("links.viewOnlyLink")
                        : t("links.editLink")}
                    </span>
                    <span
                      class={`shrink-0 px-2 py-0.5 rounded text-[10px] font-bold border ${statusPillClass(
                        ticket.status,
                      )}`}
                    >
                      {statusLabel(ticket.status)}
                    </span>
                  </p>
                  <p class="text-xs text-(--color-text-muted)">
                    {`${policyLabel(ticket)}${usesLabel(ticket)}${expiryLabel(
                      ticket,
                    )}`}
                  </p>
                  <p class="text-xs font-mono text-(--color-text-muted) mono-truncate">
                    {ticket.ticket.slice(0, 16) + "…"}
                  </p>
                </div>
                <button
                  class="action-danger"
                  onClick={() => {
                    onRevokeTicket(ticket.id);
                  }}
                  disabled={!isRevocable(ticket.status)}
                >
                  {t("links.disable")}
                </button>
              </div>
            }
          </section>
        }
      </div>
    }
  </div>
}
