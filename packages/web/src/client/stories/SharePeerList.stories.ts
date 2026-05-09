import type { Meta, StoryObj } from "@storybook/html-vite";
import type { SharePeer } from "../api-contracts.mts";
import { SharePeerList } from "../components/SharePeerList.tsrx";
import { mountComponent } from "../testUtils/mountComponent.mts";

type SharePeerListArgs = {
	showPeer: boolean;
	peerId: string;
	capability: "Read" | "Write";
	connectionPath: "unknown" | "direct" | "relay";
	transferDirection: "upload" | "download" | "bidirectional" | "idle";
	syncState: "syncing" | "completed" | "error" | "idle";
};

function renderSharePeerList(args: SharePeerListArgs): HTMLElement {
	const target = document.createElement("div");
	target.className = "w-[min(720px,calc(100vw-2rem))]";
	const peers: SharePeer[] = args.showPeer
		? [
				{
					peerId: args.peerId,
					capability: args.capability,
					connectionPath: args.connectionPath,
					transferDirection: args.transferDirection,
					syncState: args.syncState,
				},
			]
		: [];
	mountComponent(SharePeerList, {
		target,
		props: {
			peers,
			onRevoke: () => undefined,
			onCapabilityChange: () => undefined,
		},
	});
	return target;
}

const peer: SharePeer = {
	peerId: "peer-alpha-1234567890",
	capability: "Read",
	connectionPath: "relay",
	transferDirection: "download",
	syncState: "completed",
};

const meta = {
	title: "Components/SharePeerList",
	render: renderSharePeerList,
	argTypes: {
		showPeer: { control: "boolean" },
		capability: {
			control: { type: "inline-radio" },
			options: ["Read", "Write"],
		},
		connectionPath: {
			control: { type: "select" },
			options: ["unknown", "direct", "relay"],
		},
		transferDirection: {
			control: { type: "select" },
			options: ["idle", "upload", "download", "bidirectional"],
		},
		syncState: {
			control: { type: "select" },
			options: ["idle", "syncing", "completed", "error"],
		},
	},
	args: {
		showPeer: true,
		peerId: peer.peerId,
		capability: peer.capability,
		connectionPath: peer.connectionPath,
		transferDirection: peer.transferDirection,
		syncState: peer.syncState,
	},
} satisfies Meta<SharePeerListArgs>;

export default meta;
type Story = StoryObj<SharePeerListArgs>;

export const WithPeerAccess: Story = {};

export const EmptyAccessList: Story = {
	args: {
		showPeer: false,
		peerId: peer.peerId,
		capability: peer.capability,
		connectionPath: peer.connectionPath,
		transferDirection: peer.transferDirection,
		syncState: peer.syncState,
	},
};
