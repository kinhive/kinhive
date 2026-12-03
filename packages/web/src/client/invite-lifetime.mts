import type { InviteListItem, TicketStatus } from "./api-contracts.mts";

/** Default link lifetime offered by the share panel: seven days. */
export const DEFAULT_LINK_TTL_SECS = 7 * 24 * 60 * 60;
/** Default access window offered by the share panel: one year. */
export const DEFAULT_ACCESS_TTL_SECS = 365 * 24 * 60 * 60;
/** Link lifetimes the share panel offers, in seconds. */
export const LINK_TTL_CHOICES_SECS = [
	60 * 60,
	6 * 60 * 60,
	24 * 60 * 60,
	7 * 24 * 60 * 60,
	30 * 24 * 60 * 60,
] as const;

export function toDateTimeLocalValue(date: Date): string {
	const offsetMs = date.getTimezoneOffset() * 60000;
	return new Date(date.getTime() - offsetMs).toISOString().slice(0, 16);
}

/** Access end picked by default when the owner does not choose one. */
export function defaultAccessEnd(nowMs = Date.now()): string {
	return toDateTimeLocalValue(new Date(nowMs + DEFAULT_ACCESS_TTL_SECS * 1000));
}

/**
 * Access deadline the create request sends: `undefined` for "no term", which
 * omits both `expiresAt` and the `expires_after` constraint.
 */
export function accessExpiresAt(
	accessEndLocal: string | null,
): string | undefined {
	if (!accessEndLocal) return undefined;
	const deadline = new Date(accessEndLocal);
	if (Number.isNaN(deadline.getTime())) return undefined;
	return deadline.toISOString();
}

/** True when the link deadline lands after the access deadline it grants. */
export function linkOutlivesAccess(
	nowMs: number,
	linkTtlSecs: number,
	accessEndLocal: string | null,
): boolean {
	if (!accessEndLocal) return false;
	const accessEnd = new Date(accessEndLocal).getTime();
	if (Number.isNaN(accessEnd)) return false;
	return nowMs + linkTtlSecs * 1000 > accessEnd;
}

/** Invite status wording from the fixed invite vocabulary. */
export function inviteStatusKey(
	status: TicketStatus,
): "links.status.active" | "links.status.used" | "links.status.off" {
	switch (status) {
		case "pending":
			return "links.status.active";
		case "claimed":
			return "links.status.used";
		default:
			return "links.status.off";
	}
}

/**
 * Revoke wording for an invite row: an unredeemed link revokes the invite, a
 * bound one — claimed, or claimed once and still holding unused slots —
 * revokes the access it granted. `null` hides the action.
 */
export function revokeActionKey(
	status: TicketStatus,
	bound: boolean,
): "details.revokeInvite" | "details.revokeAccess" | null {
	if (status === "pending") {
		return bound ? "details.revokeAccess" : "details.revokeInvite";
	}
	return status === "claimed" ? "details.revokeAccess" : null;
}

/** Which clock ran out on an invite row, for the row's detail line. */
export function inviteLifetimeLabels(invite: InviteListItem): {
	link: string | null;
	access: string | null;
} {
	const format = (value: string | null | undefined) =>
		value ? new Date(value).toLocaleString() : null;
	return {
		link: format(invite.linkExpiresAt),
		access: format(invite.expiresAt),
	};
}
