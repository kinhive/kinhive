// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { t } from "../../i18n/index.mts";
import { JoinShareForm } from "../JoinShareForm.tsrx";

const INVITE_WITH_DEADLINE =
	"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcfqrgy2lonnpwk6dqnfzgk427mf2ceorcgiydgmbngays2mjvkqyteorqga5damc2ej6q";
const INVITE_WITHOUT_DEADLINE =
	"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcpu";
const INVITE_PAST_DEADLINE =
	"kinhive1_pmrhg4dbmnsv62leei5ce3ttgercyitfnz2gs5dmmvwwk3tul5uwiir2ejsw45bngercyittn52xey3fl5xg6zdfomrduw25fqrgkzdhmvpwgylqmfrgs3djor4seorckjswczbcfqrgy2lonnpwk6dqnfzgk427mf2ceorcgiydembngays2mjvkqyteorqga5damc2ej6q";

function mountForm() {
	const target = document.createElement("div");
	document.body.append(target);
	mountComponent(JoinShareForm, {
		target,
		props: {
			isOpen: true,
			mounts: [],
			onClose: vi.fn(),
			onJoinShare: vi.fn().mockResolvedValue(undefined),
		},
	});
	return target;
}

function typeInvite(target: HTMLElement, value: string) {
	const textarea = target.querySelector("textarea") as HTMLTextAreaElement;
	flushSync(() => {
		textarea.value = value;
		textarea.dispatchEvent(new Event("input", { bubbles: true }));
	});
}

// Spec: specs/ticket-lifecycle.md § "Invite String Format"
describe("JoinShareForm", () => {
	const deadlinePrefix = t("join.linkValidUntil").split("{date}")[0];

	it("shows the link deadline before redeeming", () => {
		const target = mountForm();
		typeInvite(target, INVITE_WITH_DEADLINE);

		const expected = new Intl.DateTimeFormat(undefined, {
			dateStyle: "medium",
			timeStyle: "short",
		}).format(new Date("2030-01-15T12:00:00Z"));
		const line = t("join.linkValidUntil").replace("{date}", expected);

		expect(target.textContent).toContain(line);
	});

	it("hides the deadline when the string carries none", () => {
		const target = mountForm();
		typeInvite(target, INVITE_WITHOUT_DEADLINE);

		expect(target.textContent).not.toContain(deadlinePrefix);
	});

	it("hides the deadline when the string is undecodable", () => {
		const target = mountForm();
		typeInvite(target, "totally-not-an-invite");

		expect(target.textContent).not.toContain(deadlinePrefix);
	});

	it("hints that a past deadline has expired and keeps the button enabled", () => {
		const target = mountForm();
		typeInvite(target, INVITE_PAST_DEADLINE);

		const expiredPrefix = t("join.linkExpired").split("{date}")[0];
		expect(target.textContent).toContain(expiredPrefix);
		expect(target.textContent).not.toContain(deadlinePrefix);

		const submit = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("join.submit"),
		) as HTMLButtonElement;
		expect(submit.disabled).toBe(false);
	});
});
