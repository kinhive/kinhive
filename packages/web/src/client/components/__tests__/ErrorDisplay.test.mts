// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { mountComponent } from "../../testUtils/mountComponent.mts";
import { ErrorDisplay } from "../ErrorDisplay.tsrx";

// Spec: specs/ui-components.md § "Error Display"
describe("ErrorDisplay", () => {
	it("renders the error message", () => {
		const target = document.createElement("div");
		mountComponent(ErrorDisplay, {
			target,
			props: { error: "Something went wrong" },
		});
		expect(target.textContent).toContain("Something went wrong");
	});

	it("renders the warning icon", () => {
		const target = document.createElement("div");
		mountComponent(ErrorDisplay, {
			target,
			props: { error: "Test error" },
		});
		expect(target.textContent).toContain("⚠️");
	});
});
