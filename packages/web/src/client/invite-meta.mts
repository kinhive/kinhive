/**
 * Display-only metadata carried inside a Space Invite string.
 *
 * The invite string is `kinhive1_<BASE32_NOPAD(JSON)>`; this module mirrors the
 * backend's `SpaceInvite::from_string_repr` closely enough to read the deadline
 * a joiner was handed. Nothing here is authoritative: the issuer's stored
 * deadline is the only one the claim gate reads.
 *
 * Spec: specs/ticket-lifecycle.md § "Invite String Format"
 */

const INVITE_PREFIX = "kinhive1_";
const BASE32_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/** Display metadata an invite string may carry. */
export type InviteMeta = {
	/** RFC 3339 UTC deadline for redeeming the invite, second precision. */
	linkExpiresAt?: string;
};

/** RFC 4648 base32 without padding; `null` on any character outside the alphabet. */
function decodeBase32(body: string): Uint8Array | null {
	const bytes: number[] = [];
	let buffer = 0;
	let bits = 0;

	for (const char of body) {
		const value = BASE32_ALPHABET.indexOf(char);
		if (value < 0) return null;
		buffer = (buffer << 5) | value;
		bits += 5;
		if (bits >= 8) {
			bits -= 8;
			bytes.push((buffer >> bits) & 0xff);
		}
	}

	return Uint8Array.from(bytes);
}

/**
 * Read the display deadline out of an invite string.
 *
 * Returns `null` for anything it cannot decode — a missing prefix, a body
 * outside the base32 alphabet, a payload that is not JSON, a payload without
 * the invite's required fields, or a payload carrying no deadline. Never
 * throws.
 */
export function decodeInviteMeta(invite: string): InviteMeta | null {
	if (typeof invite !== "string") return null;

	const trimmed = invite.trim();
	if (!trimmed.startsWith(INVITE_PREFIX)) return null;

	const bytes = decodeBase32(trimmed.slice(INVITE_PREFIX.length).toUpperCase());
	if (!bytes) return null;

	let payload: unknown;
	try {
		payload = JSON.parse(new TextDecoder().decode(bytes));
	} catch {
		return null;
	}

	if (typeof payload !== "object" || payload === null) return null;

	const record = payload as Record<string, unknown>;
	if (
		typeof record.space_id !== "string" ||
		typeof record.entitlement_id !== "string"
	) {
		return null;
	}

	const deadline = record.link_expires_at;
	if (typeof deadline !== "string" || deadline.length === 0) return null;

	return { linkExpiresAt: deadline };
}

/**
 * The invite deadline rendered in the viewer's locale and time zone, with date
 * and time but no seconds; `null` when the string carries no usable deadline.
 */
export function formatInviteDeadline(
	invite: string,
	locale?: string,
	timeZone?: string,
): string | null {
	const meta = decodeInviteMeta(invite);
	if (!meta?.linkExpiresAt) return null;

	const deadline = new Date(meta.linkExpiresAt);
	if (Number.isNaN(deadline.getTime())) return null;

	return new Intl.DateTimeFormat(locale, {
		dateStyle: "medium",
		timeStyle: "short",
		timeZone,
	}).format(deadline);
}

/**
 * True when the invite string carries a deadline that has already passed.
 *
 * A hint for the joiner only: the redeem button stays enabled and the issuer
 * decides whether the claim is allowed.
 */
export function inviteDeadlinePassed(
	invite: string,
	nowMs = Date.now(),
): boolean {
	const meta = decodeInviteMeta(invite);
	if (!meta?.linkExpiresAt) return false;

	const deadline = new Date(meta.linkExpiresAt).getTime();
	return !Number.isNaN(deadline) && deadline <= nowMs;
}
