import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const REPO_ROOT = path.resolve(
	path.dirname(fileURLToPath(import.meta.url)),
	"../../..",
);

function readRepoFile(relativePath: string): string {
	return fs.readFileSync(path.join(REPO_ROOT, relativePath), "utf8");
}

/** Drop whole-line YAML comments so assertions read configuration, not prose. */
function stripComments(text: string): string {
	return text
		.split("\n")
		.filter((line) => !/^\s*#/.test(line))
		.join("\n");
}

/** The body of a top-level YAML key, without the key line itself. */
function topLevelBlock(text: string, key: string): string {
	const lines = text.split("\n");
	const start = lines.findIndex((line) => line === `${key}:`);
	if (start === -1) {
		throw new Error(`no top-level "${key}:" block`);
	}
	const block: string[] = [];
	for (const line of lines.slice(start + 1)) {
		if (line.trim() !== "" && !line.startsWith(" ")) {
			break;
		}
		block.push(line);
	}
	return block.join("\n");
}

/** Direct children of an indented block, keyed by their two-space-level name. */
function childBlocks(block: string): Map<string, string> {
	const children = new Map<string, string>();
	let current: string | undefined;
	for (const line of block.split("\n")) {
		const heading = /^ {2}([A-Za-z0-9_.-]+):/.exec(line);
		if (heading?.[1]) {
			current = heading[1];
			children.set(current, "");
			continue;
		}
		if (current) {
			children.set(current, `${children.get(current) ?? ""}${line}\n`);
		}
	}
	return children;
}

/** The `- value` items of a block sequence found under `key`. */
function sequenceItems(block: string, key: string): string[] {
	const lines = block.split("\n");
	const start = lines.findIndex((line) => line.trim() === `${key}:`);
	if (start === -1) {
		return [];
	}
	const items: string[] = [];
	for (const line of lines.slice(start + 1)) {
		const item = /^\s*-\s+(.*)$/.exec(line);
		if (!item?.[1]) {
			break;
		}
		items.push(item[1].trim().replace(/^"|"$/g, ""));
	}
	return items;
}

/** Resolve compose `${VAR:-fallback}` expressions to their fallback values. */
function resolveInterpolation(value: string): string {
	return value.replace(
		/\$\{[A-Z0-9_]+:-([^}]*)\}/g,
		(_match, fallback: string) => fallback,
	);
}

/** The `KEY: value` map entries of an `environment:` block. */
function environmentMap(block: string): Record<string, string> {
	const lines = block.split("\n");
	const start = lines.findIndex((line) => line.trim() === "environment:");
	if (start === -1) {
		return {};
	}
	const entries: Record<string, string> = {};
	for (const line of lines.slice(start + 1)) {
		const entry = /^\s+([A-Z0-9_]+):\s*(.*)$/.exec(line);
		if (!entry?.[1]) {
			if (line.trim() === "") {
				continue;
			}
			break;
		}
		entries[entry[1]] = (entry[2] ?? "").trim().replace(/^"|"$/g, "");
	}
	return entries;
}

/** The scalar value of a direct child key of a service block (indented 4). */
function serviceScalar(block: string, key: string): string | undefined {
	const match = new RegExp(`^ {4}${key}:\\s*(.*)$`, "m").exec(block);
	return match?.[1]?.trim().replace(/^"|"$/g, "");
}

/**
 * The final build stage of a Dockerfile: the image reference of its `FROM` line
 * and the lines after it, which is what the container actually runs.
 */
function finalStage(dockerfile: string): { image: string; body: string } {
	const chunks = dockerfile.split(/^FROM\s+/m);
	const last = chunks[chunks.length - 1] ?? "";
	const newline = last.indexOf("\n");
	const header = newline === -1 ? last : last.slice(0, newline);
	const [image] = header.split(/\s+AS\s+/i);
	return {
		image: (image ?? "").trim(),
		body: newline === -1 ? "" : last.slice(newline + 1),
	};
}

