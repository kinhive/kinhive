// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { ShareSyncStatus } from "../ShareSyncStatus.tsrx";

describe("ShareSyncStatus", () => {
	it("renders friendly waiting state when no progress exists", () => {
		const target = document.createElement("div");
		mountComponent(ShareSyncStatus, { target, props: { progress: null } });
		const text = (target.textContent ?? "").replace(/\s+/g, " ").trim();
		expect(text).toContain(t("sync.waiting"));
		expect(text).toContain(t("sync.waitingBody"));
	});

	it("renders friendly completed progress", () => {
		const target = document.createElement("div");
		mountComponent(ShareSyncStatus, {
			target,
			props: {
				progress: {
					shareId: "share-1",
					phase: "completed",
					processedItems: 12,
					totalItems: 12,
					message: "done",
					isError: false,
					updatedAt: "2024-01-15T10:30:00Z",
				},
			},
		});
		expect(target.textContent).toContain(t("sync.upToDate"));
		expect(target.textContent).toContain(t("sync.complete"));
		expect(target.textContent).toContain("12/12");
	});
});
