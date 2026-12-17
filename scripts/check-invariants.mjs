#!/usr/bin/env node
// scripts/check-invariants.mjs
//
// specs/invariants.md is the one index of every invariant the living specs
// define: one row per statement, with a link to its full text and the tests
// that bind it. This script generates that index and gates it.
//
// What an invariant IS belongs to scripts/check-spec-ids.sh: a statement is
// defined where a bold span starts with its ID (`**AUTH-001.**`,
// `**WEBHOST-001 (MUST).**`). The definition set is read from
// `check-spec-ids.sh --emit-defs`, never re-derived here, so the index cannot
// drift from the gate's own notion of a statement ID.
//
// Checks, each of which fails the gate:
//   completeness  every defined ID has a row, and every row names a defined ID
//   ownership     a row's spec file and anchor are the file and section the ID
//                 is defined in
//   bound tests   every test named in a row exists in the tree, and every
//                 `Spec:` citation in a test file binds a test declaration —
//                 a Rust fn under `#[test]`/`#[tokio::test]`, or an `it`/`test`
//                 — never a helper fn. A citation in the file header binds
//                 every test declaration in that file, expanded into concrete
//                 `file::test_fn` names.
//   markers       `<!-- invariant: ID -->` sits at every definition, and only
//                 where a row exists
//   freshness     the committed index equals a regeneration (`--write`)
//
// The stated limit: a normative sentence written without a definition-form ID
// is invisible to this gate and to check-spec-ids.sh's default mode alike. The
// convention is recorded in docs/spdd-workflow-reference.md
// § "Living Spec Conventions".
//
// Usage:
//   node scripts/check-invariants.mjs              verify (exit 1 on a finding)
//   node scripts/check-invariants.mjs --write       regenerate index and markers
//   node scripts/check-invariants.mjs --self-test   prove both failure modes on a fixture

