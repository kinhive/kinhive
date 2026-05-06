import { QueryClient } from "@tanstack/query-core";
import { describe, expect, it } from "vitest";
import { patchMatchingQueriesData } from "./cacheUtils.mts";

// Spec: specs/web-infrastructure.md § "Query Cache Utilities"
describe("patchMatchingQueriesData", () => {
	it("updates all matching query keys and rollback restores previous values", () => {
		const client = new QueryClient();

		const keyA = ["shares", "peers", "share-a"] as const;
		const keyB = ["shares", "peers", "share-b"] as const;
		const otherKey = ["shares", "list"] as const;

		const peersA = [{ peerId: "peer-1" }, { peerId: "peer-2" }];
		const peersB = [{ peerId: "peer-2" }, { peerId: "peer-3" }];
		const shares = [{ id: "share-a" }];

		client.setQueryData([...keyA], peersA);
		client.setQueryData([...keyB], peersB);
		client.setQueryData([...otherKey], shares);

		const rollback = patchMatchingQueriesData<{ peerId: string }[]>(
			["shares", "peers"],
			(previous = []) => previous.filter((peer) => peer.peerId !== "peer-2"),
			client,
		);

		expect(client.getQueryData([...keyA])).toEqual([{ peerId: "peer-1" }]);
		expect(client.getQueryData([...keyB])).toEqual([{ peerId: "peer-3" }]);
		expect(client.getQueryData([...otherKey])).toEqual(shares);

		rollback();

		expect(client.getQueryData([...keyA])).toEqual(peersA);
		expect(client.getQueryData([...keyB])).toEqual(peersB);
		expect(client.getQueryData([...otherKey])).toEqual(shares);
	});

	it("does nothing when no query keys match the prefix", () => {
		const client = new QueryClient();
		const key = ["shares", "list"] as const;
		const shares = [{ id: "share-a" }];
		let updaterCalls = 0;

		client.setQueryData([...key], shares);

		const rollback = patchMatchingQueriesData(
			["shares", "peers"],
			(previous = []) => {
				updaterCalls += 1;
				return previous;
			},
			client,
		);

		expect(updaterCalls).toBe(0);
		expect(client.getQueryData([...key])).toEqual(shares);

		rollback();
		expect(client.getQueryData([...key])).toEqual(shares);
	});
});
