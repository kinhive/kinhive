import { ShareCard } from "./ShareCard.tsrx";
import type { Share } from "../api-contracts.mts";

export component ShareList(&{
	shares,
	lastError,
	onSelectShare,
}: {
	shares: Share[];
	lastError: string | null;
	onSelectShare: (shareId: string) => void;
}) {
	<div class="grid gap-4">
		if (shares.length === 0 && (!lastError || lastError === "null")) {
			<div
				class="empty-state py-20 flex flex-col items-center justify-center gap-4 text-center"
			>
				<div class="text-5xl opacity-30 text-(--color-text-secondary)">"◌"</div>
				<div
					class="text-xl text-(--color-text-heading) font-medium"
				>"No shared folders yet"</div>
				<div
					class="text-sm text-(--color-text-secondary)"
				>"Create a folder or add a shared folder from the top bar."</div>
			</div>
		} else {
			for (const s of shares; key s.id) {
				<ShareCard
					share={s}
					onViewDetails={() => {
						onSelectShare(s.id);
					}}
				/>
			}
		}
	</div>
}
