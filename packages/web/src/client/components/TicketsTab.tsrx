import type { IssuedTicket, JoinedTicket, Share } from "../api-contracts.mts";

export component TicketsTab(&{
	issuedTickets,
	joinedTickets,
	ticketsError,
	onRevokeTicket,
	shares,
}: {
	issuedTickets: IssuedTicket[];
	joinedTickets: JoinedTicket[];
	ticketsError: string | null;
	onRevokeTicket: (id: string) => void;
	shares: Share[];
}) {
	const sharesById = new Map(shares.map((share) => [share.id, share]));

	function shareName(shareId: string): string {
		const s = sharesById.get(shareId);
		return s?.name ?? s?.rootPath ?? shareId.slice(0, 8);
	}

	<div class="panel p-5 space-y-4">
		<h2
			class="text-lg font-semibold text-(--color-text-heading)"
		>"Active Links"</h2>
		if (ticketsError) {
			<p class="text-sm text-rose-700">{ticketsError}</p>
		}
		if (issuedTickets.length === 0) {
			<p class="text-sm text-(--color-text-muted)">"No active links yet."</p>
		} else {
			<div class="space-y-2">
				for (const t of issuedTickets; key t.id) {
					<div class="ticket-row">
						<div class="min-w-0">
							<p class="text-sm font-medium text-(--color-text-heading)">
								{`${t.mode === "Read" ? "View-only" : "Edit"} link · ${
									t.status === "pending" ? "active" : t.status
								} · ${t.constraintsLabel}`}
							</p>
							<p class="text-xs text-(--color-text-muted)">
								{`Folder: ${shareName(t.shareId)} · Uses: ${t.useCount}`}
							</p>
							<p class="text-xs font-mono text-(--color-text-muted) truncate">
								{t.ticket.slice(0, 16) + "…"}
							</p>
						</div>
						<button
							class="action-danger"
							onClick={() => {
								onRevokeTicket(t.id);
							}}
							disabled={t.status !== "pending"}
						>"Disable"</button>
					</div>
				}
			</div>
		}
	</div>

	<div class="panel p-5 space-y-4">
		<h2
			class="text-lg font-semibold text-(--color-text-heading)"
		>"Shared with me"</h2>
		if (joinedTickets.length === 0) {
			<p
				class="text-sm text-(--color-text-muted)"
			>"Nothing shared with you yet."</p>
		} else {
			<div class="space-y-2">
				for (const t of joinedTickets; key t.id) {
					<div class="ticket-row">
						<div>
							<p class="text-sm font-medium text-(--color-text-heading)">
								{`Share ${t.shareId}`}
							</p>
							<p class="text-xs text-(--color-text-muted)">
								{`Destination: ${t.rootPath || "none provided"}`}
							</p>
						</div>
						<p class="text-xs text-(--color-text-muted)">
							{new Date(t.joinedAt).toLocaleString()}
						</p>
					</div>
				}
			</div>
		}
	</div>
}
