import { describe, expect, it } from "vitest";

import {
	DEFAULT_ACCESS_TTL_SECS,
	DEFAULT_LINK_TTL_SECS,
	accessExpiresAt,
	defaultAccessEnd,
	inviteStatusKey,
	linkOutlivesAccess,
	revokeActionKey,
} from "./invite-lifetime.mts";

const MINUTE_MS = 60 * 1000;

describe("invite lifetime", () => {
	it("defaults to a seven day link and a one year access window", () => {
		expect(DEFAULT_LINK_TTL_SECS).toBe(7 * 24 * 60 * 60);

		const now = Date.UTC(2026, 0, 15, 12, 0, 0);
		const accessEnd = defaultAccessEnd(now);
		const accessEndMs = new Date(accessEnd).getTime();

		expect(
			Math.abs(accessEndMs - (now + DEFAULT_ACCESS_TTL_SECS * 1000)),
		).toBeLessThan(MINUTE_MS);
	});

	it("omits the access deadline for No term", () => {
		expect(accessExpiresAt(null)).toBeUndefined();
		expect(accessExpiresAt("")).toBeUndefined();

		const deadline = accessExpiresAt("2027-01-15T12:00");
		expect(deadline).toBe(new Date("2027-01-15T12:00").toISOString());
	});

	it("flags a link that would outlive its access", () => {
		const now = Date.UTC(2026, 0, 15, 12, 0, 0);
		const accessEnd = new Date(now + 60 * 60 * 1000);
		const local = new Date(
			accessEnd.getTime() - accessEnd.getTimezoneOffset() * 60000,
		)
			.toISOString()
			.slice(0, 16);

		expect(linkOutlivesAccess(now, 30 * 60, local)).toBe(false);
		expect(linkOutlivesAccess(now, 2 * 60 * 60, local)).toBe(true);
		expect(linkOutlivesAccess(now, 30 * 24 * 60 * 60, null)).toBe(false);
	});

	it("names the revoke action by invite status and bind state", () => {
		expect(revokeActionKey("pending", false)).toBe("details.revokeInvite");
		expect(revokeActionKey("pending", true)).toBe("details.revokeAccess");
		expect(revokeActionKey("claimed", true)).toBe("details.revokeAccess");
		expect(revokeActionKey("expired", false)).toBeNull();
		expect(revokeActionKey("revoked", true)).toBeNull();
	});

	it("maps invite statuses onto the fixed invite vocabulary", () => {
		expect(inviteStatusKey("pending")).toBe("links.status.active");
		expect(inviteStatusKey("claimed")).toBe("links.status.used");
		expect(inviteStatusKey("expired")).toBe("links.status.off");
		expect(inviteStatusKey("revoked")).toBe("links.status.off");
	});
});
