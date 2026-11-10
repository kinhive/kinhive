// User-facing labels shipped by the product (Polish). Table rows of the
// terminology dictionary carry the Polish wording verbatim; every other key
// carries its English text over unchanged (it has no dictionary row).
import type { Dictionary } from "./en.mts";

export const pl: Dictionary = {
	"app.title": "Kinhive",
	"app.loading": "Loading...",
	"app.menu": "Menu",

	"nav.overview": "Przegląd",
	"nav.folders": "Moje foldery",
	"nav.shared": "Udostępnione mi",
	"nav.links": "Zaproszenia",
	"nav.people": "Osoby z dostępem",
	"nav.settings": "Lokalizacje",
	"nav.group.folders": "Foldery",
	"nav.group.access": "Dostęp",
	"nav.group.settings": "Ustawienia",

	"action.shareFolder": "Udostępnij folder",
	"action.addFromLink": "Dodaj z linku",
	"action.add": "Dodaj",
	"action.choose": "Wybierz…",
	"action.cancel": "Cancel",

	"share.title": "Udostępnij folder",
	"share.submit": "Udostępnij",
	"share.creating": "Creating...",
	"share.namePlaceholder": "Project docs",
	"share.pathPlaceholder": "/data/shared/docs",
	"share.pathRequired": "Local directory is required.",

	"join.title": "Dodaj folder z linku",
	"join.submit": "Dodaj",
	"join.adding": "Adding...",
	"join.invitePlaceholder": "Paste invite link",
	"join.pathPlaceholder": "/data/sync/incoming",

	"field.name": "Nazwa",
	"field.localPath": "Folder na tym urządzeniu",
	"field.inviteLink": "Link zaproszenia",
	"field.suggested": "Sugerowane lokalizacje",

	"folder.invite": "Zaproś",
	"folder.details": "Szczegóły",

	"access.edit": "Może edytować",
	"access.view": "Tylko podgląd",

	"reuse.single": "Single-use",
	"reuse.reusable": "Reusable",
	"reuse.reusableUnlimited": "Reusable (unlimited)",
	"reuse.limited": "Limited uses",

	"links.title": "Aktywne zaproszenia",
	"links.disable": "Wyłącz link",
	"links.status.active": "Aktywny",
	"links.status.used": "Wykorzystany",
	"links.status.off": "Wyłączony",
	"links.emptyTitle": "No active outgoing links",
	"links.emptyBody":
		"Open a folder and choose {invite} to create a view or edit link. Generated links will appear here until disabled or expired.",
	"links.viewOnlyLink": "View-only link",
	"links.editLink": "Edit link",
	"links.folder": "Folder:",
	"links.policy.maxUses": "max {max} uses",
	"links.policy.reusable": "reusable",
	"links.uses": "Uses:",
	"links.expires": "Expires:",

	"people.revoke": "Odbierz dostęp",

	"device.this": "To urządzenie",
	"device.id": "ID urządzenia",
	"device.tech": "Szczegóły techniczne",

	"activity.title": "Activity",
	"activity.empty": "Nic się jeszcze nie wydarzyło.",

	"theme.toDark": "Przełącz na tryb ciemny",
	"theme.toLight": "Switch to light mode",

	"admin.title": "Admin Token Required",
	"admin.body":
		"The app is locked. Paste this device's admin token (admin.token in the data directory) to continue.",
	"admin.fieldLabel": "Admin token",
	"admin.placeholder": "admin token",
	"admin.unlock": "Unlock",
	"admin.rejected":
		"That token was rejected — check admin.token in the data directory and try again.",

	"command.title": "Command Palette",
	"command.placeholder": "Type a command...",
	"command.goTo": "Go to",

	"issue.title": "Create Link",
	"issue.folder": "Folder",
	"issue.selectFolder": "Select folder",
	"issue.accessLevel": "Access Level",
	"issue.reusePolicy": "Reuse Policy",
	"issue.maxUses": "Max Uses",
	"issue.expiresAt": "Expires At",
	"issue.creating": "Creating...",
	"issue.readOnlyEditError":
		"Cannot create an edit link: {path} is on read-only location {target}.",

	"details.title": "Folder details",
	"details.intro":
		"Invite people, tune link access, and monitor sync from one place.",
	"details.loading": "Loading folder sharing details...",
	"details.folderId": "Folder ID",
	"details.yourAccess": "Your access",
	"details.localDir": "Local directory",
	"details.noLocalDir": "No local directory recorded",
	"details.conflictsIntro": "Files that could not be synced automatically.",
	"details.conflictTimes": "Zapisano {created} · Zaktualizowano {updated}",
	"details.resolveAllLocal": "Resolve All — Keep Local",
	"details.resolveAllRemote": "Resolve All — Keep Remote",
	"details.keepLocal": "Keep Local",
	"details.keepRemote": "Keep Remote",
	"details.keepBoth": "Keep Both",
	"details.createLink": "Create invite link",
	"details.createLinkIntro":
		"Choose what this folder link allows before sharing it.",
	"details.reuse": "Reuse",
	"details.badgeUsesMax": "{count} uses max",
	"details.badgeExpires": "Expires {date}",
	"details.badgeNoExpiry": "No expiry",
	"details.useLimit": "Use limit",
	"details.expireLink": "Expire this link",
	"details.expiry": "Expiry",
	"details.creatingLink": "Creating link...",
	"details.createLinkButton": "Create link",
	"details.linkPlaceholder": "Your generated link will appear here.",
	"details.copyLink": "Copy link",
	"details.copyId": "Copy ID",
	"details.copied": "Copied",
	"details.removeFolder": "Remove folder",
	"details.removeConfirmTitle": "Remove folder?",
	"details.removeConfirmBody":
		"This will disable all active links for this folder. Files on disk will not be deleted.",
	"details.removeConfirmWarn": "This action cannot be undone.",
	"details.removing": "Removing...",
	"details.remove": "Remove",
	"details.purgeFolder": "Delete folder data",
	"details.purgeConfirmTitle": "Delete folder data?",
	"details.purgeConfirmBody":
		"This removes the folder from this device, deletes its synced files here and drops its local data. The owner and other devices are not affected.",
	"details.purgeConfirmWarn":
		"Synced files are deleted from this device. This action cannot be undone.",
	"details.purging": "Deleting...",
	"details.purge": "Delete data",

	"conflict.one": "sync conflict",
	"conflict.many": "sync conflicts",

	"overview.online": "Online",
	"overview.offline": "Brak połączenia",
	"overview.checking": "Sprawdzanie…",
	"overview.folders": "Foldery",
	"overview.pending": "Oczekujące",
	"overview.allFolders": "Wszystkie foldery",
	"overview.relay": "Relay",
	"overview.directOnly": "Direct only",
	"overview.addresses": "Known Addresses",
	"overview.watchers": "Active Watchers",
	"overview.fetching": "Fetching device status...",

	"peers.empty": "No one connected yet.",
	"peers.path": "Path:",
	"peers.direction": "Direction:",
	"peers.syncLabel": "Sync:",
	"peers.shareCount": "shares",
	"peers.manage": "Manage devices and people that can open this folder.",
	"peers.emptyTitle": "Only you have access",
	"peers.emptyBody":
		"Create a link below and share it with someone you trust. Joined people will appear here with their access level.",
	"peers.person": "Person",

	"sync.syncing": "Syncing",
	"sync.upToDate": "Up to date",
	"sync.needsAttention": "Needs attention",
	"sync.ready": "Ready",
	"sync.complete": "Sync complete",
	"sync.error": "Sync error",
	"sync.phase.discovering": "Scanning local files...",
	"sync.phase.fetching": "Fetching file list from other device...",
	"sync.phase.applying": "Applying changes...",
	"sync.items": "items",
	"sync.waiting": "Waiting for sync",
	"sync.waitingBody":
		"Sync status will appear here after this folder starts exchanging changes.",

	"conn.direct": "Direct connection",
	"conn.relay": "Relay connection",
	"conn.pending": "Connection pending",

	"dir.upload": "Sending changes",
	"dir.download": "Receiving changes",
	"dir.bidirectional": "Two-way sync",
	"dir.idle": "Idle",

	"storage.inspecting": "Inspecting storage...",
	"storage.empty": "No storage detected.",
	"storage.readOnly": "RO",
	"storage.readWrite": "RW",

	"settings.locations": "Lokalizacje",

	"shared.desc":
		"Folders you joined from someone else's invite link appear here.",
	"shared.emptyTitle": "No incoming folders yet",
	"shared.emptyBody":
		"Use {action} when someone sends you an invite link. Joined folders will show their local destination here.",
	"shared.folder": "Shared folder",
	"shared.localDest": "Local destination:",
	"shared.noDest": "choose a destination when joining",
	"shared.linkToken": "Link token",

	"list.emptyTitle": "No shared folders yet",
	"list.emptyBody":
		"Start by sharing a local folder from the top bar. Once a folder appears here, use its {invite} button to invite people and manage links.",

	"card.unnamed": "Unnamed Folder",
	"card.desc":
		"Manage people, access level, and invite links from this folder.",
	"card.root": "Root:",

	"quickSelect.select": "Select",

	"error.readOnlySource":
		"Cannot share from read-only location {target}. Choose a writable source directory.",
	"error.readOnlyTarget":
		"Cannot sync into read-only location {target}. Choose a writable destination.",
};
