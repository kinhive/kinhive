import * as fs from "node:fs";
import * as ed from "@noble/ed25519";

export interface TrustedPeersMap {
	[peerId: string]: string; // peerId -> hex-encoded public key
}

/**
 * Generate a new Ed25519 keypair
 * @returns Object with privateKey and publicKey as hex strings
 */
export async function generateKeypair(): Promise<{
	privateKey: string;
	publicKey: string;
}> {
	const privateKey = ed.utils.randomSecretKey();
	const publicKey = await ed.getPublicKeyAsync(privateKey);

	return {
		privateKey: Buffer.from(privateKey).toString("hex"),
		publicKey: Buffer.from(publicKey).toString("hex"),
	};
}

/**
 * Load trusted peers from JSON file
 * @param filePath Path to JSON file containing trusted peers
 * @returns Map of peerId to public key (hex)
 */
export function loadTrustedPeers(filePath: string): TrustedPeersMap {
	if (!fs.existsSync(filePath)) {
		console.warn(
			`Trusted peers file not found: ${filePath}. No peers will be trusted.`,
		);
		return {};
	}

	try {
		const content = fs.readFileSync(filePath, "utf-8");
		const parsed = JSON.parse(content);

		if (typeof parsed !== "object" || Array.isArray(parsed)) {
			throw new Error("Trusted peers file must contain a JSON object");
		}

		// Validate that all values are hex strings
		for (const [peerId, pubKey] of Object.entries(parsed)) {
			if (typeof pubKey !== "string") {
				throw new Error(
					`Invalid public key for peer ${peerId}: must be a hex string`,
				);
			}
			if (!/^[0-9a-fA-F]{64}$/.test(pubKey)) {
				throw new Error(
					`Invalid public key for peer ${peerId}: must be 64 hex characters (32 bytes)`,
				);
			}
		}

		console.log(`Loaded ${Object.keys(parsed).length} trusted peers`);
		return parsed as TrustedPeersMap;
	} catch (err) {
		throw new Error(
			`Failed to load trusted peers from ${filePath}: ${err instanceof Error ? err.message : String(err)}`,
		);
	}
}

/**
 * Validate that a private key is valid Ed25519 format
 * @param privateKeyHex Private key as hex string
 * @returns true if valid
 */
export function validatePrivateKey(privateKeyHex: string): boolean {
	if (!/^[0-9a-fA-F]{64}$/.test(privateKeyHex)) {
		return false;
	}

	try {
		const keyBytes = Buffer.from(privateKeyHex, "hex");
		if (keyBytes.length !== 32) {
			return false;
		}
		return true;
	} catch {
		return false;
	}
}

/**
 * Get public key from private key
 * @param privateKeyHex Private key as hex string
 * @returns Public key as hex string
 */
export async function getPublicKey(privateKeyHex: string): Promise<string> {
	const privateKeyBytes = Buffer.from(privateKeyHex, "hex");
	const publicKeyBytes = await ed.getPublicKeyAsync(privateKeyBytes);
	return Buffer.from(publicKeyBytes).toString("hex");
}
