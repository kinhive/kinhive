// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import { t } from "../../i18n/index.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { AdminTokenGate } from "../AdminTokenGate.tsrx";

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

function stubStorages() {
	const local = memoryStorage();
	const session = memoryStorage();
	vi.stubGlobal("localStorage", local.storage);
	vi.stubGlobal("sessionStorage", session.storage);
	return { local: local.store, session: session.store };
}

function stubReload() {
	const reload = vi.fn();
	vi.stubGlobal("location", { reload });
	return reload;
}

function mountGate(): HTMLElement {
	const target = document.createElement("div");
	document.body.appendChild(target);
	mountComponent(AdminTokenGate, { target, props: {} });
	return target;
}

function tokenInput(target: HTMLElement): HTMLInputElement {
	const input = target.querySelector<HTMLInputElement>("input");
	if (!input) {
		throw new Error("token input not rendered");
	}
	return input;
}

function gateForm(target: HTMLElement): HTMLFormElement {
	const form = target.querySelector("form");
	if (!form) {
		throw new Error("token form not rendered");
	}
	return form;
}

function typeToken(input: HTMLInputElement, value: string) {
	input.value = value;
	input.dispatchEvent(new Event("input", { bubbles: true }));
}

describe("AdminTokenGate", () => {
	afterEach(() => {
		document.body.innerHTML = "";
		vi.unstubAllGlobals();
	});

	it("keeps the token field and its action in one form, so Enter submits", () => {
		stubStorages();
		stubReload();
		const target = mountGate();

		const input = tokenInput(target);
		const form = gateForm(target);

		expect(form.contains(input)).toBe(true);
		expect(form.querySelector('button[type="submit"]')?.textContent).toContain(
			t("admin.unlock"),
		);
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-003)
	it("unlocks on the form submit that Enter triggers", () => {
		const { local } = stubStorages();
		const reload = stubReload();
		const target = mountGate();

		typeToken(tokenInput(target), "  abc123  ");
		gateForm(target).requestSubmit();

		expect(local.get("kinhive.adminToken")).toBe("abc123");
		expect(reload).toHaveBeenCalledTimes(1);
	});

	it("unlocks through the button", () => {
		const { local } = stubStorages();
		const reload = stubReload();
		const target = mountGate();
		const button = target.querySelector("button");
		if (!button) {
			throw new Error("unlock button not rendered");
		}

		typeToken(tokenInput(target), "abc123");
		button.dispatchEvent(new MouseEvent("click", { bubbles: true }));

		expect(local.get("kinhive.adminToken")).toBe("abc123");
		expect(reload).toHaveBeenCalledTimes(1);
	});

	it("ignores a submit when the field is blank", () => {
		const { local } = stubStorages();
		const reload = stubReload();
		const target = mountGate();

		typeToken(tokenInput(target), "   ");
		gateForm(target).requestSubmit();

		expect(local.has("kinhive.adminToken")).toBe(false);
		expect(reload).not.toHaveBeenCalled();
	});

	// Spec: specs/web-infrastructure.md § "Probe-First Auth Gate" (WEBGATE-003)
	it("explains a rejected token and clears the notice", () => {
		const { session } = stubStorages();
		stubReload();
		session.set("kinhive.adminTokenRejected", "1");

		const target = mountGate();

		expect(target.querySelector('[role="alert"]')?.textContent).toContain(
			t("admin.rejected"),
		);
		expect(session.has("kinhive.adminTokenRejected")).toBe(false);
	});

	it("renders no notice on a clean boot", () => {
		stubStorages();
		stubReload();

		const target = mountGate();

		expect(target.querySelector('[role="alert"]')).toBeNull();
	});
});
