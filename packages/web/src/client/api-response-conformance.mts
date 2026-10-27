import type * as z from "zod";
import type { components } from "./generated/openapi.d.ts";
import type { schemas } from "./generated/openapi.zod.mts";

// Compile-time proof that the generated zod validators infer exactly the
// types that openapi.d.ts declares. Enforced by `pnpm --filter
// @kinhive/web build` (tsconfig.build.json type-checks this file); a
// generator regression fails the build before any runtime code is affected.

type SpecSchemas = components["schemas"];
type ZodSchemas = typeof schemas;

type MutuallyAssignable<A, B> = [A] extends [B]
	? [B] extends [A]
		? true
		: false
	: false;
type Assert<T extends true> = T;
type AssertNever<T extends never> = T;

type MissingFromZod = AssertNever<Exclude<keyof SpecSchemas, keyof ZodSchemas>>;
type ExtraInZod = AssertNever<Exclude<keyof ZodSchemas, keyof SpecSchemas>>;

type InferredSchemas = {
	[K in keyof SpecSchemas]: ZodSchemas[K] extends z.ZodType<infer Output>
		? Output
		: never;
};

export type SchemaKeysMatch = [MissingFromZod, ExtraInZod];
export type SchemasConform = Assert<
	MutuallyAssignable<InferredSchemas, SpecSchemas>
>;
