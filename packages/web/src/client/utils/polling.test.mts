import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

let currentVisibility: DocumentVisibilityState = "visible";
let visibilityListener: (() => void) | null = null;

vi.mock("./platform.mts", () => ({
	visibilityState: () => currentVisibility,
	onVisibilityChange: (listener: () => void) => {
		visibilityListener = listener;
		return () => {
			if (visibilityListener === listener) {
				visibilityListener = null;
			}
		};
	},
}));

import { startPolling } from "./polling.mts";

// Spec: specs/web-infrastructure.md § "Polling Utility"
describe("startPolling", () => {
	beforeEach(() => {
		vi.useFakeTimers();
		currentVisibility = "visible";
		visibilityListener = null;
	});

	afterEach(() => {
		vi.useRealTimers();
		vi.restoreAllMocks();
	});

	it("runs immediately and on subsequent intervals", async () => {
		const task = vi.fn(async () => {});
		const stop = startPolling(task, 1000, { jitterRatio: 0 });

		await vi.advanceTimersByTimeAsync(0);
		expect(task).toHaveBeenCalledTimes(1);

		await vi.advanceTimersByTimeAsync(1000);
		expect(task).toHaveBeenCalledTimes(2);

		stop();
	});

	it("backs off on errors and resets interval after success", async () => {
		const task = vi
			.fn<() => Promise<void>>()
			.mockRejectedValueOnce(new Error("first"))
			.mockRejectedValueOnce(new Error("second"))
			.mockResolvedValue(undefined);
		const onError = vi.fn();
		const stop = startPolling(task, 1000, {
			jitterRatio: 0,
			backoffMultiplier: 2,
			maxBackoffMs: 8000,
			onError,
		});

		await vi.advanceTimersByTimeAsync(0);
		expect(task).toHaveBeenCalledTimes(1);
		expect(onError).toHaveBeenCalledTimes(1);

		await vi.advanceTimersByTimeAsync(1999);
		expect(task).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(1);
		expect(task).toHaveBeenCalledTimes(2);
		expect(onError).toHaveBeenCalledTimes(2);

		await vi.advanceTimersByTimeAsync(3999);
		expect(task).toHaveBeenCalledTimes(2);
		await vi.advanceTimersByTimeAsync(1);
		expect(task).toHaveBeenCalledTimes(3);

		await vi.advanceTimersByTimeAsync(1000);
		expect(task).toHaveBeenCalledTimes(4);

		stop();
	});

	it("pauses while hidden and resumes when visible", async () => {
		currentVisibility = "hidden";
		const task = vi.fn(async () => {});
		const stop = startPolling(task, 1000, { jitterRatio: 0 });

		await vi.advanceTimersByTimeAsync(0);
		expect(task).not.toHaveBeenCalled();

		currentVisibility = "visible";
		visibilityListener?.();
		await vi.advanceTimersByTimeAsync(0);
		expect(task).toHaveBeenCalledTimes(1);

		stop();
	});
});
