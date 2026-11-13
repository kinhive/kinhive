import { describe, expect, it } from "vitest";

import type { ManifestPathRecord } from "../api-contracts.mts";
import {
	buildSelectionTree,
	toggleFileRule,
	toggleFolderRule,
} from "./selectionTree.mts";

function row(
	override: Partial<ManifestPathRecord> & { relativePath: string },
): ManifestPathRecord {
	return {
		kind: "available",
		selected: false,
		state: "none",
		rule: null,
		inherited: false,
		sizeBytes: null,
		...override,
	};
}

const WHOLE_MANIFEST: ManifestPathRecord[] = [
	row({
		relativePath: "photos/a.jpg",
		selected: true,
		state: "whole",
		rule: "+photos/",
		inherited: true,
		sizeBytes: 1024,
	}),
	row({
		relativePath: "photos/raw/b.cr3",
		selected: false,
		state: "excluded",
		rule: "-photos/raw/",
		sizeBytes: 48 * 1024 ** 3,
	}),
	row({ relativePath: "notes.txt", selected: false, state: "none" }),
];

/**
 * Spec: specs/ui-components.md § "Download Selection" [SELTREE-001, SELTREE-007]
 */
describe("buildSelectionTree", () => {
	it("reports a folder a directory rule covers as whole", () => {
		const tree = buildSelectionTree(WHOLE_MANIFEST);
		const photos = tree.folders.find((folder) => folder.path === "photos");
		expect(photos?.state).toBe("whole");
		expect(photos?.rule).toBe("+photos/");
		expect(photos?.selectedFiles).toBe(1);
		expect(photos?.excludedFiles).toBe(1);
	});

	it("reports the exception with the bytes it keeps off disk", () => {
		const tree = buildSelectionTree(WHOLE_MANIFEST);
		const raw = tree.folders.find((folder) => folder.path === "photos/raw");
		expect(raw?.state).toBe("exception");
		expect(raw?.rule).toBe("-photos/raw/");
		expect(raw?.excludedBytes).toBe(48 * 1024 ** 3);
	});

	it("reports individually ticked files as files only, not whole", () => {
		const tree = buildSelectionTree([
			row({
				relativePath: "photos/a.jpg",
				selected: true,
				state: "file",
				rule: "+photos/a.jpg",
			}),
			row({
				relativePath: "photos/b.jpg",
				selected: true,
				state: "file",
				rule: "+photos/b.jpg",
			}),
			row({ relativePath: "photos/c.jpg" }),
		]);
		const photos = tree.folders.find((folder) => folder.path === "photos");
		expect(photos?.state).toBe("files");
		expect(photos?.selectedFiles).toBe(2);
		expect(photos?.excludedFiles).toBe(1);
	});

	it("reports a folder with nothing selected as not mirrored", () => {
		const tree = buildSelectionTree([
			row({ relativePath: "archive/old.tar" }),
			row({ relativePath: "archive/older.tar" }),
		]);
		const archive = tree.folders.find((folder) => folder.path === "archive");
		expect(archive?.state).toBe("none");
		expect(archive?.selectedFiles).toBe(0);
	});

	it("orders every folder before its own children", () => {
		const tree = buildSelectionTree(WHOLE_MANIFEST);
		const paths = tree.rows.map(
			(entry) => entry.folder?.path ?? entry.file?.path,
		);
		const parent = paths.indexOf("photos");
		const child = paths.indexOf("photos/raw");
		const grandchild = paths.indexOf("photos/raw/b.cr3");
		expect(parent).toBeGreaterThanOrEqual(0);
		expect(child).toBeGreaterThan(parent);
		expect(grandchild).toBeGreaterThan(child);
	});

	it("renders a path with no size without inventing one", () => {
		const tree = buildSelectionTree(WHOLE_MANIFEST);
		const notes = tree.files.find((file) => file.path === "notes.txt");
		expect(notes?.sizeBytes).toBeNull();
	});
});

/**
 * Spec: specs/ui-components.md § "Download Selection" [SELTREE-002, SELTREE-003]
 */
describe("toggleFolderRule", () => {
	const tree = buildSelectionTree(WHOLE_MANIFEST);
	const photos = tree.folders.find((folder) => folder.path === "photos")!;
	const raw = tree.folders.find((folder) => folder.path === "photos/raw")!;

	it("writes one folder rule when a folder is ticked", () => {
		const next = toggleFolderRule("", { ...photos, state: "none" });
		expect(next.text).toBe("+ photos/\n");
	});

	it("writes an exception when a child of a whole folder is unticked", () => {
		// `photos/raw` is whole here because `+ photos/` covers it, so unticking
		// it must carve an exception rather than drop the parent rule.
		const inherited = buildSelectionTree([
			row({
				relativePath: "photos/a.jpg",
				selected: true,
				state: "whole",
				rule: "+photos/",
				inherited: true,
			}),
			row({
				relativePath: "photos/raw/b.cr3",
				selected: true,
				state: "whole",
				rule: "+photos/",
				inherited: true,
			}),
		]);
		const inheritedRaw = inherited.folders.find(
			(folder) => folder.path === "photos/raw",
		)!;
		expect(inheritedRaw.state).toBe("whole");
		const next = toggleFolderRule("+ photos/\n", inheritedRaw);
		expect(next.text).toBe("+ photos/\n- photos/raw/\n");
		expect(next.wroteException).toBe(true);
	});

	it("drops the exception rule when an exception is ticked back on", () => {
		const next = toggleFolderRule("+ photos/\n- photos/raw/\n", raw);
		expect(next.text).toBe("+ photos/\n");
		expect(next.wroteException).toBe(false);
	});

	it("ticks a files-only folder to whole rather than back to nothing", () => {
		const next = toggleFolderRule(
			"+ photos/a.jpg\n+ photos/b.jpg\n+ notes.txt\n",
			{ ...photos, state: "files" },
		);
		expect(next.text).toBe("+ notes.txt\n+ photos/\n");
	});

	it("leaves a sibling's rule alone when a folder is unticked", () => {
		const next = toggleFolderRule("+ docs/\n+ photos/\n", photos);
		expect(next.text).toBe("+ docs/\n");
	});
});

/**
 * Spec: specs/ui-components.md § "Download Selection" [SELTREE-003]
 */
describe("toggleFileRule", () => {
	const tree = buildSelectionTree(WHOLE_MANIFEST);
	const wholeFile = tree.files.find((file) => file.path === "photos/a.jpg")!;
	const loose = tree.files.find((file) => file.path === "notes.txt")!;

	it("writes one path rule per file when a file is ticked", () => {
		const next = toggleFileRule("", loose);
		expect(next.text).toBe("+ notes.txt\n");
	});

	it("writes an exception when a file under a whole folder is unticked", () => {
		const next = toggleFileRule("+ photos/\n", wholeFile);
		expect(next.text).toBe("+ photos/\n- photos/a.jpg\n");
		expect(next.wroteException).toBe(true);
	});

	it("removes only that file's rule when it is unticked", () => {
		const next = toggleFileRule("+ photos/a.jpg\n+ notes.txt\n", {
			...loose,
			selected: true,
			state: "file",
			rule: "+notes.txt",
		});
		expect(next.text).toBe("+ photos/a.jpg\n");
	});
});
