import { effect, track } from "ripple";
import type { IssuedTicket, JoinedTicket } from "../api-contracts.mts";
import { apiDataClient } from "../api-data.mts";
import { startPolling } from "../utils/polling.mts";

/** Ticket lists plus, unless `poll: false`, the 8 s ticket poll. */
export function useTickets(options: { poll?: boolean } = {}) {
  const poll = options.poll ?? true;
  const issuedTickets = track<IssuedTicket[]>([]);
  const joinedTickets = track<JoinedTicket[]>([]);
  const ticketsError = track<string | null>(null);

  async function refreshTickets() {
    try {
      const [issued, joined] = await Promise.all([
        apiDataClient.listIssuedTickets(),
        apiDataClient.listJoinedTickets(),
      ]);
      issuedTickets.value = issued;
      joinedTickets.value = joined;
      ticketsError.value = null;
    } catch (e) {
      ticketsError.value = (e as Error).message;
    }
  }

  async function revokeIssuedTicket(id: string) {
    try {
      await apiDataClient.revokeTicket({ id });
      await refreshTickets();
    } catch (e) {
      ticketsError.value = (e as Error).message;
    }
  }

  effect(() => {
    if (!poll) return;
    return startPolling(refreshTickets, 8000);
  });

  return {
    get issuedTickets() {
      return issuedTickets.value;
    },
    get joinedTickets() {
      return joinedTickets.value;
    },
    get ticketsError() {
      return ticketsError.value;
    },
    refreshTickets,
    revokeIssuedTicket,
  };
}
