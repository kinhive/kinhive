import { effect, track } from "ripple";
import {
	isCommandPaletteShortcut,
	onGlobalKeydown,
} from "../utils/platform.mts";

type WorkspaceTab = "overview" | "shares" | "tickets" | "peers" | "mounts";

type CommandAction = {
	label: string;
	run: () => void;
};

export component CommandPalette(&{
	onNavigate,
	onOpenCreate,
	onOpenJoin,
}: {
	onNavigate: (tab: WorkspaceTab) => void;
	onOpenCreate: () => void;
	onOpenJoin: () => void;
}) {
	let &[isOpen] = track(false);
	let &[filter] = track("");

	const actions: CommandAction[] = [
		{
			label: "Go to Status",
			run: () => {
				onNavigate("overview");
			},
		},
		{
			label: "Go to Folders",
			run: () => {
				onNavigate("shares");
			},
		},
		{
			label: "Go to Links",
			run: () => {
				onNavigate("tickets");
			},
		},
		{
			label: "Go to People",
			run: () => {
				onNavigate("peers");
			},
		},
		{
			label: "Go to Storage",
			run: () => {
				onNavigate("mounts");
			},
		},
		{
			label: "New Folder",
			run: () => {
				onOpenCreate();
			},
		},
		{
			label: "Add Shared Folder",
			run: () => {
				onOpenJoin();
			},
		},
	];

	function runCommand(action: CommandAction) {
		action.run();
		isOpen = false;
		filter = "";
	}

	effect(() => {
		return onGlobalKeydown((event) => {
			if (!isCommandPaletteShortcut(event)) return;
			event.preventDefault();
			isOpen = !isOpen;
			if (!isOpen) {
				filter = "";
			}
		});
	});

	if (isOpen) {
		<div
			class="fixed inset-0 bg-(--color-overlay) backdrop-blur-sm z-50 flex items-start justify-center pt-24 px-4"
			onClick={() => {
				isOpen = false;
				filter = "";
			}}
		>
			<div
				class="w-full max-w-xl panel p-4"
				onClick={(e) => e.stopPropagation()}
			>
				<input
					class="field-input"
					type="text"
					value={filter}
					onInput={(e) => {
						filter = (e.target as HTMLInputElement).value;
					}}
					placeholder="Type a command..."
				/>
				<div class="mt-3 space-y-2 max-h-72 overflow-y-auto">
					for (const action of actions.filter(
						(a) => a.label.toLowerCase().includes(filter.toLowerCase()),
					); key action.label) {
						<button
							class="ticket-row w-full text-left"
							onClick={() => runCommand(action)}
						>
							{action.label}
						</button>
					}
				</div>
			</div>
		</div>
	}
}
