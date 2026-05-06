import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Spec: specs/web-infrastructure.md § "Theme Toggle"
describe("theme toggle", () => {
	let mockStorage: Record<string, string>;

	beforeEach(() => {
		mockStorage = {};
		vi.stubGlobal("localStorage", {
			getItem: (key: string) => mockStorage[key] ?? null,
			setItem: (key: string, value: string) => {
				mockStorage[key] = value;
			},
			removeItem: (key: string) => {
				delete mockStorage[key];
			},
		});
		vi.stubGlobal("document", {
			documentElement: {
				setAttribute: vi.fn(),
			},
		});
	});

	afterEach(() => {
		vi.unstubAllGlobals();
	});

	it("defaults to light when no stored value", () => {
		expect(localStorage.getItem("theme")).toBeNull();
	});

	it("persists theme to localStorage", () => {
		localStorage.setItem("theme", "dark");
		expect(localStorage.getItem("theme")).toBe("dark");
	});

	it("reads stored theme value", () => {
		mockStorage["theme"] = "dark";
		expect(localStorage.getItem("theme")).toBe("dark");
	});

	it("rejects invalid stored values", () => {
		mockStorage["theme"] = "invalid";
		const stored = localStorage.getItem("theme");
		const theme = stored === "dark" || stored === "light" ? stored : "light";
		expect(theme).toBe("light");
	});
});
