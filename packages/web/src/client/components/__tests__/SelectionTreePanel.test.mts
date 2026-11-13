// @vitest-environment happy-dom
import { flushSync } from "ripple";
import { describe, expect, it, vi } from "vitest";

import type { ShareSelection } from "../../api-contracts.mts";
import { mountComponent } from "../../testUtils/mountComponent.mts";
import { t, tf } from "../../i18n/index.mts";
import { SelectionTreePanel } from "../SelectionTreePanel.tsrx";

function selection(overrides: Partial<ShareSelection> = {}): ShareSelection {
	return {
		shareId: "share-1",
		text: "+ photos/\n- photos/raw/\n",
		rules: [],
		excludedPaths: 2,
		selectedPaths: 1,
		manifest: [
			{
				relativePath: "photos/a.jpg",
				kind: "mirrored",
				selected: true,
				state: "whole",
				rule: "+photos/",
				inherited: true,
				sizeBytes: 2048,
			},
			{
				relativePath: "photos/raw/b.cr3",
				kind: "available",
				selected: false,
				state: "excluded",
				rule: "-photos/raw/",
				inherited: false,
				sizeBytes: 4096,
			},
			{
				relativePath: "notes.txt",
				kind: "available",
				selected: false,
				state: "none",
				rule: null,
				inherited: false,
				sizeBytes: null,
			},
		],
		error: null,
		...overrides,
	};
}

function mountPanel(
	overrides: Partial<ShareSelection> = {},
	draft = "+ photos/\n- photos/raw/\n",
	onDraftChange = vi.fn(),
	onSave = vi.fn(),
) {
	const target = document.createElement("div");
	mountComponent(SelectionTreePanel, {
		target,
		props: {
			selection: selection(overrides),
			draft,
			saving: false,
			onDraftChange,
			onSave,
		},
	});
	return { target, onDraftChange, onSave };
}

function folderRow(target: HTMLElement, path: string): HTMLElement {
	const rows = Array.from(
		target.querySelectorAll<HTMLElement>('[data-testid="SelectionFolderRow"]'),
	);
	const found = rows.find((row) =>
		row.textContent?.includes(`${path.split("/").at(-1)}/`),
	);
	if (!found) throw new Error(`no folder row for ${path}`);
	return found;
}

/**
 * Spec: specs/ui-components.md § "Download Selection" [SELTREE-001, SELTREE-002, SELTREE-003, SELTREE-006, SELTREE-007]
 */
describe("SelectionTreePanel", () => {
	it("renders a whole folder with what a tick means for later files", () => {
		const { target } = mountPanel();
		flushSync();
		const photos = folderRow(target, "photos");
		expect(photos.dataset.state).toBe("whole");
		expect(photos.textContent).toContain(t("selection.folder.whole"));
		expect(photos.textContent).toContain(t("selection.folder.wholeHint"));
	});

	it("renders an exception with the bytes it keeps off disk", () => {
		const { target } = mountPanel();
		flushSync();
		const raw = folderRow(target, "photos/raw");
		expect(raw.dataset.state).toBe("exception");
		expect(raw.textContent).toContain(
			tf("selection.folder.exceptionHint", { size: "4.00 KiB" }),
		);
	});

	it("renders a not-mirrored folder so the choice is distinguishable", () => {
		const { target } = mountPanel({
			manifest: [
				{
					relativePath: "archive/old.tar",
					kind: "available",
					selected: false,
					state: "none",
					rule: null,
					inherited: false,
					sizeBytes: null,
				},
			],
			text: "",
		});
		flushSync();
		const archive = folderRow(target, "archive");
		expect(archive.dataset.state).toBe("none");
		expect(archive.textContent).toContain(t("selection.folder.none"));
	});

	it("renders a files-only folder with its count and consequence", () => {
		const { target } = mountPanel({
			manifest: [
				{
					relativePath: "photos/a.jpg",
					kind: "available",
					selected: true,
					state: "file",
					rule: "+photos/a.jpg",
					inherited: false,
					sizeBytes: 1024,
				},
				{
					relativePath: "photos/b.jpg",
					kind: "available",
					selected: false,
					state: "none",
					rule: null,
					inherited: false,
					sizeBytes: null,
				},
			],
			text: "+ photos/a.jpg\n",
		});
		flushSync();
		const photos = folderRow(target, "photos");
		expect(photos.dataset.state).toBe("files");
		expect(photos.textContent).toContain(
			tf("selection.folder.files", { count: 1 }),
		);
		expect(photos.textContent).toContain(t("selection.folder.filesHint"));
	});

	it("writes a folder rule when a folder is ticked", () => {
		const { target, onDraftChange } = mountPanel(
			{
				manifest: [
					{
						relativePath: "photos/a.jpg",
						kind: "available",
						selected: false,
						state: "none",
						rule: null,
						inherited: false,
						sizeBytes: null,
					},
				],
				text: "",
			},
			"",
		);
		flushSync();
		const checkbox = folderRow(target, "photos").querySelector(
			'input[type="checkbox"]',
		) as HTMLInputElement;
		checkbox.click();
		expect(onDraftChange).toHaveBeenCalledWith("+ photos/\n");
	});

	it("writes one path rule per file when a loose file is ticked", () => {
		const { target, onDraftChange } = mountPanel({}, "");
		flushSync();
		const rows = Array.from(
			target.querySelectorAll<HTMLElement>('[data-testid="SelectionFileRow"]'),
		);
		const notes = rows.find((row) => row.textContent?.includes("notes.txt"))!;
		const checkbox = notes.querySelector(
			'input[type="checkbox"]',
		) as HTMLInputElement;
		checkbox.click();
		expect(onDraftChange).toHaveBeenCalledWith("+ notes.txt\n");
	});

	it("shows the parse error and disables saving", () => {
		const { target } = mountPanel({
			error:
				"line 2: expected `+` or `-` at the start of a rule, found `photos/`",
		});
		flushSync();
		const alert = target.querySelector('[data-testid="SelectionParseError"]');
		expect(alert?.textContent).toContain("line 2");
		const save = Array.from(target.querySelectorAll("button")).find(
			(button) => button.textContent?.trim() === t("selection.save"),
		) as HTMLButtonElement;
		expect(save.disabled).toBe(true);
	});

	it("renders a path with no size without inventing one", () => {
		const { target } = mountPanel();
		flushSync();
		const rows = Array.from(
			target.querySelectorAll<HTMLElement>('[data-testid="SelectionFileRow"]'),
		);
		const notes = rows.find((row) => row.textContent?.includes("notes.txt"))!;
		expect(notes.textContent).toContain(t("selection.kind.available"));
		expect(notes.textContent).not.toMatch(/\d+ (B|KiB|MiB|GiB|TiB)/);
	});

	it("marks an inherited row with the rule it inherits", () => {
		const { target } = mountPanel();
		flushSync();
		const rows = Array.from(
			target.querySelectorAll<HTMLElement>('[data-testid="SelectionFileRow"]'),
		);
		// The row label is the file's own name; the inherited rule is what
		// tells a reader it carries no rule of its own.
		const inherited = rows.find((row) => row.textContent?.includes("a.jpg"))!;
		expect(inherited.textContent).toContain(
			tf("selection.inherited", { rule: "+photos/" }),
		);
	});
});
