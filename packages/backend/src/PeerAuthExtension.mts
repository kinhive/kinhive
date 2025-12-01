import * as ed from "@noble/ed25519";
import type { TrustedPeersMap } from "./PeerAuth.mts";
import type { Wire } from "./types/WebTorrentWrapper.mts";

// BEP 10 Extension Protocol implementation for peer authentication
// Extension name: "p2p_auth" (peer-to-peer authentication)

const EXTENSION_NAME = "p2p_auth";
const AUTH_TIMEOUT_MS = 5000; // 5 seconds to complete authentication
const NONCE_SIZE = 32; // 32 bytes random nonce

// Extension message types
const MSG_HELLO = 0; // Send public key
const MSG_CHALLENGE = 1; // Send nonce to be signed
const MSG_RESPONSE = 2; // Send signature of nonce
const MSG_VERIFIED = 3; // Authentication successful


interface ExtensionContext {
	wire: Wire;
	authenticated: boolean;
	localNonce?: Uint8Array;
	remotePubKey?: Uint8Array;
	remoteNonce?: Uint8Array;
	timeoutHandle?: NodeJS.Timeout;
}

/**
 * Create a peer authentication extension factory
 * @param privateKeyHex Our Ed25519 private key (64 hex chars)
 * @param trustedPeers Map of trusted peer IDs to their public keys
 * @returns Extension function for use with wire.use()
 */
export function createPeerAuthExtension(
	privateKeyHex: string,
	trustedPeers: TrustedPeersMap,
) {
	const privateKey = Buffer.from(privateKeyHex, "hex");

	return function peerAuthExtension(wire: Wire) {
		const ctx: ExtensionContext = {
			wire,
			authenticated: false,
		};

		// Get our public key and initialize authentication
		let publicKey: Uint8Array;
		(async () => {
			try {
				publicKey = await ed.getPublicKeyAsync(privateKey);

				// Set timeout for authentication
				ctx.timeoutHandle = setTimeout(() => {
					if (!ctx.authenticated) {
						console.warn(
							`[Auth] Timeout waiting for authentication from ${wire.peerId || "unknown"} (${wire.remoteAddress}:${wire.remotePort})`,
						);
						wire.destroy();
					}
				}, AUTH_TIMEOUT_MS);

				// Send our public key immediately
				sendHello(wire, publicKey);
			} catch (err) {
				console.error("[Auth] Failed to get public key:", err);
				wire.destroy();
			}
		})();

		// Handle incoming extension messages
		wire.on(EXTENSION_NAME, async (buf: Buffer) => {
			if (buf.length === 0) return;

			const msgType = buf[0];

			try {
				switch (msgType) {
					case MSG_HELLO:
						await handleHello(ctx, privateKey, trustedPeers, buf.subarray(1));
						break;
					case MSG_CHALLENGE:
						await handleChallenge(ctx, privateKey, buf.subarray(1));
						break;
					case MSG_RESPONSE:
						await handleResponse(ctx, buf.subarray(1));
						break;
					case MSG_VERIFIED:
						handleVerified(ctx);
						break;
					default:
						console.warn(`[Auth] Unknown message type: ${msgType}`);
				}
			} catch (err) {
				console.error(
					`[Auth] Error handling message type ${msgType}:`,
					err instanceof Error ? err.message : String(err),
				);
				wire.destroy();
			}
		});

		// Clean up timeout on close
		wire.on("close", () => {
			if (ctx.timeoutHandle) {
				clearTimeout(ctx.timeoutHandle);
			}
		});
	};
}

function sendHello(wire: Wire, publicKey: Uint8Array) {
	const buf = Buffer.allocUnsafe(1 + publicKey.length);
	buf[0] = MSG_HELLO;
	Buffer.from(publicKey).copy(buf, 1);
	wire.extended(EXTENSION_NAME, buf);
}

async function handleHello(
	ctx: ExtensionContext,
	_privateKey: Uint8Array,
	trustedPeers: TrustedPeersMap,
	data: Buffer,
) {
	if (data.length !== 32) {
		throw new Error(`Invalid HELLO message: expected 32 bytes, got ${data.length}`);
	}

	ctx.remotePubKey = new Uint8Array(data);
	const remotePubKeyHex = Buffer.from(ctx.remotePubKey).toString("hex");

	// Check if this peer is trusted
	const trustedKey = trustedPeers[ctx.wire.peerId];
	if (!trustedKey) {
		console.warn(
			`[Auth] Rejecting untrusted peer ${ctx.wire.peerId} (${ctx.wire.remoteAddress}:${ctx.wire.remotePort})`,
		);
		ctx.wire.destroy();
		return;
	}

	if (trustedKey.toLowerCase() !== remotePubKeyHex.toLowerCase()) {
		console.warn(
			`[Auth] Public key mismatch for peer ${ctx.wire.peerId}. Expected ${trustedKey}, got ${remotePubKeyHex}`,
		);
		ctx.wire.destroy();
		return;
	}

	// Generate and send challenge
	ctx.localNonce = crypto.getRandomValues(new Uint8Array(NONCE_SIZE)); // 32 random bytes
	const buf = Buffer.allocUnsafe(1 + ctx.localNonce.length);
	buf[0] = MSG_CHALLENGE;
	Buffer.from(ctx.localNonce).copy(buf, 1);
	ctx.wire.extended(EXTENSION_NAME, buf);
}

async function handleChallenge(
	ctx: ExtensionContext,
	privateKey: Uint8Array,
	data: Buffer,
) {
	if (data.length !== NONCE_SIZE) {
		throw new Error(
			`Invalid CHALLENGE message: expected ${NONCE_SIZE} bytes, got ${data.length}`,
		);
	}

	const remoteNonce = new Uint8Array(data);

	// Sign the nonce
	const signature = await ed.signAsync(remoteNonce, privateKey);

	// Send response
	const buf = Buffer.allocUnsafe(1 + signature.length);
	buf[0] = MSG_RESPONSE;
	Buffer.from(signature).copy(buf, 1);
	ctx.wire.extended(EXTENSION_NAME, buf);
}

async function handleResponse(ctx: ExtensionContext, data: Buffer) {
	if (data.length !== 64) {
		throw new Error(`Invalid RESPONSE message: expected 64 bytes, got ${data.length}`);
	}

	if (!ctx.localNonce || !ctx.remotePubKey) {
		throw new Error("Received RESPONSE before sending CHALLENGE");
	}

	const signature = new Uint8Array(data);

	// Verify the signature
	const valid = await ed.verifyAsync(
		signature,
		ctx.localNonce,
		ctx.remotePubKey,
	);

	if (!valid) {
		console.warn(
			`[Auth] Invalid signature from peer ${ctx.wire.peerId} (${ctx.wire.remoteAddress}:${ctx.wire.remotePort})`,
		);
		ctx.wire.destroy();
		return;
	}

	// Authentication successful
	ctx.authenticated = true;
	if (ctx.timeoutHandle) {
		clearTimeout(ctx.timeoutHandle);
	}

	// Send verified message
	const buf = Buffer.from([MSG_VERIFIED]);
	ctx.wire.extended(EXTENSION_NAME, buf);

	console.log(
		`[Auth] Successfully authenticated peer ${ctx.wire.peerId} (${ctx.wire.remoteAddress}:${ctx.wire.remotePort})`,
	);
}

function handleVerified(ctx: ExtensionContext) {
	// Remote peer confirmed our authentication
	console.log(
		`[Auth] Mutual authentication complete with ${ctx.wire.peerId} (${ctx.wire.remoteAddress}:${ctx.wire.remotePort})`,
	);
}
