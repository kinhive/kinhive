export interface PathPicker {
	pickPath(initialPath?: string): Promise<string | null>;
}

class BrowserPromptPathPicker implements PathPicker {
	async pickPath(initialPath?: string): Promise<string | null> {
		if (typeof window === "undefined") return null;
		const suggested =
			initialPath && initialPath.trim().length > 0
				? initialPath
				: "/data/shared";
		const selected = window.prompt("Enter a local path", suggested);
		if (!selected) return null;
		const trimmed = selected.trim();
		return trimmed.length > 0 ? trimmed : null;
	}
}

export const pathPicker: PathPicker = new BrowserPromptPathPicker();