/**
 * Every build stage of a Dockerfile, keyed by its `AS <alias>` name, in file
 * order: `image` is the `FROM` reference and `body` the lines after it.
 */
function stages(
	dockerfile: string,
): Map<string, { image: string; body: string }> {
	const result = new Map<string, { image: string; body: string }>();
	for (const chunk of dockerfile.split(/^FROM\s+/m).slice(1)) {
		const newline = chunk.indexOf("\n");
		const header = newline === -1 ? chunk : chunk.slice(0, newline);
		const [image, alias] = header.split(/\s+AS\s+/i);
		if (alias === undefined) {
			continue;
		}
		result.set(alias.trim(), {
			image: (image ?? "").trim(),
			body: newline === -1 ? "" : chunk.slice(newline + 1),
		});
	}
	return result;
}

/**
 * The entries of a YAML sequence or flow array under `key`: both `- "value"`
 * block items and `"value",` lines inside `[ ... ]` read the same.
 */
function sequenceEntries(block: string, key: string): string[] {
	const lines = block.split("\n");
	const start = lines.findIndex((line) => line.trim() === `${key}:`);
	if (start === -1) {
		return [];
	}
	const entries: string[] = [];
	for (const line of lines.slice(start + 1)) {
		const item = /^\s*(?:-|,)?\s*"([^"]*)",?$/.exec(line);
		if (item?.[1] !== undefined) {
			entries.push(item[1]);
			continue;
		}
		if (line.trim() === "[" || line.trim() === "]") {
			continue;
		}
		break;
	}
	return entries;
}

/** Task blocks of an Ansible task file, keyed by their `- name:` value. */
function taskBlocks(tasks: string): Map<string, string> {
	const blocks = new Map<string, string>();
	for (const chunk of tasks.split(/^- name: /m).slice(1)) {
		const name = (chunk.split("\n")[0] ?? "").trim();
		if (name) {
			blocks.set(name, chunk);
		}
	}
	return blocks;
}

const compose = stripComments(readRepoFile("docker-compose.prod.yml"));
const services = childBlocks(topLevelBlock(compose, "services"));
const networks = childBlocks(topLevelBlock(compose, "networks"));

function service(name: string): string {
	const block = services.get(name);
	if (block === undefined) {
		throw new Error(`docker-compose.prod.yml has no "${name}" service`);
	}
	return block;
}

