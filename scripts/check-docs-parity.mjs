#!/usr/bin/env node
// scripts/check-docs-parity.mjs
//
// Guards the English/Polish documentation against silent drift:
//  - every numbered page under docs/ (NN-*.md, excluding .pl.md) is linked
//    from both README.md's Documentation Map and README.pl.md's Mapa
//    dokumentacji;
//  - the two maps list the same docs/ pages (the Polish self-reference to its
//    translated pages aside);
//  - every path named in either map exists;
//  - each translated pair keeps the same heading-depth shape, fenced code
//    languages and table row counts.
//
// Usage: node scripts/check-docs-parity.mjs

import { existsSync, readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const problems = [];

const fail = (message) => problems.push(message);

function read(relativePath) {
	return readFileSync(path.join(ROOT, relativePath), "utf8");
}

function mapPaths(file, heading) {
	const lines = read(file).split("\n");
	const start = lines.findIndex((line) => line.trim() === heading);
	if (start === -1) {
		fail(`${file}: missing "${heading}" section`);
		return [];
	}
	const found = [];
	for (let i = start + 1; i < lines.length; i += 1) {
		if (/^##\s/.test(lines[i])) break;
		for (const match of lines[i].matchAll(/`(docs\/[^`]+\.md)`/g))
			found.push(match[1]);
	}
	return [...new Set(found)];
}

function shape(file) {
	const lines = read(file).split("\n");
	const headings = [0, 0, 0, 0, 0, 0];
	const fences = [];
	const tables = [];
	let inFence = false;
	let fenceLanguage = "";
	let inTable = false;
	let tableRows = 0;
	for (const line of lines) {
		if (/^\s*```/.test(line)) {
			if (!inFence) fenceLanguage = line.trim().slice(3).trim();
			else fences.push(fenceLanguage);
			inFence = !inFence;
			continue;
		}
		if (inFence) continue;
		const heading = /^(#{1,6})\s/.exec(line);
		if (heading) {
			headings[heading[1].length - 1] += 1;
			continue;
		}
		if (/^\s*\|/.test(line)) {
			if (!inTable) {
				inTable = true;
				tableRows = 0;
			}
			tableRows += 1;
		} else if (inTable) {
			tables.push(tableRows);
			inTable = false;
		}
	}
	if (inTable) tables.push(tableRows);
	return { headings, fences, tables };
}

const enMap = mapPaths("README.md", "## Documentation Map");
const plMap = mapPaths("README.pl.md", "## Mapa dokumentacji");
const enDocs = enMap.filter((entry) => !entry.endsWith(".pl.md"));
const plDocs = plMap.filter((entry) => !entry.endsWith(".pl.md"));

for (const [file, entries] of [
	["README.md", enMap],
	["README.pl.md", plMap],
]) {
	for (const entry of entries) {
		if (!existsSync(path.join(ROOT, entry)))
			fail(`${file}: ${entry} does not exist`);
	}
}

for (const entry of enDocs) {
	if (!plDocs.includes(entry))
		fail(`README.pl.md: documentation map is missing ${entry}`);
}
for (const entry of plDocs) {
	if (!enDocs.includes(entry))
		fail(`README.md: documentation map is missing ${entry}`);
}

const numbered = readdirSync(path.join(ROOT, "docs"))
	.filter((file) => /^\d{2}-.*\.md$/.test(file) && !file.endsWith(".pl.md"))
	.map((file) => `docs/${file}`);
for (const entry of numbered) {
	if (!enMap.includes(entry))
		fail(`README.md: documentation map is missing ${entry}`);
	if (!plMap.includes(entry))
		fail(`README.pl.md: documentation map is missing ${entry}`);
}

const pairs = [["README.md", "README.pl.md"]];
for (const file of readdirSync(path.join(ROOT, "docs"))) {
	if (!file.endsWith(".pl.md")) continue;
	const base = file.replace(/\.pl\.md$/, ".md");
	if (!existsSync(path.join(ROOT, "docs", base))) {
		fail(`docs/${file}: no English base file docs/${base}`);
		continue;
	}
	pairs.push([`docs/${base}`, `docs/${file}`]);
}

for (const [english, polish] of pairs) {
	const a = shape(english);
	const b = shape(polish);
	for (const key of ["headings", "fences", "tables"]) {
		if (JSON.stringify(a[key]) !== JSON.stringify(b[key])) {
			fail(
				`${polish}: ${key} diverge from ${english} (${JSON.stringify(a[key])} vs ${JSON.stringify(b[key])})`,
			);
		}
	}
}

if (problems.length > 0) {
	for (const problem of new Set(problems))
		console.error(`check-docs-parity: ${problem}`);
	process.exit(1);
}
console.log(
	`check-docs-parity: OK (${pairs.length} EN/PL pair(s), ${numbered.length} numbered docs page(s))`,
);
