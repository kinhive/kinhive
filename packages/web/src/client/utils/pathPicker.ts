export interface PathPicker {
	pickPath(initialPath?: string): Promise<string | null>;
}

interface FileSystemDirectoryHandle {
	name: string;
	queryPermission?(options: { mode: "read" | "readwrite" }): Promise<string>;
	getFullPath?(): Promise<string>;
	getParent?(): Promise<FileSystemDirectoryHandle | null>;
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

/**
 * Try to use File System Access API with fallback to prompt.
 * Attempts to read the actual filesystem path from a DirectoryHandle.
 *
 * Note: File System Access API doesn't reliably provide full paths,
 * so we return the folder name and let backend validate.
 */
class HybridFileSystemPathPicker implements PathPicker {
	private promptPicker = new BrowserPromptPathPicker();

	async pickPath(initialPath?: string): Promise<string | null> {
		// Check if API is available
		if (!this.supportsFileSystemAccess()) {
			return this.promptPicker.pickPath(initialPath);
		}

		try {
			const showDirectoryPicker = (window as unknown as Record<string, unknown>)
				.showDirectoryPicker as
				| ((
						options?: Record<string, unknown>,
				  ) => Promise<FileSystemDirectoryHandle>)
				| undefined;

			if (!showDirectoryPicker) {
				return this.promptPicker.pickPath(initialPath);
			}

			const handle = await showDirectoryPicker();
			if (!handle) return null;

			// Try to get path via various methods
			const path = await this.getPathFromHandle(handle);
			return path || null;
		} catch (err) {
			const error = err as Error & { name?: string };
			// User cancelled or permission denied - use fallback
			if (error.name === "AbortError") return null;
			console.warn(
				"File System Access API failed, falling back to text input",
				error,
			);
			return this.promptPicker.pickPath(initialPath);
		}
	}

	private supportsFileSystemAccess(): boolean {
		if (typeof window === "undefined") return false;
		return "showDirectoryPicker" in window;
	}

	private async getPathFromHandle(
		handle: FileSystemDirectoryHandle,
	): Promise<string | null> {
		// Method 1: Try to get full path using internal API (Chrome/Edge specific)
		try {
			const getFullPath = (handle as unknown as Record<string, unknown>)
				.getFullPath as (() => Promise<string>) | undefined;
			if (getFullPath) {
				const path = await getFullPath();
				if (path) return path;
			}
		} catch {
			// Ignore and try next method
		}

		// Method 2: Try queryPermission to potentially get path info
		try {
			const queryPermission = handle.queryPermission;
			const permission = queryPermission
				? await queryPermission({ mode: "read" })
				: "granted";
			if (permission === "granted") {
				// Try to reconstruct path from handle name and parent traversal
				const path = await this.reconstructPath(handle);
				if (path) return path;
			}
		} catch {
			// Ignore and try next method
		}

		// Method 3: Return folder name as last resort
		// The backend will still need to validate this path
		return handle.name || null;
	}

	private async reconstructPath(
		handle: FileSystemDirectoryHandle,
	): Promise<string | null> {
		const pathParts: string[] = [];
		let currentHandle: FileSystemDirectoryHandle | null = handle;

		// Try to traverse up to root (max 20 levels to prevent infinite loops)
		for (let i = 0; i < 20; i++) {
			if (!currentHandle) break;
			pathParts.unshift(currentHandle.name);

			try {
				// Try to get parent
				const getParent = (currentHandle as unknown as Record<string, unknown>)
					.getParent as
					| (() => Promise<FileSystemDirectoryHandle | null>)
					| undefined;
				if (!getParent) break;

				const parent = await getParent();
				if (!parent || parent === currentHandle) break;
				currentHandle = parent;
			} catch {
				break;
			}
		}

		// Return reconstructed path
		const path = `/${pathParts.join("/")}`;
		return path.length > 1 ? path : null;
	}
}

export const pathPicker: PathPicker = new HybridFileSystemPathPicker();
