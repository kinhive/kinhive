import { describe, expect, it } from "vitest";
import { formatBytes } from "./formatters.mts";

// Spec: specs/web-infrastructure.md § "Byte Formatter"
describe("formatBytes", () => {
	it("formats zero bytes", () => {
		expect(formatBytes(0)).toBe("0 B");
	});

	it("formats bytes under 1KB", () => {
		expect(formatBytes(512)).toBe("512.00 B");
	});

	it("formats KB/MB/GB boundaries", () => {
		expect(formatBytes(1024)).toBe("1.00 KB");
		expect(formatBytes(1024 * 1024)).toBe("1.00 MB");
		expect(formatBytes(1024 * 1024 * 1024)).toBe("1.00 GB");
	});

	it("rounds to two decimal places", () => {
		expect(formatBytes(1536)).toBe("1.50 KB");
		expect(formatBytes(1_572_864)).toBe("1.50 MB");
	});
});
