import { afterEach, describe, expect, it, vi } from "vitest";
import {
	clearAdminToken,
	getAdminToken,
	handleUnauthorized,
	hasAdminToken,
	setAdminToken,
} from "../adminToken.mts";

// Spec: specs/operator-auth.md § "Admin Token"
function stubStorage() {
	const store = new Map<string, string>();
	const storage = {
		getItem: (key: string) => store.get(key) ?? null,
		setItem: (key: string, value: string) => {
			store.set(key, value);
		},
		removeItem: (key: string) => {
			store.delete(key);
		},
	};
	vi.stubGlobal("localStorage", storage);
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
		expect(() => getAdminToken()).not.toThrow();
		expect(getAdminToken()).toBeNull();
		expect(() => setAdminToken("abc123")).not.toThrow();
		expect(() => clearAdminToken()).not.toThrow();
		expect(() => handleUnauthorized()).not.toThrow();
		expect(hasAdminToken()).toBe(false);
	});

	it("drops the token and reloads on unauthorized responses", () => {
		stubStorage();
		setAdminToken("abc123");
		const reload = vi.fn();
		vi.stubGlobal("location", { reload });

		handleUnauthorized();

		expect(getAdminToken()).toBeNull();
		expect(reload).toHaveBeenCalledTimes(1);
	});
});
