export function isMacPlatform(): boolean {
	if (typeof navigator === "undefined") return false;
	return /Mac|iPhone|iPad|iPod/i.test(navigator.platform);
}

export function visibilityState(): DocumentVisibilityState {
	if (typeof document === "undefined") return "visible";
	return document.visibilityState;
}

export function onVisibilityChange(listener: () => void): () => void {
	if (typeof document === "undefined") {
		return () => {};
	}
	const handler = () => listener();
	document.addEventListener("visibilitychange", handler);
	return () => document.removeEventListener("visibilitychange", handler);
}

export function onGlobalKeydown(
	listener: (event: KeyboardEvent) => void,
): () => void {
	if (typeof window === "undefined") {
		return () => {};
	}
	window.addEventListener("keydown", listener);
	return () => window.removeEventListener("keydown", listener);
}

export function isCommandPaletteShortcut(event: KeyboardEvent): boolean {
	const key = event.key.toLowerCase();
	const primaryModifier = isMacPlatform() ? event.metaKey : event.ctrlKey;
	return primaryModifier && key === "k";
}
