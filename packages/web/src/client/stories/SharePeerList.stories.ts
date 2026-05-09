import type { Meta, StoryObj } from "@storybook/html-vite";
import type { SharePeer } from "../api-contracts.mts";
import { SharePeerList } from "../components/SharePeerList.tsrx";
import { mountComponent } from "../testUtils/mountComponent.mts";

type SharePeerListArgs = {
	peers: SharePeer[];
};

function renderSharePeerList(args: SharePeerListArgs): HTMLElement {
	const target = document.createElement("div");
	target.className = "w-[min(720px,calc(100vw-2rem))]";
	mountComponent(SharePeerList, {
		target,
		props: {
			peers: args.peers,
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
	args: {
		peers: [peer],
	},
} satisfies Meta<SharePeerListArgs>;

export default meta;
type Story = StoryObj<SharePeerListArgs>;

export const WithPeerAccess: Story = {};

export const EmptyAccessList: Story = {
	args: {
		peers: [],
	},
};
