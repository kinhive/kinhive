import type { Meta, StoryObj } from "@storybook/html-vite";
import type { Share } from "../api-contracts.mts";
import { ShareCard } from "../components/ShareCard.tsrx";
import { mountComponent } from "../testUtils/mountComponent.mts";

type ShareCardArgs = {
	share: Share;
};

function renderShareCard(args: ShareCardArgs): HTMLElement {
	const target = document.createElement("div");
	target.className = "w-[min(720px,calc(100vw-2rem))]";
	mountComponent(ShareCard, {
		target,
		props: {
			share: args.share,
			onViewDetails: () => undefined,
		},
	});
	return target;
}

const meta = {
	title: "Components/ShareCard",
	render: renderShareCard,
	args: {
		share: {
			id: "share-project-docs-001",
			name: "Project Documents",
			capability: "Write",
			rootPath: "/home/alex/kinhive/project-docs",
			createdAt: null,
		},
	},
} satisfies Meta<ShareCardArgs>;

export default meta;
type Story = StoryObj<ShareCardArgs>;

export const EditableFolder: Story = {};

export const ViewOnlyFolder: Story = {
	args: {
		share: {
			id: "share-archive-002",
			name: "Design Archive",
			capability: "Read",
			rootPath: "/mnt/shared/design-archive",
			createdAt: null,
		},
	},
};
