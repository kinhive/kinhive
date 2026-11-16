// User-facing labels in English. Keys follow the terminology dictionary of
// .github/instructions/web.instructions.md § UI Terminology; Polish
// product labels live in pl.mts and ship active (see i18n/index.mts). Every key
// has a Polish translation there.
export const en = {
	"app.title": "Kinhive",
	"app.loading": "Loading...",
	"app.menu": "Menu",

	// Accessible names for icon-only controls.
	"a11y.close": "Close",

	"nav.overview": "Overview",
	"nav.folders": "My folders",
	"nav.shared": "Shared with me",
	"nav.links": "Invites",
	"nav.people": "People with access",
	"nav.network": "Network",
	"nav.settings": "Settings",
	"nav.group.folders": "Folders",
	"nav.group.access": "Access",
	"nav.group.settings": "Settings",

	"action.shareFolder": "Share folder",
	"action.addFromLink": "Add from link",
	"action.add": "Add",
	"action.choose": "Choose…",
	"action.cancel": "Cancel",

	"share.title": "Share folder",
	"share.submit": "Share",
	"share.creating": "Creating...",
	"share.namePlaceholder": "Project docs",
	"share.pathPlaceholder": "/data/shared/docs",
	"share.pathRequired": "Local directory is required.",
	"share.autoGrantTo": "These devices get access automatically:",

	"join.title": "Add folder from link",
	"join.submit": "Add",
	"join.adding": "Adding...",
	"join.invitePlaceholder": "Paste invite link",
	"join.pathPlaceholder": "/data/sync/incoming",
	"join.linkValidUntil": "Link valid until {date}",
	"join.linkExpired": "This link expired on {date}",

	"field.name": "Name",
	"field.localPath": "Folder on this device",
	"field.inviteLink": "Invite link",
	"field.suggested": "Suggested locations",

	"folder.invite": "Invite",
	"folder.details": "Details",

	"access.edit": "Can edit",
	"access.view": "View only",

	"reuse.single": "Single-use",
	"reuse.reusable": "Reusable",
	"reuse.reusableUnlimited": "Reusable (unlimited)",
	"reuse.limited": "Limited uses",

	"links.title": "Active invites",
	"links.disable": "Turn off link",
	"links.status.active": "Active",
	"links.status.used": "Used",
	"links.status.off": "Turned off",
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

	"people.revoke": "Remove access",
	"people.revokeScope":
		"The other device is not notified and keeps the files it already synced.",

	"device.this": "This device",
	"device.id": "Device ID",
	"device.tech": "Technical details",

	"activity.title": "Activity",
	"activity.empty": "No activity yet.",

	"theme.toDark": "Switch to dark mode",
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
	"details.conflictTimes": "Recorded {created} · Updated {updated}",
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
	"details.badgeLinkExpires": "Link until {date}",
	"details.badgeAccessExpires": "Access until {date}",
	"details.badgeNoAccessTerm": "No access term",
	"details.useLimit": "Use limit",
	"details.linkLifetime": "Link valid for",
	"details.linkTtlHours": "{count} h",
	"details.accessLifetime": "Access valid for",
	"details.noAccessTerm": "No term",
	"details.linkOutlivesAccess": "The link cannot outlive the access it grants",
	"details.invites": "Invites",
	"details.noInvites": "No invites yet.",
	"details.inviteCreated": "Created {date}",
	"details.inviteLinkExpires": "Link until {date}",
	"details.inviteAccessExpires": "Access until {date}",
	"details.revokeInvite": "Revoke invite",
	"details.revokeAccess": "Revoke access",
	"details.creatingLink": "Creating link...",
	"details.createLinkButton": "Create link",
	"details.linkPlaceholder": "Your generated link will appear here.",
	"details.copyLink": "Copy link",
	"details.copyId": "Copy ID",
	"details.copied": "Copied",
	"details.removeFolder": "Remove folder",
	"details.removeConfirmTitle": "Remove folder?",
	"details.removeConfirmBody":
		"This disables all active links for this folder and deletes this device's copy of its data. Files on disk will not be deleted.",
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

	"selection.title": "Download selection",
	"selection.counts": "{selected} on disk · {excluded} left off",
	"selection.empty": "This folder's manifest is empty.",
	"selection.fileLabel": "Selection file",
	"selection.fileHint":
		"One rule per line. A tick writes the rule for you; editing here does the same thing.",
	"selection.save": "Save selection",
	"selection.saving": "Saving...",
	"selection.parseError": "This file does not parse, so nothing downloads",
	"selection.parseErrorHint":
		"Fix the line below or save a valid file. Until then the stored file is left untouched.",
	"selection.inherited": "via {rule}",
	"selection.toggleFolder": "Toggle {name}",
	"selection.toggleFile": "Toggle {name}",
	"selection.folder.whole": "Whole folder",
	"selection.folder.wholeHint":
		"Files added here later land on disk with no action.",
	"selection.folder.files": "{count} files only",
	"selection.folder.filesHint":
		"Exactly these files. A file published beside them stays off disk.",
	"selection.folder.exception": "{count} left off",
	"selection.folder.exceptionHint": "{size} stays off disk",
	"selection.folder.none": "Not mirrored",
	"selection.folder.noneHint": "Nothing below this folder downloads.",
	"selection.kind.mirrored": "On disk",
	"selection.kind.available": "Available",
	"selection.kind.freed": "Freed",
	"selection.saved":
		"Saved. {selected} paths start downloading, {deselected} stop.",
	"selection.savedPaths": "First paths: {paths}",
	"selection.publish.title": "Publish selection",
	"selection.publish.disabled":
		"Not available for this folder yet: the publish-side rules have no API.",
	"selection.download.disabled":
		"This folder is not mirrored here, so it has no download selection.",

	"conflict.one": "sync conflict",
	"conflict.many": "sync conflicts",

	"overview.online": "Online",
	"overview.offline": "Offline",
	"overview.checking": "Checking…",
	"overview.folders": "Folders",
	"overview.pending": "Pending",
	"overview.allFolders": "All folders",
	"overview.relay": "Relay",
	"overview.directOnly": "Direct only",
	"overview.addresses": "Known Addresses",
	"overview.watchers": "Active Watchers",
	"overview.fetching": "Fetching device status...",
	"overview.network": "Show network",
	"overview.freshTitle": "Start here",
	"overview.freshBody":
		"Share a folder from this device, or add a folder from someone else's invite link.",
	"overview.noDevices":
		"No other device is connected yet. Folders you share stay on this device until someone joins.",

	"attention.title": "Needs attention",
	"attention.syncError": "Sync failed",
	"attention.stalled": "Sync stopped making progress",
	"attention.invite": "An invite expires {date}",
	"attention.resolve": "Resolve",
	"attention.inspect": "Check",
	"attention.show": "Show",
	"attention.more": "{count} more",
	"attention.summary": "{count} need attention",
	"attention.folder": "Folder: {name}",

	"swarm.none": "No devices",
	"swarm.label":
		"{folder}: {devices} devices, {connected} connected, {direction}, {path}",
	"swarm.devices": "{count} devices",
	"swarm.connected": "{count} connected",

	"network.title": "Network",
	"network.intro":
		"Every folder with who it is shared with, which way data moves and when it last changed.",
	"network.folder": "Folder",
	"network.role": "Role",
	"network.role.owner": "Shared by me",
	"network.role.joined": "Joined",
	"network.devices": "Devices",
	"network.direction": "Direction",
	"network.sync": "Sync",
	"network.lastActivity": "Last activity",
	"network.empty": "No folders to show yet.",
	"network.expand": "Show details",
	"network.collapse": "Hide details",
	"network.noActivity": "No activity yet",
	"network.noDevices": "No devices",

	"degraded.banner":
		"Cannot reach this device. Showing the last known state from {time}.",
	"degraded.stale": "state from {time}",

	"peers.empty": "No one connected yet.",
	"peers.path": "Path:",
	"peers.direction": "Direction:",
	"peers.syncLabel": "Sync:",
	"peers.shareCount": "shares",
	"peers.manage": "Manage devices and people that can open this folder.",
	"peers.emptyTitle": "Only you have access",
	"peers.emptyBody":
		"Create a link below and share it with someone you trust. Joined people will appear here with their access level.",
	"peers.person": "Device",
	"peers.nameLabel": "Device name",
	"peers.nameEdit": "Rename",
	"peers.nameSave": "Save name",
	"peers.nameRequired": "Enter a name.",
	"peers.nameTooLong": "A name can be at most 64 characters.",
	"peers.trustSpaces": "Spaces with access:",
	"peers.includeInNewSpaces": "Include in new Spaces",
	"peers.bundle": "Bundle",
	"peers.creationDefault": "Creation default",
	"peers.revokeBundle": "Revoke bundle",
	"peers.singleGrant": "Single grant",
	"peers.trustBusy": "Saving...",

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

	"settings.locations": "Locations",

	"settings.diagnostics": "Diagnostics",
	"settings.diagnosticsBody":
		"Save one archive with this device's state and the errors it recorded, so a problem can be looked at without a call.",
	"settings.exportDiagnostics": "Export diagnostics",
	"settings.exportSaved": "Saved. Send the file along with your report.",
	"settings.exportFailed": "Could not save the file. Try again.",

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
} as const;

export type DictionaryKey = keyof typeof en;
export type Dictionary = Record<DictionaryKey, string>;
