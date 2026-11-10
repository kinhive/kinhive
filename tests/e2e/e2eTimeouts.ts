const isCi = process.env.CI === "true";

export function timeoutFor(localMs: number, ciMs = localMs): number {
	return isCi ? ciMs : localMs;
}

export const E2E_TIMEOUTS = {
	peerServersReady: timeoutFor(20_000, 60_000),
	adminGate: timeoutFor(10_000, 20_000),
	waitForSharesReady: timeoutFor(4_000, 10_000),
	openShareDetails: timeoutFor(5_000, 15_000),
	ticketTextarea: timeoutFor(8_000, 30_000),
	fileSyncWait: timeoutFor(10_000, 45_000),
	pageCreateShare: timeoutFor(20_000, 30_000),
	pageJoinTicket: timeoutFor(30_000, 60_000),
	pageSyncFile: timeoutFor(45_000, 90_000),
	composeCreateLink: timeoutFor(20_000, 30_000),
	composeSyncFile: timeoutFor(60_000, 120_000),
	detailsFadeOut: timeoutFor(4_000, 5_000),
} as const;
