import { t } from "./i18n/index.mts";
import type { WorkspaceTab } from "./types.mts";

export type NavItem = {
	id: WorkspaceTab;
	label: string;
	group?: string;
	pinned?: boolean;
};

// Ordered tab list shared by the workspace navigation and the command palette.
// Labels come from the terminology dictionary here and nowhere else.
// "Folders" and "Access" group the workspace tabs; the "Settings" group pins to
// the bottom of the navigation.
export const NAV_ITEMS: readonly NavItem[] = [
	{ id: "status", label: t("nav.overview") },
	{ id: "folders", label: t("nav.folders"), group: t("nav.group.folders") },
	{ id: "links", label: t("nav.links"), group: t("nav.group.access") },
	{ id: "shared", label: t("nav.shared"), group: t("nav.group.folders") },
	{ id: "people", label: t("nav.people"), group: t("nav.group.access") },
	{ id: "network", label: t("nav.network"), group: t("nav.group.access") },
	{
		id: "storage",
		label: t("nav.settings"),
		group: t("nav.group.settings"),
		pinned: true,
	},
];
