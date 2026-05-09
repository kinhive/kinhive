import type { Meta, StoryObj } from "@storybook/html-vite";
import type { Share } from "../api-contracts.mts";
import { ShareCard } from "../components/ShareCard.tsrx";
import { mountComponent } from "../testUtils/mountComponent.mts";

type ShareCardArgs = {
	id: string;
	name: string;
	capability: "Read" | "Write";
	rootPath: string;
};

function renderShareCard(args: ShareCardArgs): HTMLElement {
	const target = document.createElement("div");
	target.className = "w-[min(720px,calc(100vw-2rem))]";
	const share: Share = {
		id: args.id,
		name: args.name,
		capability: args.capability,
		rootPath: args.rootPath,
		createdAt: null,
	};
	mountComponent(ShareCard, {
		target,
		props: {
			share,
			onViewDetails: () => undefined,
		},
	});
	return target;
}

const meta = {
	title: "Components/ShareCard",
	render: renderShareCard,
	argTypes: {
		capability: {
			control: { type: "inline-radio" },
			options: ["Read", "Write"],
		},
	},
	args: {
		id: "share-project-docs-001",
		name: "Project Documents",
		capability: "Write",
		rootPath: "/home/alex/kinhive/project-docs",
	},
} satisfies Meta<ShareCardArgs>;

export default meta;
type Story = StoryObj<ShareCardArgs>;

export const EditableFolder: Story = {};

export const ViewOnlyFolder: Story = {
	args: {
		id: "share-archive-002",
		name: "Design Archive",
		capability: "Read",
		rootPath: "/mnt/shared/design-archive",
	},
};
