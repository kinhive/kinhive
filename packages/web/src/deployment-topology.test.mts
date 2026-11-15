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
