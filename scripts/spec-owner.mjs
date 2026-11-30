#!/usr/bin/env node
// Derived lookup: which spec section and statement IDs own a repo path.
//
// Parsed on every run, never stored:
//   - specs/*.md: a repo-relative path token naming a file is owned by the
//     section it appears in;
//   - Spec: citations in changed files (`/// Spec: <spec> § <heading> [IDS]`).
//
// Usage:
//   node scripts/spec-owner.mjs --staged
//   node scripts/spec-owner.mjs --list-unowned <rev-range>
//   node scripts/spec-owner.mjs --self-test

import { execFileSync } from "node:child_process";
import {
	existsSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	readFileSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const GATED =
	/^(packages\/(backend|web|protocol)\/src\/|packages\/(backend|protocol)\/tests\/|tests\/e2e\/)/;
const GATED_DIRS = [
	"packages/backend/src",
	"packages/web/src",
	"packages/protocol/src",
	"packages/backend/tests",
	"packages/protocol/tests",
	"tests/e2e",
];
const PATH_TOKEN =
	/(?:packages|tests)\/[A-Za-z0-9_./-]*[A-Za-z0-9_-]\.[A-Za-z0-9]+/g;
const HEADING = /^#{2,4}\s+(.+?)\s*$/;
const DEFINED_ID = /\*\*([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-[0-9]{2,4})\b/g;
const ID_TOKEN = /\b[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-[0-9]{2,4}\b/g;
const CITATION =
	/^\s*\/\/[/!]?\s*Spec:\s*(specs\/[A-Za-z0-9_./-]+\.md)\s*§\s*"([^"]*)"\s*(?:\[([^\]]*)\]|\(([^)]*)\))?/;

function git(root, args) {
	return execFileSync("git", args, { cwd: root, encoding: "utf8" });
}

function compare(a, b) {
	return a < b ? -1 : a > b ? 1 : 0;
}

function readText(path) {
	try {
		return readFileSync(path, "utf8");
	} catch {
		return "";
	}
}

// Sections of one spec file: heading, statement IDs defined in it, and the
// repo-relative file paths it names.
function specSections(text) {
	const sections = [];
	let current = null;
	let fence = false;
	for (const line of text.split("\n")) {
		if (/^\s*```/.test(line)) {
			fence = !fence;
			continue;
		}
		if (fence) continue;
		const heading = HEADING.exec(line);
		if (heading) {
			current = {
				heading: heading[1].replace(/^§\s*/, ""),
				ids: new Set(),
				paths: new Set(),
			};
			sections.push(current);
			continue;
		}
		if (!current) continue;
		for (const match of line.matchAll(DEFINED_ID)) current.ids.add(match[1]);
		for (const match of line.matchAll(PATH_TOKEN)) current.paths.add(match[0]);
	}
	return sections;
}

function readSpecIndex(root) {
	const byFile = new Map();
	const sectionIds = new Map();
	const dir = join(root, "specs");
	if (!existsSync(dir)) return { byFile, sectionIds };
	for (const name of readdirSync(dir)
		.filter((file) => file.endsWith(".md"))
		.sort(compare)) {
		// The audit procedure and findings log, not a behavior spec.
		if (name === "conformance-audit.md") continue;
		const spec = `specs/${name}`;
		for (const section of specSections(readText(join(dir, name)))) {
			const key = `${spec}\u0000${section.heading}`;
			sectionIds.set(key, section.ids);
			for (const path of section.paths) {
				if (!byFile.has(path)) byFile.set(path, new Map());
				const owners = byFile.get(path);
				if (!owners.has(key)) {
					owners.set(key, {
						spec,
						heading: section.heading,
						ids: new Set(),
					});
				}
				for (const id of section.ids) owners.get(key).ids.add(id);
			}
		}
	}
	return { byFile, sectionIds };
}

function citations(text) {
	const found = [];
	for (const line of text.split("\n")) {
		const match = CITATION.exec(line);
		if (!match) continue;
		const cited = [...(match[3] ?? match[4] ?? "").matchAll(ID_TOKEN)].map(
			(token) => token[0],
		);
		found.push({ spec: match[1], heading: match[2], ids: cited });
	}
	return found;
}

function ownersForFile(index, file, text) {
	const owners = new Map();
	const add = (spec, heading, ids) => {
		const key = `${spec}\u0000${heading}`;
		if (!owners.has(key)) {
			owners.set(key, { spec, heading, ids: new Set() });
		}
		for (const id of ids) owners.get(key).ids.add(id);
	};
	for (const owner of (index.byFile.get(file) ?? new Map()).values()) {
		add(owner.spec, owner.heading, owner.ids);
	}
	for (const citation of citations(text)) {
		const key = `${citation.spec}\u0000${citation.heading}`;
		add(
			citation.spec,
			citation.heading,
			citation.ids.length ? citation.ids : (index.sectionIds.get(key) ?? []),
		);
	}
	return [...owners.values()];
}

function resolveOwners(index, files, read) {
	const owners = new Map();
	for (const file of files) {
		for (const owner of ownersForFile(index, file, read(file))) {
			const key = `${owner.spec}\u0000${owner.heading}`;
			if (!owners.has(key)) {
				owners.set(key, {
					spec: owner.spec,
					heading: owner.heading,
					ids: new Set(),
				});
			}
			for (const id of owner.ids) owners.get(key).ids.add(id);
		}
	}
	return [...owners.values()].sort(
		(a, b) => compare(a.spec, b.spec) || compare(a.heading, b.heading),
	);
}

function render(owners, limit = 3) {
	return owners.slice(0, limit).map((owner) => {
		const ids = [...owner.ids].sort(compare);
		const suffix = ids.length ? ` [${ids.join(", ")}]` : "";
		return `Owning spec(s): ${owner.spec} § "${owner.heading}"${suffix}`;
	});
}

function selfTest() {
	const root = mkdtempSync(join(tmpdir(), "spec-owner-"));
	mkdirSync(join(root, "specs"), { recursive: true });
	mkdirSync(join(root, "packages/backend/src"), { recursive: true });
	mkdirSync(join(root, "packages/backend/tests"), { recursive: true });
	writeFileSync(
		join(root, "specs/demo.md"),
		[
			"# Spec: Demo",
			"",
			"## § Mapped Section",
			"",
			"- **DEMO-001 (MUST).** The mapped file does the thing.",
			"  Bound test: `packages/backend/src/mapped.rs`.",
			"",
			"## § Cited Section",
			"",
			"- **DEMO-002 (MUST).** The cited statement.",
			"",
		].join("\n"),
	);
	writeFileSync(join(root, "packages/backend/src/mapped.rs"), "");
	writeFileSync(join(root, "packages/backend/src/unmapped.rs"), "");
	writeFileSync(
		join(root, "packages/backend/tests/cited_test.rs"),
		`${["// Spec:", "specs/demo.md", `§ "Cited Section"`, "[DEMO-002]"].join(" ")}\n`,
	);

	const index = readSpecIndex(root);
	const read = (file) => readText(join(root, file));
	const expect = (spec, heading, ids) =>
		`Owning spec(s): ${spec}${" "}§ "${heading}"${ids ? ` [${ids}]` : ""}`;
	const cases = [
		[
			"mapped file resolves to its section",
			["packages/backend/src/mapped.rs"],
			[expect("specs/demo.md", "Mapped Section", "DEMO-001")],
		],
		["unmapped file stays silent", ["packages/backend/src/unmapped.rs"], []],
		[
			"citation names the cited section and IDs",
			["packages/backend/tests/cited_test.rs"],
			[expect("specs/demo.md", "Cited Section", "DEMO-002")],
		],
		[
			"owners come out sorted",
			[
				"packages/backend/src/mapped.rs",
				"packages/backend/tests/cited_test.rs",
			],
			[
				expect("specs/demo.md", "Cited Section", "DEMO-002"),
				expect("specs/demo.md", "Mapped Section", "DEMO-001"),
			],
		],
	];
	let ok = true;
	console.log("=== Spec Owner Self-Test ===");
	for (const [label, files, want] of cases) {
		const got = render(resolveOwners(index, files, read));
		const pass = JSON.stringify(got) === JSON.stringify(want);
		ok = ok && pass;
		console.log(`  ${pass ? "✓" : "✗"} ${label}`);
		if (!pass) {
			console.log(`    want: ${JSON.stringify(want)}`);
			console.log(`    got:  ${JSON.stringify(got)}`);
		}
	}
	console.log(ok ? "✓ self-test passed" : "✗ self-test failed");
	return ok;
}

function main(argv) {
	const mode = argv[0];
	if (mode === "--self-test") return selfTest() ? 0 : 1;
	if (mode !== "--staged" && mode !== "--list-unowned") {
		console.error(
			"usage: spec-owner.mjs --staged | --list-unowned <rev-range> | --self-test",
		);
		return 2;
	}
	const root = git(process.cwd(), ["rev-parse", "--show-toplevel"]).trim();
	const index = readSpecIndex(root);

	if (mode === "--staged") {
		const files = git(root, [
			"diff",
			"--cached",
			"--name-only",
			"--diff-filter=ACMR",
			"--no-renames",
		])
			.split("\n")
			.filter((file) => file && GATED.test(file))
			.sort(compare);
		const read = (file) => {
			try {
				return git(root, ["show", `:${file}`]);
			} catch {
				return "";
			}
		};
		for (const line of render(resolveOwners(index, files, read))) {
			console.log(line);
		}
		return 0;
	}

	const range = argv[1];
	if (!range) {
		console.error("usage: spec-owner.mjs --list-unowned <rev-range>");
		return 2;
	}
	const files = git(root, [
		"diff",
		"--name-only",
		"--no-renames",
		"--diff-filter=ACMR",
		range,
		"--",
		...GATED_DIRS,
	])
		.split("\n")
		.filter((file) => file && GATED.test(file))
		.sort(compare);
	const read = (file) => readText(join(root, file));
	for (const file of files) {
		if (ownersForFile(index, file, read(file)).length === 0) {
			console.log(file);
		}
	}
	return 0;
}

try {
	process.exitCode = main(process.argv.slice(2));
} catch (error) {
	console.error(`spec-owner: ${error.message}`);
	process.exitCode = 2;
}
