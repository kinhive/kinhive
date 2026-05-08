import type { Component } from "ripple";
import { mount } from "ripple";

export function mountComponent<Props>(
	component: Component<Props>,
	options: { target: HTMLElement; props: Props },
) {
	return mount(component as Component, {
		target: options.target,
		props: options.props as Record<string, unknown>,
	});
}
