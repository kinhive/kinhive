// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { SharedWithMeTab } from "../SharedWithMeTab.tsrx";

function mountSharedWithMeTab(props: {
	joinedTickets: {
		id: string;
		shareId: string;
		rootPath: string | null;
		joinedAt: string;
		ticket: string;
	}[];
	ticketsError: string | null;
}) {
	const target = document.createElement("div");
	mountComponent(SharedWithMeTab, { target, props });
	return target;
}

describe("SharedWithMeTab", () => {
	it("renders incoming folder empty guidance", () => {
		const el = mountSharedWithMeTab({ joinedTickets: [], ticketsError: null });
		expect(el.textContent).toContain(t("nav.shared"));
		expect(el.textContent).toContain(t("shared.emptyTitle"));
		expect(el.textContent).toContain(`Użyj ${t("action.addFromLink")}`);
	});

	it("renders joined folder details", () => {
		const el = mountSharedWithMeTab({
			joinedTickets: [
				{
					id: "j1",
					shareId: "a".repeat(64),
					rootPath: "/home/user/shared",
					joinedAt: "2024-01-15T10:30:00Z",
					ticket: "token-value",
				},
			],
			ticketsError: null,
		});
		expect(el.textContent).toContain(`${t("shared.folder")} aaaaaaaa...aaaa`);
		expect(el.textContent).toContain(
			`${t("shared.localDest")} /home/user/shared`,
		);
		expect(el.textContent).toContain(`${t("shared.linkToken")} token-value`);
	});
});
