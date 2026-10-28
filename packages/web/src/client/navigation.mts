import type { WorkspaceTab } from "./types.mts";

export type NavItem = {
	id: WorkspaceTab;
	label: string;
	group?: string;
};

// Ordered tab list shared by the workspace navigation and the command palette.
// "Folders" and "Access" group the workspace tabs; the "Settings" group pins to
// the bottom of the navigation.
export const NAV_ITEMS: readonly NavItem[] = [
	{ id: "status", label: "Status" },
	{ id: "folders", label: "Folders", group: "Folders" },
	{ id: "links", label: "Links", group: "Access" },
	{ id: "shared", label: "Shared with me", group: "Folders" },
	{ id: "people", label: "People", group: "Access" },
	{ id: "storage", label: "Storage", group: "Settings" },
];
