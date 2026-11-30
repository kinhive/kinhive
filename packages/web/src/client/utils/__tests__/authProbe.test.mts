import { afterEach, describe, expect, it, vi } from "vitest";
import { probeAuthPlane, resolveStartupAuth } from "../authProbe.mts";

function stubStorage(token?: string) {
	const store = new Map<string, string>();
	if (token !== undefined) {
		store.set("kinhive.adminToken", token);
	}
	vi.stubGlobal("localStorage", {
		getItem: (key: string) => store.get(key) ?? null,
		setItem: (key: string, value: string) => {
			store.set(key, value);
		},
		removeItem: (key: string) => {
			store.delete(key);
		},
	});
}

function stubFetchStatus(status: number) {
	const fetchMock = vi.fn().mockResolvedValue({ status });
	vi.stubGlobal("fetch", fetchMock);
	return fetchMock;
}

describe("probeAuthPlane", () => {
	afterEach(() => {
		vi.unstubAllGlobals();
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-001)
	it("probes /api/nodeInfo without an Authorization header of its own", async () => {
		const fetchMock = stubFetchStatus(200);

		await probeAuthPlane();

		expect(fetchMock).toHaveBeenCalledWith("/api/nodeInfo");
	});

	it("reads delegated auth from a 200 without a credential", async () => {
		stubFetchStatus(200);

		await expect(probeAuthPlane()).resolves.toBe("delegated");
	});

	it("reads an enforcing admin-token gate from a 401", async () => {
		stubFetchStatus(401);

		await expect(probeAuthPlane()).resolves.toBe("token-required");
	});

	it("treats any other HTTP answer as inconclusive", async () => {
		stubFetchStatus(502);

		await expect(probeAuthPlane()).resolves.toBe("unreachable");
	});

	it("treats a network error as inconclusive", async () => {
		vi.stubGlobal(
			"fetch",
			vi.fn().mockRejectedValue(new Error("network down")),
		);

		await expect(probeAuthPlane()).resolves.toBe("unreachable");
	});
});

describe("resolveStartupAuth", () => {
	afterEach(() => {
		vi.unstubAllGlobals();
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-001)
	it("boots the app without probing when a token is stored", async () => {
		stubStorage("abc123");
		const fetchMock = stubFetchStatus(401);

		await expect(resolveStartupAuth()).resolves.toBe("app");
		expect(fetchMock).not.toHaveBeenCalled();
	});

	it("boots the app when the probe shows delegated auth", async () => {
		stubStorage();
		stubFetchStatus(200);

		await expect(resolveStartupAuth()).resolves.toBe("app");
	});

	it("boots the gate when the probe shows the gate enforcing", async () => {
		stubStorage();
		stubFetchStatus(401);

		await expect(resolveStartupAuth()).resolves.toBe("gate");
	});

	it("falls back to the gate when the probe is inconclusive", async () => {
		stubStorage();
		stubFetchStatus(502);

		await expect(resolveStartupAuth()).resolves.toBe("gate");
	});
});
