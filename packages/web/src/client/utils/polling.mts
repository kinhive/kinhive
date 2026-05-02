import { onVisibilityChange, visibilityState } from "./platform.mts";

export interface PollingOptions {
	pauseWhenHidden?: boolean;
	jitterRatio?: number;
	backoffMultiplier?: number;
	maxBackoffMs?: number;
	onError?: (error: unknown) => void;
}

export function startPolling(
	task: () => void | Promise<void>,
	intervalMs: number,
	options: PollingOptions = {},
): () => void {
	const pauseWhenHidden = options.pauseWhenHidden ?? true;
	const jitterRatio = options.jitterRatio ?? 0.1;
	const backoffMultiplier = options.backoffMultiplier ?? 2;
	const maxBackoffMs = options.maxBackoffMs ?? 60_000;

	let stopped = false;
	let timeoutId: ReturnType<typeof setTimeout> | null = null;
	let currentInterval = intervalMs;

	const getJitteredInterval = (baseMs: number): number => {
		const jitter = Math.max(0, baseMs * jitterRatio);
		const offset = (Math.random() * 2 - 1) * jitter;
		return Math.max(250, Math.round(baseMs + offset));
	};

	const schedule = (delayMs: number) => {
		if (stopped) return;
		if (timeoutId) clearTimeout(timeoutId);
		timeoutId = setTimeout(runOnce, delayMs);
	};

	const shouldPause = (): boolean => {
		if (!pauseWhenHidden) return false;
		if (typeof navigator !== "undefined" && navigator.webdriver) {
			return false;
		}
		return visibilityState() === "hidden";
	};

	const runOnce = async () => {
		if (stopped) return;

		if (shouldPause()) {
			schedule(intervalMs);
			return;
		}

		try {
			await task();
			currentInterval = intervalMs;
		} catch (error) {
			options.onError?.(error);
			currentInterval = Math.min(
				maxBackoffMs,
				Math.max(intervalMs, Math.round(currentInterval * backoffMultiplier)),
			);
		}

		schedule(getJitteredInterval(currentInterval));
	};

	const handleVisibilityChange = () => {
		if (stopped) return;
		if (visibilityState() === "visible") {
			schedule(0);
		}
	};

	const stopVisibilityWatcher = onVisibilityChange(handleVisibilityChange);
	schedule(0);

	return () => {
		stopped = true;
		if (timeoutId) clearTimeout(timeoutId);
		stopVisibilityWatcher();
	};
}
