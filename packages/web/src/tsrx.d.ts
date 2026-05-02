// Module declaration for .tsrx (Ripple) component files.
// The Ripple Vite plugin compiles these at build time; this declaration
// satisfies tsc for .mts → .tsrx import boundaries.
// The Ripple VS Code extension provides actual type checking for .tsrx files.
declare module "*.tsrx" {
	// biome-ignore: Allow any for generic .tsrx module declaration
	const component: any;
	export default component;
	// Allow any named export from .tsrx modules
	export const App: any;
	export const ErrorDisplay: any;
	export const OverviewTab: any;
	export const TicketsTab: any;
	export const PeersTab: any;
	export const MountsTab: any;
	export const CommandPalette: any;
	export const ShareDetails: any;
	export const ShareCard: any;
	export const ShareList: any;
	export const SharePeerList: any;
	export const ShareSyncStatus: any;
	export const CreateShareForm: any;
	export const JoinShareForm: any;
	export const IssueTicketForm: any;
	export const ActivityStream: any;
	export const MountQuickSelect: any;
	export const ThemeToggle: any;
	export const useShares: any;
	export const useTickets: any;
	export const usePeers: any;
	export const useActivity: any;
	export const useNodeInfo: any;
	export const useMounts: any;
}
