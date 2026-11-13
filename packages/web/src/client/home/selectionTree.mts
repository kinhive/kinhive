import type { ManifestPathRecord } from "../api-contracts.mts";

/**
 * Derivation for the download-selection tree.
 *
 * The backend answers one row per manifest path with the state the effective
 * selection puts it in. That is a flat list; a tree needs the folders the
 * manifest implies and, per folder, the states the surface has to express.
 * Everything here is derived from the rows — the tree keeps no state of its
 * own, so a rule written by hand and a rule written by the tree are the same
 * file.
 */

/** What a folder row says about everything below it. */
export type FolderState =
	/** A `+ folder/` rule covers it: later files land too. */
	| "whole"
	/** Every selected child carries its own `+ path` rule, nothing else. */
	| "files"
	/** Nothing below it is selected. */
	| "none"
	/** Selected children plus at least one `-` exception. */
	| "exception";

export interface FolderRow {
	/** Share-relative path of the folder itself, without a trailing slash. */
	path: string;
	/** Last segment, for the row label. */
	name: string;
	/** Nesting depth; 0 for a top-level folder. */
	depth: number;
	state: FolderState;
	/** Files below this folder that the selection downloads. */
	selectedFiles: number;
	/** Files below this folder the selection keeps off disk. */
	excludedFiles: number;
	/** Bytes below this folder the selection keeps off disk, when known. */
	excludedBytes: number;
	/** The rule that puts the folder in `whole` or `exception`. */
	rule: string | null;
	/** Whether the deciding rule named an ancestor rather than this folder. */
	inherited: boolean;
	/** The `+` rule of an ancestor that covers this folder, when one does. */
	wholeAncestorRule: string | null;
}

export interface FileRow {
	path: string;
	name: string;
	depth: number;
	selected: boolean;
	/** The rule that decided this file's state, written with its prefix. */
	rule: string | null;
	state: ManifestPathRecord["state"];
	kind: ManifestPathRecord["kind"];
	sizeBytes: number | null;
	inherited: boolean;
	/** The `+` rule of an ancestor that covers this file, when one does. */
	wholeAncestorRule: string | null;
}

export interface TreeRow {
	type: "folder" | "file";
	folder?: FolderRow;
	file?: FileRow;
}

export interface SelectionTree {
	folders: FolderRow[];
	files: FileRow[];
	rows: TreeRow[];
}

/** Every ancestor directory of a path, shallowest first. */
function ancestorsOf(path: string): string[] {
	const parts = path.split("/");
	const out: string[] = [];
	for (let i = 1; i < parts.length; i += 1) {
		out.push(parts.slice(0, i).join("/"));
	}
	return out;
}

function baseName(path: string): string {
	const index = path.lastIndexOf("/");
	return index === -1 ? path : path.slice(index + 1);
}

function parentOf(path: string): string {
	const index = path.lastIndexOf("/");
	return index === -1 ? "" : path.slice(0, index);
}

/**
 * Fold the flat manifest into folder rows and file rows, ordered so a folder
 * always precedes its children.
 *
 * A folder exists in the tree because the manifest has a path below it; the
 * manifest carries files only, so there is no empty-folder row to render.
 */
export function buildSelectionTree(
	manifest: ManifestPathRecord[],
): SelectionTree {
	const sorted = [...manifest].sort((a, b) =>
		a.relativePath.localeCompare(b.relativePath),
	);

	// The rule that makes a whole folder recursive names a directory, so its
	// pattern ends with `/`. A path inherits it only when the rule names a
	// strict ancestor: a folder's own `+ folder/` is not an ancestor rule.
	const wholeRuleFor = (path: string): string | null => {
		const own = `${path}/`;
		const match = sorted.find(
			(entry) =>
				entry.state === "whole" &&
				entry.rule != null &&
				entry.rule.startsWith("+") &&
				own.startsWith(entry.rule.slice(1)) &&
				entry.rule.slice(1) !== own,
		);
		return match?.rule ?? null;
	};

	const files: FileRow[] = sorted.map((entry) => ({
		path: entry.relativePath,
		name: baseName(entry.relativePath),
		depth: entry.relativePath.split("/").length - 1,
		selected: entry.selected,
		rule: entry.rule ?? null,
		state: entry.state,
		kind: entry.kind,
		sizeBytes: entry.sizeBytes ?? null,
		inherited: entry.inherited,
		wholeAncestorRule: entry.inherited ? (entry.rule ?? null) : null,
	}));

	const folderPaths = new Set<string>();
	for (const file of files) {
		for (const ancestor of ancestorsOf(file.path)) folderPaths.add(ancestor);
	}

	const folders: FolderRow[] = [...folderPaths]
		.sort((a, b) => a.localeCompare(b))
		.map((path) => {
			const below = files.filter((file) => file.path.startsWith(`${path}/`));
			const selected = below.filter((file) => file.selected);
			const excluded = below.filter((file) => !file.selected);
			const whole = below.find((file) => file.state === "whole");
			const exception = below.find((file) => file.state === "excluded");
			// An exception is a folder a `-` rule carves out of a whole parent,
			// so it stays an exception even when nothing below it is selected —
			// that is the difference between "I chose not to" and "I never saw it".
			const state: FolderState = whole
				? "whole"
				: exception
					? "exception"
					: selected.length > 0
						? "files"
						: "none";
			const rule =
				state === "whole"
					? (whole?.rule ?? null)
					: state === "exception"
						? (exception?.rule ?? null)
						: null;
			const inherited = state === "whole" ? (whole?.inherited ?? false) : false;
			return {
				path,
				name: baseName(path),
				depth: path.split("/").length - 1,
				state,
				selectedFiles: selected.length,
				excludedFiles: excluded.length,
				excludedBytes: excluded.reduce(
					(sum, file) => sum + (file.sizeBytes ?? 0),
					0,
				),
				rule,
				inherited,
				wholeAncestorRule: wholeRuleFor(path),
			};
		});

	const byFolder = new Map(folders.map((folder) => [folder.path, folder]));
	const filesByFolder = new Map<string, FileRow[]>();
	for (const file of files) {
		const parent = parentOf(file.path);
		const bucket = filesByFolder.get(parent) ?? [];
		bucket.push(file);
		filesByFolder.set(parent, bucket);
	}

	const rows: TreeRow[] = [];
	// Depth-first walk from the root so each folder row is followed by its own
	// rows before the next sibling.
	const walk = (prefix: string) => {
		for (const folder of folders) {
			if (parentOf(folder.path) !== prefix) continue;
			rows.push({ type: "folder", folder: byFolder.get(folder.path) });
			walk(folder.path);
		}
		for (const file of filesByFolder.get(prefix) ?? []) {
			rows.push({ type: "file", file });
		}
	};
	walk("");

	return { folders, files, rows };
}

