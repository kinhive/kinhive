// Module declaration for .tsrx (Ripple) component files.
// The Ripple Vite plugin compiles these at build time; this declaration
// satisfies tsc for the single .mts → .tsrx import boundary.
declare module "*.tsrx" {
	export const App: () => void;
}
