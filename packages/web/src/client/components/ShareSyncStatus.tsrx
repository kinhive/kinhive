import type { SyncProgress } from "../api-contracts.mts";

function phaseLabel(phase: string): string {
	switch (phase) {
		case "discovering-local-state":
			return "Scanning local files...";
		case "fetching-manifest":
			return "Fetching file list from other device...";
		case "applying-plan":
			return "Applying changes...";
		case "completed":
			return "Sync complete";
		case "error":
			return "Sync error";
		default:
			return phase;
	}
}

function progressPct(p: SyncProgress): number | null {
	if (p.totalItems != null && p.totalItems > 0) {
		return Math.round((p.processedItems / p.totalItems) * 100);
	}
	return null;
}

export component ShareSyncStatus(&{
	progress,
}: {
	progress: SyncProgress | null;
}) {
	if (progress) {
		const pct = progressPct(progress);
		const stateClass =
			progress.isError
				? "border-(--color-danger-border) bg-(--color-danger-bg)"
				: progress.phase === "completed"
					? "border-(--color-success-border) bg-(--color-success-bg)"
					: "border-(--color-modal-divider) bg-(--color-modal-subtle)";

		<div class={`border rounded-xl p-4 space-y-2 text-sm ${stateClass}`}>
			<div class="flex items-center justify-between gap-4">
				<span
					class={`font-medium ${
						progress.isError
							? "text-(--color-danger)"
							: progress.phase === "completed"
								? "text-(--color-success)"
								: "text-(--color-text-primary)"
					}`}
				>
					{phaseLabel(progress.phase)}
				</span>
				if (progress.totalItems != null) {
					<span class="text-(--color-text-secondary) text-xs tabular-nums">
						{`${progress.processedItems}/${progress.totalItems}`}
					</span>
				} else if (progress.processedItems > 0) {
					<span class="text-(--color-text-secondary) text-xs tabular-nums">
						{`${progress.processedItems} items`}
					</span>
				}
			</div>
			if (pct != null) {
				<div
					class="w-full bg-(--color-modal-inset) rounded-full h-1.5 overflow-hidden"
				>
					<div
						class={`h-full rounded-full transition-all ${
							progress.isError
								? "bg-(--color-danger)"
								: progress.phase === "completed"
									? "bg-(--color-success)"
									: "bg-(--color-accent)"
						}`}
						style={`width: ${pct}%`}
					/>
				</div>
			}
			if (progress.message) {
				<div class="text-(--color-text-secondary) text-xs">
					{progress.message}
				</div>
			}
		</div>
	}
}
