#!/usr/bin/env node
/**
 * Advisory SPDD Lint — AST-based behavior change detection (Story 41).
 *
 * Uses web-tree-sitter to parse before/after versions of changed .rs and .ts
 * files and detects structural changes (new functions, changed signatures,
 * new/removed enum variants, modified match arms) that likely represent
 * behavior changes.
 *
 * Non-blocking: always exits 0. Outputs advisory warnings only. Silent when
 * clean or when a specs/ file is staged.
 *
 * Usage: node scripts/hooks/advisory-spdd-lint-ast.mjs [--staged]
 *   --staged: analyze staged diff (default when called from hooks)
 *
 * Invoked by scripts/hooks/commitmsg-spdd-instruction-gate.sh, which answers
 * the warning via Behavior-Changed: and records the fire as an Advisory-Fire:
 * trailer (counted by scripts/advisory-fire-rate.sh). When tree-sitter is
 * unavailable the script is silent and the gate's path heuristic still applies.
 */

import { execSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve, extname, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, "../..");

// ── Configuration ────────────────────────────────────────────────────────────

const RUST_STRUCTURAL_TYPES = new Set([
	"function_item",
	"impl_item",
	"enum_item",
	"struct_item",
	"trait_item",
	"match_arm",
	"macro_definition",
]);

const TS_STRUCTURAL_TYPES = new Set([
	"function_declaration",
	"method_definition",
	"class_declaration",
	"interface_declaration",
	"type_alias_declaration",
	"enum_declaration",
	"export_statement",
]);

// ── Helpers ──────────────────────────────────────────────────────────────────

function getStagedFiles() {
	try {
		const out = execSync("git diff --cached --name-only --diff-filter=ACMR", {
			cwd: REPO_ROOT,
			encoding: "utf-8",
		});
		return out.trim().split("\n").filter(Boolean);
	} catch {
		return [];
	}
}

function getFileAtHEAD(filePath) {
	try {
		return execSync(`git show HEAD:${filePath}`, {
			cwd: REPO_ROOT,
			encoding: "utf-8",
		});
	} catch {
		return ""; // New file
	}
}

function getStagedContent(filePath) {
	try {
		return execSync(`git show :${filePath}`, {
			cwd: REPO_ROOT,
			encoding: "utf-8",
		});
	} catch {
		return "";
	}
}

// ── Tree-sitter AST extraction ───────────────────────────────────────────────

let ParserClass = null;
let rustLang = null;
let tsLang = null;
let treeSitterAvailable = false;

async function initTreeSitter() {
	try {
		const { Parser, Language } = await import("web-tree-sitter");
		await Parser.init();
		ParserClass = Parser;

		// Find grammar WASM files from node_modules
		const pnpmBase = resolve(REPO_ROOT, "node_modules/.pnpm");

		// Rust grammar
		const rustWasm = findWasmFile(
			pnpmBase,
			"tree-sitter-rust",
			"tree-sitter-rust.wasm",
		);
		if (rustWasm) {
			rustLang = await Language.load(rustWasm);
		}

		// TypeScript grammar
		const tsWasm = findWasmFile(
			pnpmBase,
			"tree-sitter-typescript",
			"tree-sitter-typescript.wasm",
		);
		if (tsWasm) {
			tsLang = await Language.load(tsWasm);
		}

		treeSitterAvailable = !!(rustLang || tsLang);
	} catch {
		// Graceful fallback
		treeSitterAvailable = false;
	}
}

function findWasmFile(pnpmBase, pkgPrefix, wasmName) {
	try {
		const dirs = execSync(
			`find "${pnpmBase}" -maxdepth 1 -name "${pkgPrefix}@*" -type d`,
			{
				encoding: "utf-8",
			},
		)
			.trim()
			.split("\n")
			.filter(Boolean);

		for (const dir of dirs) {
			const candidate = resolve(dir, "node_modules", pkgPrefix, wasmName);
			if (existsSync(candidate)) return candidate;
		}
	} catch {
		// ignore
	}
	return null;
}

function getLanguageForFile(filePath) {
	const ext = extname(filePath);
	if (ext === ".rs" && rustLang)
		return { lang: rustLang, types: RUST_STRUCTURAL_TYPES };
	if (
		(ext === ".ts" || ext === ".mts" || ext === ".tsx" || ext === ".tsrx") &&
		tsLang
	) {
		return { lang: tsLang, types: TS_STRUCTURAL_TYPES };
	}
	return null;
}

/**
 * Extract structural signatures from an AST.
 * Returns a Map<string, Set<string>> of type → set of identifiers.
 */