import { execFileSync } from "node:child_process";
import {
	existsSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	readdirSync,
	writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const SCRIPT_DIR = dirname(new URL(import.meta.url).pathname);
const REPO_ROOT = resolve(SCRIPT_DIR, "..");
const INDEX_FILE = "specs/invariants.md";
const ANALYSIS =
	"spdd/analysis/GGQPA-XXX-202610300057-[Analysis]-iroh-stack-consolidation.md";
// The audit procedure is a findings log, not a behavior spec: every ID it
// carries is a citation. Same exclusion check-spec-ids.sh applies.
const EXCLUDED_SPECS = new Set(["conformance-audit.md", "invariants.md"]);
const MARKER =
	/<!--\s*invariant:\s*([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-[0-9]{2,4})\s*-->/g;
const DEFINED_ID = /\*\*([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-[0-9]{2,4})\b/;
const ID_TOKEN = /\b[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-[0-9]{2,4}\b/g;
const CITATION =
	/Spec:\s*(specs\/[A-Za-z0-9_./-]+\.md)\s*§\s*"([^"]*)"\s*(.*)$/;
const RUST_FN =
	/^\s*(?:pub\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([a-z_][a-z0-9_]*)/;
const TS_TEST = /^\s*(?:it|test)(?:\.\w+)?\(\s*(["'`])((?:(?!\1).)+)\1/;
const HEADING = /^(#{1,6})\s+(.+?)\s*$/;

function read(root, rel) {
	return readFileSync(join(root, rel), "utf8");
}

function allSpecFiles(root) {
	return readdirSync(join(root, "specs"))
		.filter((f) => f.endsWith(".md"))
		.sort()
		.map((f) => `specs/${f}`);
}

function specFiles(root) {
	return readdirSync(join(root, "specs"))
		.filter((f) => f.endsWith(".md") && !EXCLUDED_SPECS.has(f))
		.sort()
		.map((f) => `specs/${f}`);
}

// GitHub's heading anchor: lower-case, drop everything that is not a letter,
// digit, mark or underscore, spaces to hyphens. Repeated headings in one file
// take a `-1`, `-2`, … suffix in document order. Checked against every heading
// in specs/ at the commit that added this file.
function slug(text) {
	return text
		.trim()
		.toLowerCase()
		.replace(/[^\p{L}\p{N}\p{M}_\- ]/gu, "")
		.replace(/ /g, "-");
}

// Per-file heading index: the anchor of each heading line, plus the heading a
// given line sits under.
function headingIndex(lines) {
	const anchors = new Map();
	const seen = new Map();
	const at = new Map();
	let current = "";
	for (let i = 0; i < lines.length; i++) {
		const m = HEADING.exec(lines[i]);
		if (m) {
			const text = m[2].replace(/^§\s*/, "");
			const base = slug(text);
			const n = seen.get(base) ?? 0;
			seen.set(base, n + 1);
			anchors.set(text, n === 0 ? base : `${base}-${n}`);
			current = text;
		}
		at.set(i + 1, current);
	}
	return { anchors, at };
}

// The statement block a definition line belongs to, rebuilt from the raw file:
// consecutive non-empty lines up to the next heading, list item, table row or
// fence. This mirrors how check-spec-ids.sh groups a paragraph for its own
// report; the definition set itself still comes from that gate, never from here.
function blockRange(lines, lineNumber) {
	const start = lineNumber - 1;
	let end = start;
	for (let i = start + 1; i < lines.length; i++) {
		const line = lines[i];
		if (line.trim() === "") break;
		if (/^\s*```/.test(line)) break;
		if (/^\s*#/.test(line)) break;
		if (/^\s*\|/.test(line)) break;
		if (/^\s*([-*]|[0-9]+\.)\s/.test(line)) break;
		end = i;
	}
	return [start, end];
}

function blockAt(lines, lineNumber) {
	const [start, end] = blockRange(lines, lineNumber);
	return lines
		.slice(start, end + 1)
		.join(" ")
		.replace(/\s+/g, " ");
}

// The statement after its bold ID span, cut at the first sentence that ends
// outside a code span. Returns the whole text when no such boundary exists.
function statement(text) {
	let s = text.replace(MARKER, "").trim();
	s = s.replace(/^(?:[-*]|\d+\.)\s+/, "");
	s = s.replace(/^\*\*[^*]+\*\*\s*/, "").trim();
	let span = false;
	for (let i = 0; i < s.length - 1; i++) {
		const c = s[i];
		if (c === "`") span = !span;
		if (span) continue;
		if (!".!?".includes(c)) continue;
		const rest = s.slice(i + 1);
		if (!/^\s+[A-Z`(*[]/.test(rest)) continue;
		const cut = s.slice(0, i + 1).trim();
		if (cut) return cut;
	}
	return s.trim();
}

// A backslash run directly before a pipe doubles, so the pipe's own escape is
// never escaped away: GFM reads a pipe as a delimiter when the run before it
// has even length.
function escapePipes(text) {
	return text.replace(/(\\*)\|/g, (_, run) => `${run}${run}\\|`);
}

function unescapePipes(text) {
	return text.replace(
		/(\\*)\|/g,
		(_, run) => `${"\\".repeat(run.length >> 1)}|`,
	);
}

// A markdown table cell: `&`, `<` and `>` would reach the renderer as markup,
// `|` would split the cell.
function cell(text) {
	return escapePipes(
		text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;"),
	);
}

function uncell(text) {
	return unescapePipes(text)
		.replace(/&lt;/g, "<")
		.replace(/&gt;/g, ">")
		.replace(/&amp;/g, "&");
}

// A code span whose fence is longer than any backtick run inside it, so a test
// name that itself quotes code (`shows `version (short-sha)` when …`) survives.
// Only `|` needs escaping inside a table cell, and GFM unescapes it there.
function codeSpan(text) {
	const runs = text.match(/`+/g) ?? [];
	const fence = "`".repeat(Math.max(0, ...runs.map((r) => r.length)) + 1);
	const body = escapePipes(text);
	const pad = body.startsWith("`") || body.endsWith("`") ? " " : "";
	return `${fence}${pad}${body}${pad}${fence}`;
}

// Definitions as check-spec-ids.sh sees them: `<id>\t<file>\t<line>`.
function emitDefs(root) {
	const out = execFileSync(
		"bash",
		[join(SCRIPT_DIR, "check-spec-ids.sh"), "--emit-defs"],
		{
			cwd: root,
			encoding: "utf8",
		},
	);
	const defs = [];
	for (const line of out.split("\n")) {
		const [id, file, ln] = line.split("\t");
		if (!id || !file || !ln) continue;
		defs.push({ id, file, line: Number(ln) });
	}
	return defs;
}

// A test attribute — `#[test]`, `#[tokio::test]`, with or without arguments —
// possibly stacked with others such as `#[ignore]`.
const RUST_ATTR = /^\s*#\[([^\]]*)\]\s*$/;
const RUST_TEST_ATTR = /^(?:[A-Za-z_]\w*::)*test\b/;

function isTestFile(file) {
	return (
		file.startsWith("packages/backend/tests/") ||
		file.startsWith("packages/protocol/tests/") ||
		/\.test\.(mts|ts)$/.test(file) ||
		/\.spec\.(mts|ts)$/.test(file) ||
		file.endsWith("/tests.rs")
	);
}

// A Rust `fn` declares a test when a test attribute sits on it or in the
// contiguous attribute run above it. A plain helper `fn` does not, so a
// citation next to one binds nothing.
function isTestFn(lines, index) {
	const beforeFn = lines[index].split(/\bfn\b/)[0];
	for (const m of beforeFn.matchAll(/#\[([^\]]*)\]/g)) {
		if (RUST_TEST_ATTR.test(m[1].trim())) return true;
	}
	for (let i = index - 1; i >= 0; i--) {
		const text = lines[i].trim();
		if (text === "" || text.startsWith("//")) continue;
		const attr = RUST_ATTR.exec(text);
		if (!attr) return false;
		if (RUST_TEST_ATTR.test(attr[1].trim())) return true;
	}
	return false;
}

// Which test a `Spec:` citation binds: the test declaration it documents, or —
// for a citation inside a test body — the declaration that owns it. Only a
// test declaration counts: a helper `fn` binds nothing, and its ID is reported
// instead of credited to the helper. File-header citations are expanded into
// every test in the file before this resolver runs.
function boundTest(lines, file, line) {
	const rust = file.endsWith(".rs");
	if (rust) {
		for (let i = line - 1; i < Math.min(line + 24, lines.length); i++) {
			const m = RUST_FN.exec(lines[i]);
			if (m && isTestFn(lines, i)) return m[1];
		}
		for (let i = line - 2; i >= Math.max(line - 80, 0); i--) {
			const m = RUST_FN.exec(lines[i]);
			if (m && isTestFn(lines, i)) return m[1];
		}
		return null;
	}
	for (let i = line - 1; i < Math.min(line + 24, lines.length); i++) {
		const m = TS_TEST.exec(lines[i]);
		if (m) return m[2];
	}
	for (let i = line - 2; i >= Math.max(line - 80, 0); i--) {
		const m = TS_TEST.exec(lines[i]);
		if (m) return m[2];
	}
	return null;
}

// Every test declaration in a file, in document order: a Rust `fn` under a test
// attribute, or a TS `it`/`test` call. Used only to expand a file-header
// citation; a helper `fn` is never part of the set.
function testDeclarations(lines, file) {
	const rust = file.endsWith(".rs");
	const names = [];
	for (let i = 0; i < lines.length; i++) {
		if (rust) {
			const m = RUST_FN.exec(lines[i]);
			if (m && isTestFn(lines, i)) names.push(m[1]);
		} else {
			const m = TS_TEST.exec(lines[i]);
			if (m) names.push(m[2]);
		}
	}
	return names;
}

// The declaration a citation documents when it sits in a comment or attribute
// block directly above one. Blank lines and comments are part of such a block;
// the first line of code must be the declaration, or nothing is attached.
function declarationBelow(lines, file, line) {
	const rust = file.endsWith(".rs");
	for (let i = line; i < Math.min(line + 32, lines.length); i++) {
		const text = lines[i].trim();
		if (text === "" || text.startsWith("//")) continue;
		if (rust && RUST_ATTR.test(text)) continue;
		const m = rust ? RUST_FN.exec(lines[i]) : TS_TEST.exec(lines[i]);
		if (!m) return null;
		return {
			name: rust ? m[1] : m[2],
			test: rust ? isTestFn(lines, i) : true,
		};
	}
	return null;
}

// A citation in the file's leading comment block — only blank lines and
// comments above it — is a header citation: it covers every test declaration
// in the file rather than the one below it.
function isFileHeader(lines, line) {
	for (let i = 0; i < line - 1; i++) {
		const text = lines[i].trim();
		if (
			text === "" ||
			text.startsWith("//") ||
			text.startsWith("/*") ||
			text.startsWith("*")
		)
			continue;
		return false;
	}
	return true;
}

// The names a citation binds, or the finding that explains why it binds none.
// A header citation expands to every test in its file, never to a helper; a
// citation below the header binds the declaration it documents and nothing
// else, so a helper `fn` is an error rather than a whole-file credit.
function citationTargets(lines, file, line) {
	if (isFileHeader(lines, line)) {
		const tests = testDeclarations(lines, file);
		return tests.length === 0
			? {
					finding:
						"in the file header, but the file declares no test — a header citation covers every test in its file, and this file has none",
				}
			: { tests };
	}
	const below = declarationBelow(lines, file, line);
	if (below && !below.test) {
		return {
			finding:
				"from a helper fn — a helper fn is never credited; cite the statement from a test or from the file header",
		};
	}
	const test = boundTest(lines, file, line);
	if (test) return { tests: [test] };
	return {
		finding:
			"but no test declaration owns the citation — a helper fn or a citation after the file header binds nothing",
	};
}

// Every `Spec:` citation in a test file that names at least one statement ID,
// credited to the test declaration that owns it. A citation outside a test
// file names its owning section instead (scripts/spec-owner.mjs) and binds no
// test. `files` overrides the git-grep discovery so the self-test can scan a
// fixture that is not a repository.
function collectCitations(root, files = null) {
	const records = [];
	if (files) {
		for (const file of files) {
			read(root, file)
				.split("\n")
				.forEach((text, i) => records.push(`${file}:${i + 1}:${text}`));
		}
	} else {
		try {
			records.push(
				...execFileSync(
					"git",
					["grep", "-n", "-E", "Spec:", "--", "packages", "tests"],
					{ cwd: root, encoding: "utf8" },
				).split("\n"),
			);
		} catch (error) {
			// `git grep` exits 1 with no match; anything else is a real failure.
			if (error.status !== 1) throw error;
		}
	}
	const cache = new Map();
	const readLines = (file) => {
		if (!cache.has(file)) cache.set(file, read(root, file).split("\n"));
		return cache.get(file);
	};
	const byId = new Map();
	const findings = [];
	for (const record of records) {
		const parts = record.split(":");
		if (parts.length < 3 || !/^\d+$/.test(parts[1])) continue;
		const [file, ln, ...rest] = parts;
		const m = CITATION.exec(rest.join(":"));
		if (!m) continue;
		const ids = m[3].match(ID_TOKEN);
		if (!ids || !isTestFile(file)) continue;
		const targets = citationTargets(readLines(file), file, Number(ln));
		if (targets.finding) {
			findings.push(
				`${file}:${ln} cites ${[...new Set(ids)].join(", ")} ${targets.finding}`,
			);
			continue;
		}
		for (const id of new Set(ids)) {
			if (!byId.has(id)) byId.set(id, new Set());
			for (const test of targets.tests) byId.get(id).add(`${file}::${test}`);
		}
	}
	return { byId, findings };
}

// P-CAP rules proposed by the R5 analysis: not normative until promoted into
// specs/, so they are indexed as proposals with the section that owns them.
function proposedRules(root) {
	const text = read(root, ANALYSIS);
	const lines = text.split("\n");
	const rules = [];
	let inSection = false;
	for (const line of lines) {
		if (/^###\s+5\.4\s/.test(line)) inSection = true;
		else if (inSection && /^###\s/.test(line)) inSection = false;
		if (!inSection) continue;
		const m = /^\|\s*(P-CAP-[0-9]{2})\s*\|\s*(.+?)\s*\|$/.exec(line);
		if (m) rules.push({ id: m[1], text: m[2] });
	}
	const { anchors } = headingIndex(lines);
	const heading = [...anchors.keys()].find((h) => /^5\.4\s/.test(h));
	if (!heading) throw new Error(`${ANALYSIS}: no § 5.4 heading`);
	return { rules, anchor: anchors.get(heading) };
}

// Invariants 1-3, quoted verbatim from the brief in the analysis § 1.2.
function briefInvariants(root) {
	const lines = read(root, ANALYSIS).split("\n");
	const items = [];
	let inSection = false;
	for (const line of lines) {
		if (/^###\s+1\.2\s/.test(line)) inSection = true;
		else if (inSection && /^###\s/.test(line)) inSection = false;
		if (!inSection) continue;
		const m = /^(\d+)\.\s+"(.+)"\s*$/.exec(line);
		if (m) items.push({ label: `Inv${m[1]}`, text: m[2] });
	}
	const { anchors } = headingIndex(lines);
	const heading = [...anchors.keys()].find((h) => /^1\.2\s/.test(h));
	if (!heading) throw new Error(`${ANALYSIS}: no § 1.2 heading`);
	return { items, anchor: anchors.get(heading) };
}

function analysisLink(anchor, text) {
	// specs/ sits one level below the repo root, so the analysis is `../spdd/…`.
	return `[${text}](../${encodeURI(ANALYSIS).replace(/#/g, "%23")}#${anchor})`;
}

function buildIndex(root) {
	const defs = emitDefs(root);
	if (defs.length === 0) {
		throw new Error(
			"check-spec-ids.sh --emit-defs returned no definitions; refusing to write an empty index",
		);
	}
	const { byId: citations, findings } = collectCitations(root);
	const byFile = new Map();
	for (const def of defs) {
		if (!byFile.has(def.file)) byFile.set(def.file, []);
		byFile.get(def.file).push(def);
	}

	const out = [];
	out.push("# Spec: Invariants");
	out.push("");
	out.push(
		"The one place that lists every invariant the living specs define, so a change can be",
	);
	out.push(
		"checked against the complete set instead of the subset its author happens to remember.",
	);
	out.push("");
	out.push(
		"This file is an index, not a home: the owning spec stays authoritative and the link in",
	);
	out.push(
		"each row resolves to the section that holds the statement in full. The rules behind it are",
	);
	out.push('in `docs/spdd-workflow-reference.md` § "Living Spec Conventions".');
	out.push("");
	out.push("## How this stays complete");
	out.push("");
	out.push(
		"An invariant is a statement a living spec defines with a bold, stable ID — the same",
	);
	out.push(
		"definition `scripts/check-spec-ids.sh` applies. That gate emits the definition set and",
	);
	out.push(
		"`scripts/check-invariants.mjs` compares it with this file, so a statement added without a",
	);
	out.push("row fails `pnpm check:spec-links` rather than going unlisted.");
	out.push("");
	out.push("| Check | Fails when |");
	out.push("| --- | --- |");
	out.push(
		"| Completeness | a spec defines an ID this index has no row for, or a row names an ID no spec defines |",
	);
	out.push(
		"| Ownership | a row's spec link or anchor is not the file and section the ID is defined in |",
	);
	out.push(
		"| Bound tests | a test named in a row does not exist in the tree |",
	);
	out.push(
		"| Markers | `<!-- invariant: ID -->` is missing at a definition, or marks an ID with no row |",
	);
	out.push("| Freshness | the committed file differs from a regeneration |");
	out.push("");
	out.push(
		"Regenerate with `node scripts/check-invariants.mjs --write` after adding, rewording or",
	);
	out.push(
		"removing an invariant; it writes the marker into the spec as well.",
	);
	out.push("");
	out.push(
		"**Limit.** A normative sentence written without a definition-form ID is invisible to this",
	);
	out.push(
		"gate, exactly as it is invisible to `check-spec-ids.sh`'s default mode. Give every",
	);
	out.push("normative statement an ID and it cannot be lost.");
	out.push("");

	out.push("## Invariants");
	out.push("");
	for (const file of specFiles(root)) {
		const rows = byFile.get(file);
		if (!rows || rows.length === 0) continue;
		const lines = read(root, file).split("\n");
		const { anchors, at } = headingIndex(lines);
		out.push(`### ${file}`);
		out.push("");
		out.push("| ID | Statement | Owning spec | Bound test |");
		out.push("| --- | --- | --- | --- |");
		for (const def of rows) {
			const heading = at.get(def.line) ?? "";
			const anchor = anchors.get(heading) ?? "";
			const text = statement(blockAt(lines, def.line));
			const tests = [...(citations.get(def.id) ?? [])].sort();
			const bound =
				tests.length === 0 ? "—" : tests.map((t) => codeSpan(t)).join("<br>");
			const owner = anchor
				? `[${file.replace(/^specs\//, "")} § ${heading}](${file.replace(/^specs\//, "")}#${anchor})`
				: file.replace(/^specs\//, "");
			out.push(`| ${def.id} | ${cell(text)} | ${owner} | ${bound} |`);
		}
		out.push("");
	}

	const { rules, anchor: rulesAnchor } = proposedRules(root);
	out.push("## Proposed rules (not normative)");
	out.push("");
	out.push(
		`The R5 analysis § 5.4 carries ${rules.length} proposed business rules for candidate D. They`,
	);
	out.push(
		"are not invariants yet — \u00a7 5.4 states they are not normative until promoted into",
	);
	out.push(
		"`specs/` — so they are listed here to be found, and become rows above only when a spec",
	);
	out.push("defines them.");
	out.push("");
	out.push(`Source: ${analysisLink(rulesAnchor, "R5 § 5.4")}`);
	out.push("");
	out.push("| ID | Rule (proposed) |");
	out.push("| --- | --- |");
	for (const rule of rules) out.push(`| ${rule.id} | ${cell(rule.text)} |`);
	out.push("");

	const brief = briefInvariants(root);
	out.push("## Invariants from the brief");
	out.push("");
	out.push(
		"Three invariants every architecture candidate must preserve, quoted verbatim from the",
	);
	out.push(
		"owner brief. They are named by position, not by statement ID, and live only in the analysis:",
	);
	out.push(
		"`specs/design-principles.md`, which an older document index points at, does not exist.",
	);
	out.push("");
	out.push(`Source: ${analysisLink(brief.anchor, "R5 § 1.2")}`);
	out.push("");
	out.push("| Invariant | Text |");
	out.push("| --- | --- |");
	for (const item of brief.items)
		out.push(`| ${item.label} | ${cell(item.text)} |`);
	out.push("");
	return { text: out.join("\n"), findings };
}

function parseIndex(text) {
	const rows = [];
	let file = "";
	for (const line of text.split("\n")) {
		const heading = /^###\s+(specs\/[A-Za-z0-9_.-]+\.md)\s*$/.exec(line);
		if (heading) {
			file = heading[1];
			continue;
		}
		if (!file) continue;
		const m =
			/^\|\s*([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-[0-9]{2,4})\s*\|(.*)\|\s*$/.exec(
				line,
			);
		if (!m) continue;
		const cells = m[2].split(/(?<!\\)\|/);
		if (cells.length < 3) continue;
		const [rawStatement, rawOwner, rawBound] = cells.map((c) => c.trim());
		const link = /^\[[^\]]*\]\(([^)#]+)#([^)]+)\)$/.exec(rawOwner);
		rows.push({
			id: m[1],
			spec: file,
			statement: uncell(rawStatement),
			ownerFile: link ? link[1] : rawOwner.replace(/^specs\//, ""),
			anchor: link ? link[2] : null,
			tests: [...rawBound.matchAll(/(`+)([\s\S]*?)\1/g)].map((x) => {
				let t = x[2];
				if (t.startsWith(" ") && t.endsWith(" ")) t = t.slice(1, -1);
				return unescapePipes(t);
			}),
		});
	}
	return rows;
}

// Every marker under specs/, including the two files the definition scan
// skips: a marker states that its ID is indexed, so it must have a row wherever
// it appears.
function markerMap(root) {
	const found = new Map();
	for (const file of allSpecFiles(root)) {
		const lines = read(root, file).split("\n");
		for (let i = 0; i < lines.length; i++) {
			for (const m of lines[i].matchAll(MARKER)) {
				if (!found.has(m[1])) found.set(m[1], []);
				found.get(m[1]).push({ file, line: i + 1 });
			}
		}
	}
	return found;
}

function testExists(root, entry) {
	const [file, name] = entry.split("::");
	if (!existsSync(join(root, file)))
		return { ok: false, why: `${file} does not exist` };
	return name === undefined ? { ok: true } : verdictFor(root, file, name);
}

function verdictFor(root, file, name) {
	const text = read(root, file);
	if (file.endsWith(".rs")) {
		const decl = new RegExp(
			`\\bfn\\s+${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\s*[(<]`,
		);
		return decl.test(text)
			? { ok: true }
			: { ok: false, why: `${file} declares no fn ${name}` };
	}
	return text.includes(`"${name}"`) ||
		text.includes(`'${name}'`) ||
		text.includes(`\`${name}\``)
		? { ok: true }
		: { ok: false, why: `${file} has no test named ${name}` };
}

function check(root, indexText, defs) {
	const findings = [];
	const rows = parseIndex(indexText);
	const byId = new Map();
	for (const row of rows) {
		if (byId.has(row.id)) findings.push(`duplicate row: ${row.id}`);
		byId.set(row.id, row);
	}
	const defined = new Map();
	for (const def of defs) {
		if (defined.has(def.id)) {
			findings.push(
				`duplicate definition: ${def.id} in ${def.file} and ${defined.get(def.id).file}`,
			);
			continue;
		}
		defined.set(def.id, def);
	}

	const specs = new Map();
	const specOf = (file) => {
		if (!specs.has(file)) {
			const lines = read(root, file).split("\n");
			specs.set(file, { lines, ...headingIndex(lines) });
		}
		return specs.get(file);
	};

	for (const def of defs) {
		const row = byId.get(def.id);
		if (!row) {
			findings.push(
				`${def.id} is defined in ${def.file}:${def.line} but has no row`,
			);
			continue;
		}
		if (row.spec !== def.file) {
			findings.push(
				`${def.id} is listed under ${row.spec} but defined in ${def.file}`,
			);
			continue;
		}
		const spec = specOf(def.file);
		const heading = spec.at.get(def.line) ?? "";
		const anchor = spec.anchors.get(heading);
		if (!anchor) {
			findings.push(
				`${def.id} sits under no heading in ${def.file}:${def.line}`,
			);
		} else if (row.anchor !== anchor) {
			findings.push(
				`${def.id} links to #${row.anchor} but its section anchors as #${anchor}`,
			);
		}
		if (row.ownerFile !== def.file.replace(/^specs\//, "")) {
			findings.push(
				`${def.id} owner link names ${row.ownerFile}, defined in ${def.file}`,
			);
		}
		const expected = statement(blockAt(spec.lines, def.line));
		if (row.statement !== expected) {
			findings.push(`${def.id} statement differs from ${def.file}:${def.line}`);
		}
		for (const test of row.tests) {
			const verdict = testExists(root, test);
			if (!verdict.ok)
				findings.push(
					`${def.id} names a bound test that is missing: ${verdict.why}`,
				);
		}
	}
	for (const row of rows) {
		if (!defined.has(row.id))
			findings.push(`${row.id} has a row but no spec defines it`);
	}

	const markers = markerMap(root);
	for (const [id, where] of markers) {
		if (where.length > 1) {
			findings.push(
				`${id} is marked ${where.length} times (${where.map((w) => `${w.file}:${w.line}`).join(", ")})`,
			);
		}
		if (!byId.has(id))
			findings.push(
				`${id} is marked at ${where[0].file}:${where[0].line} but has no row`,
			);
	}
	const marked = new Set([...markers.keys()]);
	for (const row of rows) {
		if (!marked.has(row.id))
			findings.push(
				`${row.id} has a row but no <!-- invariant: ${row.id} --> marker`,
			);
	}

	return { findings, rows, defined, markers };
}

function insertMarkers(root, defs) {
	const touched = [];
	const byFile = new Map();
	for (const def of defs) {
		if (!byFile.has(def.file)) byFile.set(def.file, []);
		byFile.get(def.file).push(def);
	}
	for (const [file, list] of byFile) {
		const lines = read(root, file).split("\n");
		let changed = false;
		for (const def of list) {
			const [start, end] = blockRange(lines, def.line);
			if (start < 0 || start >= lines.length) continue;
			// The marker convention places `<!-- invariant: ID -->` on the
			// statement line, but a hand-placed one can sit on an indented
			// continuation or a nested `  - Bound test:` bullet below it —
			// lines blockRange does not reach. Scan the whole item so --write
			// never doubles a marker.
			let last = end;
			while (last + 1 < lines.length && /^\s+\S/.test(lines[last + 1])) last++;
			const marker = new RegExp(`<!--\\s*invariant:\\s*${def.id}\\s*-->`);
			if (lines.slice(start, last + 1).some((l) => marker.test(l))) continue;
			const definedHere = DEFINED_ID.exec(lines[start].replace(/`[^`]*`/g, ""));
			if (!definedHere || definedHere[1] !== def.id) continue;
			lines[start] =
				`${lines[start].replace(/\s+$/, "")} <!-- invariant: ${def.id} -->`;
			changed = true;
		}
		if (changed) {
			writeFileSync(join(root, file), lines.join("\n"));
			touched.push(file);
		}
	}
	return touched;
}

function report(findings) {
	if (findings.length === 0) {
		console.log(
			"✓ Invariant index: every definition has a row, every row resolves.",
		);
		return 0;
	}
	console.log(`✗ Invariant index: ${findings.length} finding(s).`);
	for (const finding of findings) console.log(`  - ${finding}`);
	console.log("");
	console.log("  Regenerate with: node scripts/check-invariants.mjs --write");
	return 1;
}

function selfTest() {
	const root = mkdtempSync(join(tmpdir(), "invariants-"));
	const spec = join(root, "specs");
	mkdirSync(spec, { recursive: true });
	mkdirSync(join(root, "packages/backend/tests"), { recursive: true });
	const demo = [
		"# Spec: Demo",
		"",
		"## § First Section",
		"",
		"- **DEMO-001 (MUST).** A statement that must hold. A second sentence. <!-- invariant: DEMO-001 -->",
		"",
		"## § Second Section",
		"",
		"- **DEMO-002 (MUST).** Another statement. <!-- invariant: DEMO-002 -->",
		"",
	].join("\n");
	writeFileSync(join(spec, "demo.md"), demo);
	// The fixture spec path is assembled from fragments: check-spec-links.sh
	// scans every file under scripts/ for `specs/<f>.md § "<heading>"` and would
	// resolve a literal fixture path against the repository.
	const demoSpec = ["specs", "demo.md"].join("/");
	writeFileSync(
		join(root, "packages/backend/tests/demo.rs"),
		`#[test]\nfn demo_one_holds() {\n    // Spec: ${demoSpec} § "First Section" [DEMO-001]\n}\n`,
	);
	mkdirSync(join(root, "packages/protocol/tests"), { recursive: true });
	// A protocol test with the helper `fn` right below it: the citation inside
	// the test binds the test, never the declaration it sits next to.
	writeFileSync(
		join(root, "packages/protocol/tests/protocol_demo.rs"),
		[
			"#[test]",
			"fn protocol_statement_holds() {",
			`    // Spec: ${demoSpec} § "First Section" [DEMO-001]`,
			"}",
			"",
			"fn helper_next_to_the_test() -> bool {",
			"    true",
			"}",
			"",
		].join("\n"),
	);
	// A citation whose only nearby declaration is a helper `fn`: it must be
	// reported, never credited to the helper or to the file.
	writeFileSync(
		join(root, "packages/protocol/tests/helper_only.rs"),
		[
			`/// Spec: ${demoSpec} § "Second Section" [DEMO-002]`,
			"fn helper_only() -> bool {",
			"    true",
			"}",
			"",
		].join("\n"),
	);
	// A file-header citation — in the leading comment block, before any code —
	// covers every test in the file: both tests are credited and the helper
	// `fn` between them is not.
	writeFileSync(
		join(root, "packages/backend/tests/header_coverage.rs"),
		[
			`// Spec: ${demoSpec} § "First Section" [DEMO-001]`,
			"use std::fmt;",
			"",
			"#[test]",
			"fn first_header_case() {",
			'	assert!(fmt::format(format_args!("")).is_empty());',
			"}",
			"",
			"fn helper_under_header() -> bool {",
			"	true",
			"}",
			"",
			"#[test]",
			"fn second_header_case() {}",
			"",
		].join("\n"),
	);
	// A citation attached to one test below the header binds that test only.
	writeFileSync(
		join(root, "packages/backend/tests/one_citation.rs"),
		[
			"use std::fmt;",
			"",
			"#[test]",
			"fn uncited_test_first() {",
			'	assert!(fmt::format(format_args!("")).is_empty());',
			"}",
			"",
			`/// Spec: ${demoSpec} § "Second Section" [DEMO-002]`,
			"#[test]",
			"fn cited_test_alone() {}",
			"",
		].join("\n"),
	);
	// A citation attached to a helper `fn` below the header is reported: it is
	// neither a test-level citation nor a whole-file credit.
	writeFileSync(
		join(root, "packages/backend/tests/helper_cited.rs"),
		[
			"#[test]",
			"fn a_test_comes_first() {}",
			"",
			`/// Spec: ${demoSpec} § "Second Section" [DEMO-002]`,
			"fn helper_documents_nothing() -> bool {",
			"	true",
			"}",
			"",
		].join("\n"),
	);
	// A header citation in a file that declares no test has nothing to cover,
	// so it is reported instead of crediting a helper or the file.
	writeFileSync(
		join(root, "packages/backend/tests/header_without_tests.rs"),
		[
			`//! Spec: ${demoSpec} § "Second Section" [DEMO-002]`,
			"use std::fmt;",
			"",
			"fn helper_without_a_test() -> bool {",
			"	true",
			"}",
			"",
		].join("\n"),
	);
	const defs = [
		{ id: "DEMO-001", file: "specs/demo.md", line: 5 },
		{ id: "DEMO-002", file: "specs/demo.md", line: 9 },
	];
	const lines = demo.split("\n");
	const anchors = headingIndex(lines).anchors;
	const index = [
		"# fixtures",
		"### specs/demo.md",
		"| ID | Statement | Owning spec | Bound test |",
		"| --- | --- | --- | --- |",
		`| DEMO-001 | ${cell(statement(lines[4]))} | [demo.md § First Section](demo.md#${anchors.get("First Section")}) | \`packages/backend/tests/demo.rs::demo_one_holds\` |`,
		`| DEMO-002 | ${cell(statement(lines[8]))} | [demo.md § Second Section](demo.md#${anchors.get("Second Section")}) | — |`,
		"",
	].join("\n");
	writeFileSync(join(spec, "invariants.md"), index);

	const cases = [];
	const run = (name, mutate, expect) => {
		const before = readFileSync(join(spec, "demo.md"), "utf8");
		const beforeIndex = readFileSync(join(spec, "invariants.md"), "utf8");
		mutate();
		const result = check(
			root,
			readFileSync(join(spec, "invariants.md"), "utf8"),
			defs,
		);
		const hit =
			expect === null
				? result.findings.length === 0
				: result.findings.some((f) => f.includes(expect));
		cases.push({ name, ok: hit, findings: result.findings, expect });
		writeFileSync(join(spec, "demo.md"), before);
		writeFileSync(join(spec, "invariants.md"), beforeIndex);
	};

	run("a complete index passes", () => {}, null);
	run(
		"an unmarked invariant added to a spec fails",
		() => {
			writeFileSync(
				join(spec, "demo.md"),
				`${readFileSync(join(spec, "demo.md"), "utf8")}- **DEMO-003 (MUST).** An invariant nobody indexed.\n`,
			);
			defs.push({ id: "DEMO-003", file: "specs/demo.md", line: 12 });
		},
		"DEMO-003 is defined in specs/demo.md:12 but has no row",
	);
	defs.pop();
	run(
		"a broken section link fails",
		() => {
			writeFileSync(
				join(spec, "invariants.md"),
				readFileSync(join(spec, "invariants.md"), "utf8").replace(
					"#first-section",
					"#gone",
				),
			);
		},
		"links to #gone",
	);
	run(
		"a missing bound test fails",
		() => {
			writeFileSync(
				join(spec, "invariants.md"),
				readFileSync(join(spec, "invariants.md"), "utf8").replace(
					"demo_one_holds",
					"demo_one_gone",
				),
			);
		},
		"declares no fn demo_one_gone",
	);
	run(
		"a row without a marker fails",
		() => {
			writeFileSync(
				join(spec, "demo.md"),
				readFileSync(join(spec, "demo.md"), "utf8").replace(
					" <!-- invariant: DEMO-002 -->",
					"",
				),
			);
		},
		"has a row but no <!-- invariant: DEMO-002 --> marker",
	);

	// Protocol tests: a citation binds a test declaration and nothing else.
	// The credit is the test's own `file::fn`; the adjacent helper is never
	// credited, and a header citation in a helper-only file is reported.
	const protocolFiles = [
		"packages/protocol/tests/protocol_demo.rs",
		"packages/protocol/tests/helper_only.rs",
	];
	const cited = collectCitations(root, protocolFiles);
	const credited = [...(cited.byId.get("DEMO-001") ?? [])];
	cases.push({
		name: "a protocol test credits its test fn",
		ok:
			credited.length === 1 &&
			credited[0] ===
				"packages/protocol/tests/protocol_demo.rs::protocol_statement_holds",
		findings: credited,
		expect:
			"packages/protocol/tests/protocol_demo.rs::protocol_statement_holds",
	});
	cases.push({
		name: "a helper fn next to a cited test is never credited",
		ok: credited.every((entry) => !entry.includes("helper_next_to_the_test")),
		findings: credited,
		expect: "no credit naming a helper fn",
	});
	cases.push({
		name: "a header citation in a helper-only file is reported",
		ok:
			!cited.byId.has("DEMO-002") &&
			cited.findings.some(
				(finding) =>
					finding.startsWith("packages/protocol/tests/helper_only.rs:1 ") &&
					finding.includes("DEMO-002") &&
					finding.includes("declares no test"),
			),
		findings: cited.findings,
		expect:
			"packages/protocol/tests/helper_only.rs:1 cites DEMO-002 in the file header, but the file declares no test",
	});

	// Citation placement: a file-header citation covers every test in the file,
	// a citation on one test binds that test only, and a citation with no test
	// to cover is reported rather than credited to a helper or the file.
	const headerFile = "packages/backend/tests/header_coverage.rs";
	const headerCited = collectCitations(root, [headerFile]);
	const headerCredits = [...(headerCited.byId.get("DEMO-001") ?? [])].sort();
	cases.push({
		name: "a file-header citation covers every test in its file",
		ok:
			headerCredits.length === 2 &&
			headerCredits[0] === `${headerFile}::first_header_case` &&
			headerCredits[1] === `${headerFile}::second_header_case` &&
			headerCredits.every((entry) => !entry.includes("helper_under_header")),
		findings: headerCredits,
		expect: `${headerFile}::first_header_case and ${headerFile}::second_header_case, no helper`,
	});
	const singleFile = "packages/backend/tests/one_citation.rs";
	const singleCited = collectCitations(root, [singleFile]);
	const singleCredits = [...(singleCited.byId.get("DEMO-002") ?? [])];
	cases.push({
		name: "a citation on one test binds only that test",
		ok:
			singleCredits.length === 1 &&
			singleCredits[0] === `${singleFile}::cited_test_alone`,
		findings: singleCredits,
		expect: `${singleFile}::cited_test_alone`,
	});
	const helperCitedFile = "packages/backend/tests/helper_cited.rs";
	const helperCited = collectCitations(root, [helperCitedFile]);
	cases.push({
		name: "a citation attached to a helper fn is reported",
		ok:
			!helperCited.byId.has("DEMO-002") &&
			helperCited.findings.some(
				(finding) =>
					finding.startsWith(`${helperCitedFile}:4 `) &&
					finding.includes("helper fn"),
			),
		findings: helperCited.findings,
		expect: `${helperCitedFile}:4 cites DEMO-002 from a helper fn …`,
	});
	const bareFile = "packages/backend/tests/header_without_tests.rs";
	const bareCited = collectCitations(root, [bareFile]);
	cases.push({
		name: "a file-header citation in a file with no tests is reported",
		ok:
			!bareCited.byId.has("DEMO-002") &&
			bareCited.findings.some(
				(finding) =>
					finding.startsWith(`${bareFile}:1 `) &&
					finding.includes("declares no test"),
			),
		findings: bareCited.findings,
		expect: `${bareFile}:1 cites DEMO-002 in the file header, but the file declares no test`,
	});

	// A bound-test clause nested under its statement (`  - Bound test:`) ends
	// the statement block, so the index row is built from the statement line
	// alone and the nested text never enters it.
	const nested = [
		"- **DEMO-001 (MUST).** A statement that must hold. <!-- invariant: DEMO-001 -->",
		"  - Bound test: `demo_one_holds`.",
	];
	cases.push({
		name: "a nested bound-test bullet stays out of the statement",
		ok:
			blockAt(nested, 1) === nested[0] &&
			statement(blockAt(nested, 1)) === "A statement that must hold.",
		findings: [statement(blockAt(nested, 1))],
		expect: "A statement that must hold.",
	});

	// A backslash directly before a pipe: the encoded run stays odd so GFM
	// still reads the pipe as escaped, and uncell restores the source text.
	const backslashed = "RESOLVE_IN_ROOT \\| RESOLVE_NO_SYMLINKS";
	const backslashedCell = cell(backslashed);
	const runBeforePipe = /(\\+)\|/.exec(backslashedCell)?.[1].length ?? 0;
	cases.push({
		name: "a backslash before a pipe keeps the pipe escaped and round-trips",
		ok:
			runBeforePipe === 3 &&
			runBeforePipe % 2 === 1 &&
			uncell(backslashedCell) === backslashed,
		findings: [backslashedCell, `run=${runBeforePipe}`],
		expect: "three backslashes before the pipe and uncell(cell(x)) === x",
	});

	console.log("=== Invariant Index Self-Test ===");
	let failed = 0;
	for (const c of cases) {
		if (c.ok) {
			console.log(`  ✓ ${c.name}`);
			continue;
		}
		failed++;
		console.log(`  ✗ ${c.name}`);
		console.log(`      expected: ${c.expect ?? "no findings"}`);
		for (const f of c.findings) console.log(`      finding: ${f}`);
	}
	if (failed > 0) {
		console.log(`✗ self-test failed: ${failed} case(s)`);
		return 1;
	}
	console.log(
		"✓ self-test passed: a new invariant, a broken link, a missing test, a missing marker, a header citation, a test-level citation, a helper citation and a protocol test each bind as specified",
	);
	return 0;
}

function main(argv) {
	const write = argv.includes("--write");
	const self = argv.includes("--self-test");
	if (self) return selfTest();

	const root = REPO_ROOT;
	const generated = buildIndex(root);

	if (write) {
		const touched = insertMarkers(root, emitDefs(root));
		writeFileSync(join(root, INDEX_FILE), generated.text);
		console.log(`✓ wrote ${INDEX_FILE}`);
		if (touched.length > 0)
			console.log(`✓ marked definitions in ${touched.join(", ")}`);
		// Re-read after writing so the freshness check runs on what lands.
		return report([
			...generated.findings,
			...check(
				root,
				readFileSync(join(root, INDEX_FILE), "utf8"),
				emitDefs(root),
			).findings,
		]);
	}

	const indexText = readFileSync(join(root, INDEX_FILE), "utf8");
	const { findings } = check(root, indexText, emitDefs(root));
	findings.unshift(...generated.findings);
	const fresh = generated.text === indexText;
	if (!fresh) {
		findings.push(`${INDEX_FILE} is stale: it differs from a regeneration`);
	}
	return report(findings);
}

process.exit(main(process.argv.slice(2)));
