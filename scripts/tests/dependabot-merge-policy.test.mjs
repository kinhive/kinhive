import assert from "node:assert/strict";
import test from "node:test";

import {
	evaluate,
	judgeDependency,
	parseVersion,
} from "../dependabot-merge-policy.mjs";

const dependency = (overrides) => ({
	dependencyName: "some-crate",
	dependencyType: "direct:production",
	updateType: "version-update:semver-patch",
	packageEcosystem: "cargo",
	...overrides,
});

test("patch updates inside 0.x qualify", () => {
	const verdict = judgeDependency(
		dependency({
			dependencyName: "iroh-blobs",
			prevVersion: "0.104.0",
			newVersion: "0.104.3",
		}),
	);
	assert.equal(verdict.eligible, true);
	assert.match(verdict.reason, /patch update/);
});

test("0.x minor updates are the breaking slot and are refused", () => {
	const verdict = judgeDependency(
		dependency({
			dependencyName: "iroh-blobs",
			updateType: "version-update:semver-minor",
			prevVersion: "0.104.0",
			newVersion: "0.105.0",
		}),
	);
	assert.equal(verdict.eligible, false);
	assert.match(verdict.reason, /0\.x minor update/);
});

test("minor updates from 1.0.0 upwards qualify", () => {
	const verdict = judgeDependency(
		dependency({
			dependencyName: "iroh",
			updateType: "version-update:semver-minor",
			prevVersion: "1.4.1",
			newVersion: "1.5.0",
		}),
	);
	assert.equal(verdict.eligible, true);
	assert.match(verdict.reason, /minor update/);
});

test("major updates are refused, including the 0.x to 1.0.0 step", () => {
	for (const [from, to] of [
		["1.4.1", "2.0.0"],
		["0.9.0", "1.0.0"],
	]) {
		const verdict = judgeDependency(
			dependency({
				updateType: "version-update:semver-major",
				prevVersion: from,
				newVersion: to,
			}),
		);
		assert.equal(verdict.eligible, false);
		assert.match(verdict.reason, /major update/);
	}
});

test("a major update-type wins over versions that look compatible", () => {
	const verdict = judgeDependency(
		dependency({
			updateType: "version-update:semver-major",
			prevVersion: "1.4.1",
			newVersion: "1.4.2",
		}),
	);
	assert.equal(verdict.eligible, false);
});

test("an unreadable version only qualifies when Dependabot calls it a patch", () => {
	const patch = judgeDependency(
		dependency({
			updateType: "version-update:semver-patch",
			prevVersion: "2024-01-01",
			newVersion: "2024-02-01",
		}),
	);
	assert.equal(patch.eligible, true);

	const minor = judgeDependency(
		dependency({
			updateType: "version-update:semver-minor",
			prevVersion: "2024-01-01",
			newVersion: "2024-02-01",
		}),
	);
	assert.equal(minor.eligible, false);
	assert.match(minor.reason, /version unreadable/);
});

test("a downgrade is never merged automatically", () => {
	const verdict = judgeDependency(
		dependency({ prevVersion: "1.4.2", newVersion: "1.4.1" }),
	);
	assert.equal(verdict.eligible, false);
	assert.match(verdict.reason, /moves backwards/);
});

test("prerelease versions parse down to their numeric slots", () => {
	assert.deepEqual(parseVersion("v1.4.1-rc.2"), {
		major: 1,
		minor: 4,
		patch: 1,
	});
	assert.equal(parseVersion("1.4"), null);
	assert.equal(parseVersion(""), null);
	assert.equal(parseVersion(undefined), null);
});

test("a group merges only when every member qualifies", () => {
	const verdict = evaluate({
		pullRequest: 12,
		dependencies: [
			dependency({
				dependencyName: "serde",
				prevVersion: "1.0.1",
				newVersion: "1.0.2",
			}),
			dependency({
				dependencyName: "iroh-gossip",
				updateType: "version-update:semver-minor",
				prevVersion: "0.101.0",
				newVersion: "0.102.0",
			}),
		],
	});
	assert.equal(verdict.eligible, false);
	assert.match(verdict.reason, /iroh-gossip/);
	assert.doesNotMatch(verdict.reason, /serde.*held/);
});

test("a bare dependency list is accepted", () => {
	const verdict = evaluate([
		dependency({ prevVersion: "1.0.0", newVersion: "1.0.1" }),
	]);
	assert.equal(verdict.eligible, true);
});

test("missing or empty metadata is refused", () => {
	for (const metadata of [null, {}, { dependencies: [] }, []]) {
		const verdict = evaluate(metadata);
		assert.equal(verdict.eligible, false);
		assert.match(verdict.reason, /no Dependabot dependency metadata/);
	}
});

test("metadata from another pull request is refused", () => {
	const verdict = evaluate(
		{ pullRequest: 11, dependencies: [dependency({})] },
		12,
	);
	assert.equal(verdict.eligible, false);
	assert.match(verdict.reason, /pull request #11, not #12/);

	const matching = evaluate(
		{ pullRequest: 12, dependencies: [dependency({})] },
		"12",
	);
	assert.equal(matching.eligible, true);
});

test("long groups list the first dependencies and count the rest", () => {
	const dependencies = Array.from({ length: 7 }, (_, index) =>
		dependency({
			dependencyName: `crate-${index}`,
			prevVersion: "1.0.0",
			newVersion: "1.0.1",
		}),
	);
	const verdict = evaluate({ dependencies });
	assert.equal(verdict.eligible, true);
	assert.match(verdict.reason, /and 2 more/);
});