describe("production compose topology", () => {
	// Spec: specs/deployment-security.md § "Network Perimeter" [NETPERIM-001]
	it("runs both application services on one dedicated bridge network", () => {
		for (const name of ["backend", "web"]) {
			expect(service(name)).not.toMatch(/^\s+network_mode:/m);
			expect(sequenceItems(service(name), "networks")).toEqual(["kinhive-net"]);
		}
		expect(networks.get("kinhive-net")).toBeDefined();
		expect(networks.get("kinhive-net")).toMatch(/^\s+driver:\s*bridge$/m);
	});

	// Spec: specs/deployment-security.md § "Network Perimeter" [NETPERIM-002]
	it("publishes no TCP port for the backend API", () => {
		const published = sequenceItems(service("backend"), "ports");
		expect(published).toHaveLength(1);
		expect(published[0]).toMatch(/\/udp$/);
		expect(published.join(" ")).not.toContain("BACKEND_STATS_PORT");
		expect(environmentMap(service("backend")).BACKEND_STATS_HOST).not.toMatch(
			/^127\./,
		);
	});

	// Spec: specs/deployment-security.md § "Network Perimeter" [NETPERIM-003]
	it("publishes the Iroh QUIC port 1:1 so peers stay directly reachable", () => {
		expect(sequenceItems(service("backend"), "ports")).toEqual([
			"${IROH_BIND_PORT:-20123}:${IROH_BIND_PORT:-20123}/udp",
		]);
	});

	// Spec: specs/deployment-security.md § "Network Perimeter" [NETPERIM-004]
	it("reaches the backend by compose DNS and publishes the web port on loopback", () => {
		const webEnvironment = environmentMap(service("web"));
		expect(webEnvironment.BACKEND_STATS_HOST).toBe("backend");
		expect(webEnvironment.BACKEND_STATS_PORT).toBe(
			"${BACKEND_STATS_PORT:-46815}",
		);
		expect(webEnvironment.WEB_HOST).toBe("${WEB_HOST:-0.0.0.0}");

		const published = sequenceItems(service("web"), "ports");
		expect(published).toHaveLength(1);
		expect(published[0]).toMatch(/^\$\{WEB_PUBLISH_HOST:-127\.0\.0\.1\}:/);
		expect(published[0]).toMatch(/\/tcp$/);
		expect(published.join(" ")).not.toContain("BACKEND_STATS_PORT");
	});

	// Spec: specs/deployment-security.md § "Network Perimeter" [NETPERIM-005]
	it("carries explicit IPv6 config with fixed IPv4 and IPv6 subnets", () => {
		const network = networks.get("kinhive-net") ?? "";
		expect(network).toMatch(/^\s+enable_ipv6:\s*true$/m);
		const subnets = [...network.matchAll(/^\s+- subnet:\s*(\S+)$/gm)].map(
			(match) => resolveInterpolation(match[1] ?? ""),
		);
		expect(subnets).toHaveLength(2);
		expect(
			subnets.filter((subnet) => /^\d+\.\d+\.\d+\.\d+\/\d+$/.test(subnet)),
		).toHaveLength(1);
		expect(
			subnets.filter((subnet) => subnet.includes(":") && /\/\d+$/.test(subnet)),
		).toHaveLength(1);
	});
});

describe("container runtime identity", () => {
	const backendDockerfile = readRepoFile("packages/backend/Dockerfile");
	const webDockerfile = readRepoFile("packages/web/Dockerfile");
	const roleDefaults = readRepoFile("infra/roles/kinhive/defaults/main.yml");

	/** The uid a service's `user:` resolves to, interpolation included. */
	function resolvedUser(block: string): string | undefined {
		const value = serviceScalar(block, "user");
		return value === undefined ? undefined : resolveInterpolation(value);
	}

	/** True when a `user:` value names uid 0 in any of its spellings. */
	function isRootUser(value: string): boolean {
		return value.split(":").includes("0") || /\broot\b/.test(value);
	}

	// Spec: specs/deployment-security.md § "Container Runtime Identity" [CONTAINER-001]
	it("runs the backend runtime stage as the distroless nonroot uid", () => {
		const stage = finalStage(backendDockerfile);
		expect(stage.image).toBe("gcr.io/distroless/cc-debian13:nonroot");
		expect(stage.body).not.toMatch(/^USER\s+(0|root)\b/im);
	});

	// Spec: specs/deployment-security.md § "Container Runtime Identity" [CONTAINER-001]
	it("runs the web production runtime stage as the distroless nonroot uid", () => {
		const stage = finalStage(webDockerfile);
		expect(stage.image).toBe("gcr.io/distroless/nodejs26-debian13:nonroot");
		expect(stage.body).not.toMatch(/^USER\s+(0|root)\b/im);
	});

	// Spec: specs/deployment-security.md § "Container Runtime Identity" [CONTAINER-001]
	it("passes a non-zero, env-overridable uid to both application services", () => {
		expect(serviceScalar(service("backend"), "user")).toBe(
			"${KINHIVE_BACKEND_UID:-65532}",
		);
		expect(serviceScalar(service("web"), "user")).toBe(
			"${KINHIVE_WEB_UID:-65532}",
		);
	});

	// Spec: specs/deployment-security.md § "Container Runtime Identity" [CONTAINER-001]
	it("never runs a compose service as uid 0", () => {
		for (const [name, block] of services) {
			const user = resolvedUser(block);
			if (user === undefined) {
				continue;
			}
			expect(isRootUser(user), `${name} runs as root`).toBe(false);
			expect(
				Number(/^\d+/.exec(user)?.[0]),
				`${name} names no uid`,
			).toBeGreaterThan(0);
		}
	});

	// Spec: specs/deployment-security.md § "Container Runtime Identity" [CONTAINER-001]
	it("gives the data volume to the uid the compose default names", () => {
		const backendDefault = resolveInterpolation(
			serviceScalar(service("backend"), "user") ?? "",
		);
		expect(backendDefault).not.toBe("");
		expect(roleDefaults).toMatch(
			new RegExp(`^kinhive_backend_uid: ${backendDefault}$`, "m"),
		);
		expect(roleDefaults).toMatch(/^kinhive_web_uid: 65532$/m);

		const ownership = readRepoFile(
			"infra/roles/kinhive/tasks/data-ownership.yml",
		);
		expect(ownership).toContain("{{ kinhive_backend_uid }}");
		expect(readRepoFile("infra/roles/kinhive/tasks/main.yml")).toContain(
			"include_tasks: data-ownership.yml",
		);
	});
});

