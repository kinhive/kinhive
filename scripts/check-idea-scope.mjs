#!/usr/bin/env node
// idea/ uses one noun, "Space", for two kinds that behave in opposite ways: an
// owned Space is governed and changes; a frozen Space is published once and
// never changes. A claim that holds for one kind, written with a bare generic
// "Space", reads as universal and is false for the other kind ("Each Space's
// owner ..." was true only of owned Spaces).
//
// This check flags a clause that uses a generic article + "Space" together with
// an owned-kind word, without naming the kind in that clause. Files whose
// statements cannot hold for both kinds declare it in the header ("This area
// applies to owned Spaces", as write.md does) and are skipped.
//
// Waivers: scripts/idea-scope-allow.txt, one `file :: clause prefix` per line.
// A waiver is a reviewed statement that is true of both kinds even though the
// clause mentions an owned-kind word. Editing the sentence changes its prefix,
// so the waiver stops matching and the check fails — that is the point.
//
// Usage: node scripts/check-idea-scope.mjs [--all]

import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const ROOT = "idea";
const WAIVERS = "scripts/idea-scope-allow.txt";
const OWNED_WORD =
	/\b(owner|owners|grant|grants|granted|revoke|revokes|revoked|revocation|invite|invites|invited|member|members|writer|writers|permission|permissions|sequencer|ordering)\b/i;
const GENERIC_SPACE = /\b(?:a|an|each|every|one|the)\s+Space\b/i;
const QUALIFIED = /\b(?:owned|frozen)\s+Spaces?\b/i;
const SENTENCE_BREAK = /(?<=[.!?])\s+/;
const CLAUSE_BREAK = /\s+—\s+|;|\s+–\s+/;

const showAll = process.argv.includes("--all");

function normalize(text) {
	return text
		.replace(/\*/g, "")
		.replace(/\s+/g, " ")
		.trim()
		.replace(/^-\s+/, "");
}

function loadWaivers() {
	let raw = "";
	try {
		raw = readFileSync(WAIVERS, "utf8");
	} catch {
		return [];
	}
	return raw
		.split("\n")
		.map((line) => line.trim())
		.filter((line) => line && !line.startsWith("#"))
		.map((line) => {
			const [file, rest] = line.split("::");
			if (!rest) return null;
			const prefix = normalize(rest.split(/\s+—\s+/)[0]);
			return { file: file.trim(), prefix };
		})
		.filter(Boolean);
}

function isWaived(file, clause) {
	return loadWaivers().some(
		(waiver) => waiver.file === file && clause.startsWith(waiver.prefix),
	);
}

function declaredOwnedOnly(lines) {
	return lines
		.slice(0, 20)
		.some((line) => /applies to owned Spaces/i.test(line));
}

const hits = [];
for (const name of readdirSync(ROOT).sort()) {
	if (!name.endsWith(".md") || name === "README.md") continue;
	const file = join(ROOT, name);
	const lines = readFileSync(file, "utf8").split("\n");
	if (declaredOwnedOnly(lines)) continue;
	lines.forEach((line, index) => {
		for (const sentence of line.replace(/\*\*/g, "").split(SENTENCE_BREAK)) {
			for (const rawClause of sentence.split(CLAUSE_BREAK)) {
				const clause = normalize(rawClause);
				if (!GENERIC_SPACE.test(clause)) continue;
				if (QUALIFIED.test(clause)) continue;
				if (!OWNED_WORD.test(clause)) continue;
				hits.push({
					file,
					line: index + 1,
					clause,
					waived: isWaived(file, clause),
				});
			}
		}
	});
}

const open = hits.filter((hit) => !hit.waived);
if (showAll) {
	for (const hit of hits) {
		console.log(
			`${hit.waived ? "waived" : "FAIL  "} ${hit.file}:${hit.line}: ${hit.clause}`,
		);
	}
	console.log(`\n${hits.length} hit(s), ${open.length} unwaived`);
	process.exit(0);
}

if (open.length === 0) {
	console.log(
		`idea-scope: ok (${hits.length} waived statement${hits.length === 1 ? "" : "s"})`,
	);
	process.exit(0);
}

console.error('idea-scope: a bare "Space" carries an owned-only claim.\n');
for (const hit of open) {
	console.error(`  ${hit.file}:${hit.line}: ${hit.clause}`);
}
console.error(
	"\nName the kind in the sentence (owned Space / frozen Space), or add a reviewed\n" +
		`waiver to ${WAIVERS} when the statement is true of both kinds.`,
);
process.exit(1);