function extractStructuralSignatures(tree, structuralTypes) {
	const signatures = new Map();

	function walk(node) {
		if (structuralTypes.has(node.type)) {
			// Extract the identifier/name of this structural node
			const nameNode =
				node.childForFieldName("name") || node.childForFieldName("pattern");
			const name = nameNode
				? nameNode.text
				: `anonymous_${node.startPosition.row}`;

			if (!signatures.has(node.type)) {
				signatures.set(node.type, new Set());
			}

			// For functions, include parameter types in signature
			if (
				node.type === "function_item" ||
				node.type === "function_declaration" ||
				node.type === "method_definition"
			) {
				const params = node.childForFieldName("parameters");
				const returnType = node.childForFieldName("return_type");
				const sig = `${name}(${params ? params.text : ""})${returnType ? " -> " + returnType.text : ""}`;
				signatures.get(node.type).add(sig);
			} else if (node.type === "match_arm") {
				// For match arms, use the pattern
				const pattern = node.childForFieldName("pattern");
				signatures
					.get(node.type)
					.add(pattern ? pattern.text : node.text.slice(0, 60));
			} else {
				signatures.get(node.type).add(name);
			}
		}

		for (let i = 0; i < node.childCount; i++) {
			walk(node.child(i));
		}
	}

	walk(tree.rootNode);
	return signatures;
}

/**
 * Compare structural signatures between two versions of a file.
 * Returns { added: string[], removed: string[], changed: string[] }
 */
function compareStructures(beforeSigs, afterSigs) {
	const added = [];
	const removed = [];

	// Check each type
	const allTypes = new Set([...beforeSigs.keys(), ...afterSigs.keys()]);
	for (const type of allTypes) {
		const before = beforeSigs.get(type) || new Set();
		const after = afterSigs.get(type) || new Set();

		for (const sig of after) {
			if (!before.has(sig)) added.push(`+ ${type}: ${sig}`);
		}
		for (const sig of before) {
			if (!after.has(sig)) removed.push(`- ${type}: ${sig}`);
		}
	}

	return { added, removed };
}

// ── Main analysis ────────────────────────────────────────────────────────────

async function analyzeFile(filePath) {
	const langInfo = getLanguageForFile(filePath);
	if (!langInfo) return null;

	const beforeContent = getFileAtHEAD(filePath);
	const afterContent = getStagedContent(filePath);

	if (!afterContent) return null; // Deleted file
	if (beforeContent === afterContent) return null; // No change

	const parser = new ParserClass();
	parser.setLanguage(langInfo.lang);

	const beforeTree = parser.parse(beforeContent || "");
	const afterTree = parser.parse(afterContent);

	const beforeSigs = extractStructuralSignatures(beforeTree, langInfo.types);
	const afterSigs = extractStructuralSignatures(afterTree, langInfo.types);

	const { added, removed } = compareStructures(beforeSigs, afterSigs);

	if (added.length === 0 && removed.length === 0) return null;

	return { filePath, added, removed };
}

// ── Entry point ──────────────────────────────────────────────────────────────

async function main() {
	const stagedFiles = getStagedFiles();
	if (stagedFiles.length === 0) return;

	// Check if specs/ is staged
	const hasSpecsUpdate = stagedFiles.some((f) => f.startsWith("specs/"));

	// Only analyze source files in packages/
	const sourceFiles = stagedFiles.filter(
		(f) =>
			(f.startsWith("packages/backend/src/") ||
				f.startsWith("packages/web/src/")) &&
			(f.endsWith(".rs") ||
				f.endsWith(".ts") ||
				f.endsWith(".mts") ||
				f.endsWith(".tsx") ||
				f.endsWith(".tsrx")),
	);

	if (sourceFiles.length === 0) return;

	await initTreeSitter();

	if (!treeSitterAvailable) {
		// Graceful fallback: the shell-based advisory-spdd-lint.sh handles regex checks
		return;
	}

	const findings = [];
	for (const file of sourceFiles) {
		const result = await analyzeFile(file);
		if (result) findings.push(result);
	}

	if (findings.length === 0) return;

	// Count total structural changes
	const totalAdded = findings.reduce((s, f) => s + f.added.length, 0);
	const totalRemoved = findings.reduce((s, f) => s + f.removed.length, 0);

	if (!hasSpecsUpdate && (totalAdded > 0 || totalRemoved > 0)) {
		console.log(
			`[advisory-spdd-lint-ast] Detected ${totalAdded} added and ${totalRemoved} removed structural elements across ${findings.length} file(s):`,
		);
		for (const f of findings.slice(0, 5)) {
			console.log(`  ${f.filePath}:`);
			for (const a of f.added.slice(0, 3)) console.log(`    ${a}`);
			for (const r of f.removed.slice(0, 3)) console.log(`    ${r}`);
			if (f.added.length + f.removed.length > 6) {
				console.log(
					`    ... and ${f.added.length + f.removed.length - 6} more`,
				);
			}
		}
		if (findings.length > 5) {
			console.log(`  ... and ${findings.length - 5} more files`);
		}
		console.log(
			"  Consider updating the relevant spec in specs/ or adding a Behavior-Changed: yes|no trailer.",
		);
	}
}

main().catch(() => {
	// Non-blocking: always exit 0
	process.exit(0);
});
