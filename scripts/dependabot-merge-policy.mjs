#!/usr/bin/env node
/**
 * Merge policy for Dependabot pull requests.
 *
 * An update merges without a person only while every dependency it moves stays
 * inside the slot semver treats as compatible:
 *
 * - patch updates qualify;
 * - minor updates qualify from 1.0.0 upwards — a 0.x minor is the breaking slot
 *   for Cargo and npm packages alike;
 * - everything else (major, downgrade, unreadable version, empty metadata) is
 *   refused, so a missing field can never be read as "safe".
 *
 * Usage: node scripts/dependabot-merge-policy.mjs <metadata.json> [pull-request]
 *
 * The metadata file holds the `dependabot/fetch-metadata` dependency list,
 * either bare or wrapped in `{ "pullRequest": <n>, "dependencies": [...] }`.
 * The verdict goes to stdout as JSON. When the Actions environment provides
 * `$GITHUB_OUTPUT` or `$GITHUB_STEP_SUMMARY`, the verdict is appended there as
 * `eligible`/`reason` outputs and as a one-line summary.
 */

import { appendFileSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const SEMVER_MAJOR = "version-update:semver-major";
const SEMVER_PATCH = "version-update:semver-patch";
const MAX_LISTED_DEPENDENCIES = 5;
const UNREADABLE = "unknown dependency";

export function parseVersion(value) {
	if (typeof value !== "string") {
		return null;
	}
	const match = value
		.trim()
		.replace(/^v/, "")
		.match(/^(\d+)\.(\d+)\.(\d+)(?:[-+][0-9A-Za-z.-]+)?$/);
	if (!match) {
		return null;
	}
	return {
		major: Number(match[1]),
		minor: Number(match[2]),
		patch: Number(match[3]),
	};
}

function subject(dependency) {
	const name =
		typeof dependency?.dependencyName === "string" && dependency.dependencyName
			? dependency.dependencyName
			: UNREADABLE;
	return `${name} ${dependency?.prevVersion || "?"} -> ${dependency?.newVersion || "?"}`;
}

export function judgeDependency(dependency) {
	const update = subject(dependency);
	const updateType =
		typeof dependency?.updateType === "string" ? dependency.updateType : "";
	const previous = parseVersion(dependency?.prevVersion);
	const next = parseVersion(dependency?.newVersion);

	if (updateType === SEMVER_MAJOR) {
		return { eligible: false, reason: `${update}: major update` };
	}
	if (!previous || !next) {
		return updateType === SEMVER_PATCH
			? { eligible: true, reason: `${update}: patch update` }
			: { eligible: false, reason: `${update}: version unreadable` };
	}
	if (next.major !== previous.major) {
		return { eligible: false, reason: `${update}: major update` };
	}
	if (previous.major === 0 && next.minor > previous.minor) {
		return {
			eligible: false,
			reason: `${update}: 0.x minor update, the breaking slot before 1.0.0`,
		};
	}
	if (
		next.minor < previous.minor ||
		(next.minor === previous.minor && next.patch < previous.patch)
	) {
		return { eligible: false, reason: `${update}: version moves backwards` };
	}
	const kind = next.minor === previous.minor ? "patch" : "minor";
	return { eligible: true, reason: `${update}: ${kind} update` };
}

export function evaluate(metadata, expectedPullRequest = null) {
	const dependencies = Array.isArray(metadata)
		? metadata
		: Array.isArray(metadata?.dependencies)
			? metadata.dependencies
			: null;
	if (!dependencies || dependencies.length === 0) {
		return { eligible: false, reason: "no Dependabot dependency metadata" };
	}

	const declared = metadata?.pullRequest;
	if (
		declared !== undefined &&
		declared !== null &&
		expectedPullRequest !== undefined &&
		expectedPullRequest !== null &&
		String(declared) !== String(expectedPullRequest)
	) {
		return {
			eligible: false,
			reason: `metadata belongs to pull request #${declared}, not #${expectedPullRequest}`,
		};
	}

	const verdicts = dependencies.map(judgeDependency);
	const refused = verdicts.filter((verdict) => !verdict.eligible);
	if (refused.length > 0) {
		return {
			eligible: false,
			reason: refused.map((verdict) => verdict.reason).join("; "),
		};
	}

	const listed = verdicts
		.slice(0, MAX_LISTED_DEPENDENCIES)
		.map((verdict) => verdict.reason);
	const rest = verdicts.length - listed.length;
	return {
		eligible: true,
		reason:
			rest > 0 ? `${listed.join("; ")}; and ${rest} more` : listed.join("; "),
	};
}

function appendTo(fileVariable, text) {
	const file = process.env[fileVariable];
	if (!file) {
		return;
	}
	try {
		appendFileSync(file, text);
	} catch (error) {
		process.stderr.write(
			`could not append to ${fileVariable}: ${error.message}\n`,
		);
	}
}

function main() {
	const [metadataPath, expectedPullRequest] = process.argv.slice(2);
	if (!metadataPath) {
		process.stderr.write(
			"usage: dependabot-merge-policy.mjs <metadata.json> [pull-request]\n",
		);
		process.exit(2);
	}

	let verdict;
	try {
		verdict = evaluate(
			JSON.parse(readFileSync(metadataPath, "utf8")),
			expectedPullRequest,
		);
	} catch (error) {
		verdict = {
			eligible: false,
			reason: `metadata unreadable: ${error.message}`,
		};
	}

	const reason = verdict.reason.replace(/\s+/g, " ").trim();
	process.stdout.write(
		`${JSON.stringify({ eligible: verdict.eligible, reason })}\n`,
	);

	appendTo("GITHUB_OUTPUT", `eligible=${verdict.eligible}\nreason=${reason}\n`);
	appendTo(
		"GITHUB_STEP_SUMMARY",
		`- Dependabot merge policy: ${verdict.eligible ? "eligible for auto-merge" : "held for a person"} — ${reason}\n`,
	);
}

if (
	process.argv[1] &&
	pathToFileURL(process.argv[1]).href === import.meta.url
) {
	main();
}
