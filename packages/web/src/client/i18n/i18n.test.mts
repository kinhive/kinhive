import { describe, expect, it } from "vitest";
import { en, type DictionaryKey } from "./en.mts";
import { pl } from "./pl.mts";
import { t } from "./index.mts";

const TABLE_ROWS: Array<[DictionaryKey, string, string]> = [
	["nav.overview", "Overview", "Przegląd"],
	["nav.folders", "My folders", "Moje foldery"],
	["nav.shared", "Shared with me", "Udostępnione mi"],
	["nav.links", "Invites", "Zaproszenia"],
	["nav.people", "People with access", "Osoby z dostępem"],
	["nav.settings", "Settings", "Lokalizacje"],
	["nav.group.folders", "Folders", "Foldery"],
	["nav.group.access", "Access", "Dostęp"],
	["action.shareFolder", "Share folder", "Udostępnij folder"],
	["share.title", "Share folder", "Udostępnij folder"],
	["share.submit", "Share", "Udostępnij"],
	["action.addFromLink", "Add from link", "Dodaj z linku"],
	["join.title", "Add folder from link", "Dodaj folder z linku"],
	["join.submit", "Add", "Dodaj"],
	["field.name", "Name", "Nazwa"],
	["field.localPath", "Folder on this device", "Folder na tym urządzeniu"],
	["field.inviteLink", "Invite link", "Link zaproszenia"],
	["field.suggested", "Suggested locations", "Sugerowane lokalizacje"],
	["action.choose", "Choose…", "Wybierz…"],
	["folder.invite", "Invite", "Zaproś"],
	["folder.details", "Details", "Szczegóły"],
	["access.edit", "Can edit", "Może edytować"],
	["access.view", "View only", "Tylko podgląd"],
	["links.title", "Active invites", "Aktywne zaproszenia"],
	["links.disable", "Turn off link", "Wyłącz link"],
	["people.revoke", "Remove access", "Odbierz dostęp"],
	["device.this", "This device", "To urządzenie"],
	["device.id", "Device ID", "ID urządzenia"],
	["device.tech", "Technical details", "Szczegóły techniczne"],
	["settings.locations", "Locations", "Lokalizacje"],
	["overview.online", "Online", "Online"],
	["overview.offline", "Offline", "Brak połączenia"],
	["overview.checking", "Checking…", "Sprawdzanie…"],
	["overview.folders", "Folders", "Foldery"],
	["overview.pending", "Pending", "Oczekujące"],
	["overview.allFolders", "All folders", "Wszystkie foldery"],
	["activity.empty", "No activity yet.", "Nic się jeszcze nie wydarzyło."],
	["theme.toDark", "Switch to dark mode", "Przełącz na tryb ciemny"],
];

describe("i18n dictionary", () => {
	it("en and pl expose identical keys", () => {
		expect(Object.keys(pl).sort()).toEqual(Object.keys(en).sort());
	});

	it("keeps the terminology table wording exactly", () => {
		for (const [key, enValue, plValue] of TABLE_ROWS) {
			expect(en[key], `en ${key}`).toBe(enValue);
			expect(pl[key], `pl ${key}`).toBe(plValue);
		}
	});

	it("keeps Share and Join trigger, title and submit in one label family", () => {
		for (const [trigger, title, submit] of [
			[t("action.shareFolder"), t("share.title"), t("share.submit")],
			[t("action.addFromLink"), t("join.title"), t("join.submit")],
		]) {
			expect(title.startsWith(submit), `${title} / ${submit}`).toBe(true);
			expect(trigger.startsWith(submit), `${trigger} / ${submit}`).toBe(true);
		}
	});

	it("never exposes ticket, peer, node, entitlement or mount wording", () => {
		const banned = /\b(ticket|peer|node|entitlement|mount)\b/i;
		for (const [key, value] of [...Object.entries(en), ...Object.entries(pl)]) {
			expect(banned.test(value), `${key}: ${value}`).toBe(false);
		}
	});

	it("keeps the invite status words on the fixed vocabulary", () => {
		const statuses = [
			t("links.status.active"),
			t("links.status.used"),
			t("links.status.off"),
		];
		expect(statuses).toEqual(["Aktywny", "Wykorzystany", "Wyłączony"]);
		expect(en["links.status.active"]).toBe("Active");
		expect(en["links.status.used"]).toBe("Used");
		expect(en["links.status.off"]).toBe("Turned off");
	});
});
