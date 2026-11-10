import { afterEach, describe, expect, it, vi } from "vitest";
import {
	clearAdminToken,
	consumeAdminTokenRejected,
	getAdminToken,
	handleUnauthorized,
	hasAdminToken,
	markAdminTokenRejected,
	setAdminToken,
} from "../adminToken.mts";

// Spec: specs/operator-auth.md § "Admin Token"
function memoryStorage() {
	const store = new Map<string, string>();
	return {
		store,
		storage: {
			getItem: (key: string) => store.get(key) ?? null,
			setItem: (key: string, value: string) => {
				store.set(key, value);
			},
			removeItem: (key: string) => {
				store.delete(key);
			},
		},
	};
}

function stubStorage() {
	const { store, storage } = memoryStorage();
	vi.stubGlobal("localStorage", storage);
	return store;
}

function stubSession() {
	const { store, storage } = memoryStorage();
	vi.stubGlobal("sessionStorage", storage);
	return store;
}

describe("adminToken", () => {
	afterEach(() => {
		vi.unstubAllGlobals();
	});

	it("stores and returns a trimmed token", () => {
		stubStorage();

		setAdminToken("  abc123  ");

		expect(getAdminToken()).toBe("abc123");
		expect(hasAdminToken()).toBe(true);
	});

	it("treats a missing or blank token as absent", () => {
		const store = stubStorage();

		expect(getAdminToken()).toBeNull();
		expect(hasAdminToken()).toBe(false);

		store.set("kinhive.adminToken", "   ");
		expect(getAdminToken()).toBeNull();
		expect(hasAdminToken()).toBe(false);
	});

	it("clears the stored token", () => {
		stubStorage();
		setAdminToken("abc123");

		clearAdminToken();

		expect(getAdminToken()).toBeNull();
	});

	it("survives an environment without localStorage", () => {
		vi.stubGlobal("sessionStorage", undefined);
		expect(() => getAdminToken()).not.toThrow();
		expect(getAdminToken()).toBeNull();
		expect(() => setAdminToken("abc123")).not.toThrow();
		expect(() => clearAdminToken()).not.toThrow();
		expect(() => handleUnauthorized(true)).not.toThrow();
		expect(hasAdminToken()).toBe(false);
	});

	it("survives an environment without sessionStorage", () => {
		stubStorage();
		vi.stubGlobal("sessionStorage", undefined);

		expect(() => markAdminTokenRejected()).not.toThrow();
		expect(consumeAdminTokenRejected()).toBe(false);
	});

	it("drops the token and reloads when the rejected request carried it", () => {
		stubStorage();
		setAdminToken("abc123");
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });

		handleUnauthorized(true);

		expect(getAdminToken()).toBeNull();
		expect(reload).toHaveBeenCalledTimes(1);
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-003)
	it("flags a rejected token so the gate can explain the reload", () => {
		stubStorage();
		const session = stubSession();
		setAdminToken("abc123");
		vi.stubGlobal("location", { reload: vi.fn() });

		handleUnauthorized(true);

		expect(session.get("kinhive.adminTokenRejected")).toBe("1");
	});

	it("consumes the rejection notice exactly once", () => {
		stubSession();

		markAdminTokenRejected();

		expect(consumeAdminTokenRejected()).toBe(true);
		expect(consumeAdminTokenRejected()).toBe(false);
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-002)
	it("does not reload on a credential-free 401", () => {
		stubStorage();
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });

		handleUnauthorized(false);

		expect(reload).not.toHaveBeenCalled();
	});
});