/** Split selection text into its rule lines, dropping blanks. */
function ruleLines(text: string): string[] {
	return text.split("\n").filter((line) => line.trim() !== "");
}

function joinLines(lines: string[]): string {
	return lines.length === 0 ? "" : `${lines.join("\n")}\n`;
}

function patternOf(line: string): string | null {
	const trimmed = line.trim();
	if (!trimmed.startsWith("+") && !trimmed.startsWith("-")) return null;
	return trimmed.slice(1).trimStart();
}

function isIncludeFor(
	line: string,
	matches: (pattern: string) => boolean,
): boolean {
	const pattern = patternOf(line);
	return line.trim().startsWith("+") && pattern !== null && matches(pattern);
}

function isExcludeFor(
	line: string,
	matches: (pattern: string) => boolean,
): boolean {
	const pattern = patternOf(line);
	return line.trim().startsWith("-") && pattern !== null && matches(pattern);
}

/**
 * The selection text after ticking or unticking a folder row.
 *
 * The checkbox flips whole-folder and not-mirrored, nothing else: "files only"
 * is a different mode, reached by ticking the files themselves, so a folder in
 * that state ticks to whole rather than back to nothing.
 *
 * Unticking a folder a `+` ancestor covers writes a `- folder/` exception
 * instead of removing the ancestor's rule, because removing it would drop the
 * folder's siblings too.
 */
export function toggleFolderRule(
	text: string,
	folder: FolderRow,
): { text: string; wroteException: boolean } {
	const lines = ruleLines(text);
	const prefix = `${folder.path}/`;
	const namesFolder = (pattern: string) =>
		pattern === prefix || pattern === folder.path || pattern.startsWith(prefix);

	switch (folder.state) {
		case "whole": {
			if (folder.wholeAncestorRule !== null) {
				const kept = lines.filter((line) => !isExcludeFor(line, namesFolder));
				return {
					text: joinLines([...kept, `- ${prefix}`]),
					wroteException: true,
				};
			}
			const kept = lines.filter((line) => !isIncludeFor(line, namesFolder));
			return { text: joinLines(kept), wroteException: false };
		}
		case "exception": {
			// Ticking an exception back on means dropping the `-` rule, so the
			// ancestor's `+` covers the folder again.
			const kept = lines.filter((line) => !isExcludeFor(line, namesFolder));
			return { text: joinLines(kept), wroteException: false };
		}
		default: {
			const kept = lines.filter((line) => !isIncludeFor(line, namesFolder));
			return {
				text: joinLines([...kept, `+ ${prefix}`]),
				wroteException: false,
			};
		}
	}
}

/**
 * The selection text after ticking or unticking one file row.
 *
 * Ticking a file inside an unticked folder is the "files only" state: one
 * `+ path` rule per file, so a file published beside them stays off disk.
 * Unticking a file a whole-folder rule covers writes a `- path` exception.
 */
export function toggleFileRule(
	text: string,
	file: FileRow,
): { text: string; wroteException: boolean } {
	const lines = ruleLines(text);
	const namesFile = (pattern: string) => pattern === file.path;

	if (!file.selected) {
		const kept = lines.filter((line) => !isExcludeFor(line, namesFile));
		return {
			text: joinLines([...kept, `+ ${file.path}`]),
			wroteException: false,
		};
	}

	if (file.wholeAncestorRule !== null) {
		const kept = lines.filter((line) => !isExcludeFor(line, namesFile));
		return {
			text: joinLines([...kept, `- ${file.path}`]),
			wroteException: true,
		};
	}

	const kept = lines.filter((line) => !isIncludeFor(line, namesFile));
	return { text: joinLines(kept), wroteException: false };
}
