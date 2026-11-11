import { describe, expect, it } from "vitest";

import { decodeInviteMeta, formatInviteDeadline } from "./invite-meta.mts";

// Spec: specs/ticket-lifecycle.md § "Invite String Format"
describe("invite meta", () => {
	it("decodes the link deadline", () => {
		const invite =
			"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcfqrgy2lonnpwk6dqnfzgk427mf2ceorcgiydgmbngays2mjvkqyteorqga5damc2ej6q";

		expect(decodeInviteMeta(invite)).toEqual({
			linkExpiresAt: "2030-01-15T12:00:00Z",
		});
	});

	it("returns null when the field is absent", () => {
		const invite =
			"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcpu";

		expect(decodeInviteMeta(invite)).toBeNull();
	});

	it("returns null for garbage", () => {
		for (const garbage of [
			"",
			"   ",
			"not an invite",
			"kinhive1_",
			"kinhive1_!!!not-base32!!!",
			// Valid base32 of a payload that is not JSON.
			"kinhive1_nzxxiidkonxw4idboqqgc3dm",
		]) {
			expect(decodeInviteMeta(garbage), garbage).toBeNull();
		}
	});

	it("ignores an unknown extra field", () => {
		const invite =
			"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcfqrgm5luovzgkx3infxhiir2ejuwo3tpojswiit5";

		expect(decodeInviteMeta(invite)).toBeNull();
	});

	it("formats the deadline in the requested locale and zone", () => {
		const invite =
			"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcfqrgy2lonnpwk6dqnfzgk427mf2ceorcgiydgmbngays2mjvkqyteorqga5damc2ej6q";

		const formatted = formatInviteDeadline(invite, "en-GB", "UTC");
		expect(formatted).toContain("2030");
		expect(formatted).not.toMatch(/:00:00/);
		expect(formatInviteDeadline("garbage", "en-GB", "UTC")).toBeNull();
	});
});
