// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { SharePeerList } from "../SharePeerList.tsrx";

describe("SharePeerList", () => {
	it("renders friendly empty access guidance", () => {
		const target = document.createElement("div");
		mountComponent(SharePeerList, {
			target,
			props: { peers: [], onRevoke: vi.fn() },
		});
		expect(target.textContent).toContain("Only you have access");
		expect(target.textContent).toContain("Create a link below");
	});

	it("renders deterministic avatars and friendly peer status", () => {
		const onCapabilityChange = vi.fn();
		const target = document.createElement("div");
		mountComponent(SharePeerList, {
			target,
			props: {
				peers: [
					{
						peerId: "peer-alpha-1234567890",
						capability: "Read",
						connectionPath: "relay",
						transferDirection: "download",
						syncState: "completed",
					},
				],
				onRevoke: vi.fn(),
				onCapabilityChange,
			},
		});
		expect(target.textContent).toContain("PE");
		expect(target.textContent).toContain("Person peer-alpha...7890");
		expect(target.textContent).toContain("Can view · Up to date");
		expect(target.textContent).toContain(
			"Relay connection · Receiving changes",
		);
	});
});
