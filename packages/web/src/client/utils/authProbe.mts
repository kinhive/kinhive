import { hasAdminToken } from "./adminToken.mts";

/** How the backend's auth plane answered a credential-free probe. */
export type AuthPlane = "delegated" | "token-required" | "unreachable";

/** The screen the app boots into. */
export type StartupScreen = "app" | "gate";

/**
 * Probe `GET /api/nodeInfo` with no `Authorization` header of our own (the
 * browser still attaches any cached proxy credentials). `delegated` means an
 * upstream proxy authenticated the request on our behalf; `token-required`
 * means the admin-token gate is enforcing; `unreachable` is inconclusive.
 */
export async function probeAuthPlane(): Promise<AuthPlane> {
	try {
		const response = await fetch("/api/nodeInfo");
		if (response.status === 200) {
			return "delegated";
		}
		if (response.status === 401) {
			return "token-required";
		}
		return "unreachable";
	} catch {
		return "unreachable";
	}
}

/**
 * Probe-first gate: with no stored admin token, the live auth plane decides the
 * startup screen, so proxy-delegated auth (the perimeter injects the credential
 * upstream) boots the app without the in-app token prompt. A stored token keeps
 * the direct path; anything inconclusive falls back to the gate.
 */
export async function resolveStartupAuth(): Promise<StartupScreen> {
	if (hasAdminToken()) {
		return "app";
	}
	return (await probeAuthPlane()) === "delegated" ? "app" : "gate";
}
