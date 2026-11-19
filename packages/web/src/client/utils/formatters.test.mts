import { describe, expect, it } from "vitest";
import { formatBytes } from "./formatters.mts";

// Spec: specs/web-infrastructure.md § "Byte Formatter"
describe("formatBytes", () => {
	it("formats zero bytes", () => {
		expect(formatBytes(0)).toBe("0 B");
	});

	it("formats bytes under 1 KiB", () => {
		expect(formatBytes(512)).toBe("512.00 B");
	});

	it("formats KiB/MiB/GiB boundaries", () => {
		expect(formatBytes(1024)).toBe("1.00 KiB");
		expect(formatBytes(1024 * 1024)).toBe("1.00 MiB");
		expect(formatBytes(1024 * 1024 * 1024)).toBe("1.00 GiB");
	});

	it("rounds to two decimal places", () => {
		expect(formatBytes(1536)).toBe("1.50 KiB");
		expect(formatBytes(1_572_864)).toBe("1.50 MiB");
	});

	it("formats fractional byte counts as bytes", () => {
		expect(formatBytes(0.5)).toBe("0.50 B");
	});

	it("formats TiB and PiB boundaries without falling off the unit table", () => {
		expect(formatBytes(1024 ** 4)).toBe("1.00 TiB");
		expect(formatBytes(1024 ** 5)).toBe("1.00 PiB");
		expect(formatBytes(1024 ** 6)).toBe("1024.00 PiB");
	});

	it("formats non-positive and non-finite input as zero bytes", () => {
		expect(formatBytes(-5)).toBe("0 B");
		expect(formatBytes(Number.NaN)).toBe("0 B");
		expect(formatBytes(Number.POSITIVE_INFINITY)).toBe("0 B");
	});
});