describe("container surface", () => {
	const backendDockerfile = readRepoFile("packages/backend/Dockerfile");
	const webDockerfile = readRepoFile("packages/web/Dockerfile");

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-002]
	it("builds the production web image from distroless node and keeps it last", () => {
		const stagesByName = stages(webDockerfile);
		const order = [...stagesByName.keys()];
		expect(order[order.length - 1]).toBe("runtime");
		expect(stagesByName.get("runtime")?.image).toBe(
			"gcr.io/distroless/nodejs26-debian13:nonroot",
		);
		// A shell in the production image is the whole defect this pins: no
		// package install, no shell override, no package manager.
		expect(stagesByName.get("runtime")?.body).not.toMatch(/^RUN\s|^SHELL\s/im);
		const dev = stagesByName.get("runtime-dev");
		expect(dev?.image).toMatch(/^node:\$\{NODE_VERSION\}-slim$/);
		expect(dev?.body).toMatch(/^USER node$/m);
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-002]
	it("keeps the backend production stage last and gives its test flavor a shell", () => {
		const stagesByName = stages(backendDockerfile);
		const order = [...stagesByName.keys()];
		expect(order[order.length - 1]).toBe("runtime");
		expect(stagesByName.get("runtime")?.image).toBe(
			"gcr.io/distroless/cc-debian13:nonroot",
		);
		expect(stagesByName.get("runtime-dev")?.image).toBe(
			"gcr.io/distroless/cc-debian13:debug-nonroot",
		);
		// The debug base's `ENTRYPOINT ["/busybox/sh"]` would run the binary as
		// a shell script; the stage has to clear it.
		expect(stagesByName.get("runtime-dev")?.body).toMatch(/^ENTRYPOINT \[\]$/m);
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-002]
	it("drops every capability and pages the container under a privilege guard", () => {
		for (const name of ["backend", "web"]) {
			const block = service(name);
			expect(block, `${name} security_opt`).toMatch(
				/^ {4}security_opt:\n {6}- no-new-privileges=true$/m,
			);
			expect(block, `${name} cap_drop`).toMatch(/^ {4}cap_drop:\n {6}- ALL$/m);
			expect(serviceScalar(block, "pids_limit")).toBe("256");
		}
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-003]
	it("runs both application services on a read-only rootfs with a writable /tmp", () => {
		for (const name of ["backend", "web"]) {
			const block = service(name);
			expect(serviceScalar(block, "read_only"), `${name} read_only`).toBe(
				"true",
			);
			expect(sequenceEntries(block, "tmpfs"), `${name} tmpfs`).toEqual([
				"/tmp:size=64m,mode=1777",
			]);
		}
		// The perimeter proxy writes its own state on the host network, and the
		// compose-e2e rig needs a writable tree: neither carries the flag.
		expect(service("proxy")).not.toMatch(/^ {4}read_only:/m);
		expect(stripComments(readRepoFile("docker-compose.yml"))).not.toMatch(
			/read_only:/,
		);
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-003]
	it("deploys a host-built image instead of writing into a container", () => {
		const hotPatch = readRepoFile("scripts/hot-patch.sh");
		const remote = readRepoFile("scripts/hot-patch-remote.sh");
		// Docker may be addressed through the KINHIVE_DOCKER argv prefix (a
		// packaged docker accepts only its absolute path under `sudo -n`), so the
		// host-side call sites read `"${DOCKER[@]}" <verb>`. Normalise the prefix
		// back to `docker`, or neither the prohibitions below nor the build would
		// see a call made through it.
		const commands = `${hotPatch}\n${remote}`.replaceAll(
			'"${DOCKER[@]}"',
			"docker",
		);
		// A read-only rootfs refuses the write the previous hot-patch made.
		expect(commands).not.toMatch(/docker cp/);
		expect(commands).not.toMatch(/docker restart/);
		expect(commands).toMatch(/docker build/);
		// The base is the release digest the host records, never a tag.
		expect(remote).toMatch(/@sha256:/);
		// The binary reports the commit it was built from through /api/nodeInfo.
		expect(hotPatch).toMatch(/export KINHIVE_BUILD_SHA/);
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-002]
	it("starts the production web service through the image entrypoint", () => {
		const block = service("web");
		expect(serviceScalar(block, "command")).toBe('["src/server.mts"]');
		const probe = sequenceEntries(block, "test");
		expect(probe[0]).toBe("CMD");
		// PID 1 is the web server's own node on either base, so the probe names no
		// base-specific path and stays overridable; a fixed absolute node path fails here.
		expect(probe[1]).toBe("${KINHIVE_WEB_PROBE:-/proc/1/exe}");
		expect(resolveInterpolation(probe[1] ?? "")).toBe("/proc/1/exe");
		expect(probe).not.toContain("node");
		expect(probe.join(" ")).toContain("/api/nodeInfo");
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-002]
	it("builds the dev flavor in the compose-e2e rig", () => {
		const rig = stripComments(readRepoFile("docker-compose.yml"));
		const rigServices = childBlocks(topLevelBlock(rig, "services"));
		expect([...rigServices.keys()]).toEqual([
			"peer-1-data-init",
			"peer-1-backend",
			"peer-2-data-init",
			"peer-2-backend",
			"peer-1-web",
			"peer-2-web",
		]);
		// The per-peer init service ships a stock image; every service that builds from a
		// Dockerfile in this rig is built from the dev flavor.
		const built = [...rigServices].filter(([, block]) =>
			block.includes("build:"),
		);
		expect(built.map(([name]) => name)).toEqual([
			"peer-1-backend",
			"peer-2-backend",
			"peer-1-web",
			"peer-2-web",
		]);
		for (const [name, block] of built) {
			expect(block, `${name} build target`).toMatch(
				/^ {6}target: runtime-dev$/m,
			);
		}
	});

	// Spec: specs/deployment-security.md § "Container Surface" [CONTAINER-002]
	it("probes the compose-e2e web containers through PID 1, not a base-specific binary", () => {
		// ci.yml builds these images without a target, so the rig runs the
		// production (distroless) flavor in CI: a bare `node` probe cannot exec
		// there and every web container reports unhealthy.
		const rig = stripComments(readRepoFile("docker-compose.yml"));
		const rigServices = childBlocks(topLevelBlock(rig, "services"));
		for (const name of ["peer-1-web", "peer-2-web"]) {
			const probe = sequenceEntries(rigServices.get(name) ?? "", "test");
			expect(probe[0], `${name} probe command`).toBe("CMD");
			expect(probe[1], `${name} probe binary`).toBe(
				"${KINHIVE_WEB_PROBE:-/proc/1/exe}",
			);
			expect(
				probe,
				`${name} probe names no base-specific binary`,
			).not.toContain("node");
		}
	});
});

describe("base role firewall", () => {
	const defaults = readRepoFile("infra/roles/base/defaults/main.yml");
	const tasks = taskBlocks(readRepoFile("infra/roles/base/tasks/main.yml"));

	// Spec: specs/deployment-security.md § "Firewall Defaults" [FIREWALL-001]
	it("allows exactly SSH, the web port and the Iroh UDP port", () => {
		const allow = tasks.get("Allow required inbound ports") ?? "";
		expect(allow).toContain("kinhive_sshd_listen_port");
		expect(allow).toContain("kinhive_web_port");
		expect(allow).toContain("kinhive_iroh_udp_port");
		expect(allow).toContain("kinhive_extra_allow_rules");
		expect(tasks.has("Firewall default deny incoming")).toBe(true);
		expect(tasks.has("Firewall default allow outgoing")).toBe(true);
		expect(defaults).toMatch(/^kinhive_firewall_enabled: true$/m);
		expect(defaults).toMatch(/kinhive_ssh_port:.*10000 \+/);
		expect(defaults).toMatch(/kinhive_web_port:.*30000 \+/);
		expect(defaults).toMatch(/kinhive_iroh_udp_port:.*20000 \+/);
	});

	// Spec: specs/deployment-security.md § "Firewall Defaults" [FIREWALL-001]
	it("applies the allow rules before enabling the firewall", () => {
		const order = [...tasks.keys()];
		const allowIndex = order.indexOf("Allow required inbound ports");
		const enableIndex = order.indexOf("Enable firewall");
		expect(allowIndex).toBeGreaterThanOrEqual(0);
		expect(enableIndex).toBeGreaterThan(allowIndex);
		expect(tasks.get("Enable firewall")).toContain("kinhive_firewall_enabled");
	});
});

describe("live direct-path gate method", () => {
	const docs = readRepoFile("docs/10-deployment.md");

	/** The § "Live direct-path gate" section, up to the next H2. */
	function gateSection(): string {
		const start = docs.indexOf("## Live direct-path gate");
		expect(start).toBeGreaterThanOrEqual(0);
		const rest = docs.slice(start + "## Live direct-path gate".length);
		const end = rest.indexOf("\n## ");
		return end === -1 ? rest : rest.slice(0, end);
	}

	// Spec: specs/deployment-security.md § "Live Direct-Path Gate" [LIVEGATE-001]
	it("counts bytes on DOCKER-USER, which the DNATed UDP port traverses", () => {
		const section = gateSection();
		expect(section).toContain("DOCKER-USER");
		expect(section).toMatch(/`INPUT` chain never sees a byte/);
		expect(section).toContain(
			"iptables  -I DOCKER-USER -s <address> -j ACCEPT",
		);
		expect(section).toContain(
			"ip6tables -I DOCKER-USER -s <address> -j ACCEPT",
		);
	});

	// Spec: specs/deployment-security.md § "Live Direct-Path Gate" [LIVEGATE-001]
	it("names both families and how to isolate the IPv4 round", () => {
		const section = gateSection();
		expect(section).toMatch(/Both families must be measured/);
		expect(section).toContain("ip6tables -I DOCKER-USER -s <peer-v6> -j DROP");
		expect(section).toMatch(/connectionPath` is advisory/);
	});

	// Spec: specs/deployment-security.md § "Live Direct-Path Gate" [LIVEGATE-001]
	it("records the gate as met with its measured counters", () => {
		const spec = readRepoFile("specs/deployment-security.md");
		const statement = spec.slice(spec.indexOf("**LIVEGATE-001 (MUST).**"));
		const block = statement.slice(0, statement.indexOf("\n\n"));
		expect(block).toContain("**Met:**");
		expect(block).not.toContain("**Not met:**");
		expect(block).toMatch(/\d+ MB direct against \d+ KB relay on IPv6/);
		expect(block).toMatch(/\d+ MB\s+direct against \d+ KB relay on IPv4/);
	});
});
