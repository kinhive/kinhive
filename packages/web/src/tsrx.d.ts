// Fallback ambient module for .tsrx (Ripple) files.
// The @tsrx/typescript-plugin (configured in tsconfig.json) provides full
// type information for .tsrx imports. This declaration acts as a safety net
// for any tooling that bypasses the plugin (e.g. plain tsc without plugins).
declare module "*.tsrx" {
	const component: () => void;
	export default component;
	// Named exports are resolved by @tsrx/typescript-plugin at typecheck time.
}

// CSS imports (Vite handles these at build time).
declare module "*.css" {
	const content: string;
	export default content;
}
