#!/usr/bin/env node
// Generates packages/web/src/client/generated/openapi.zod.mts from
// packages/web/src/client/generated/openapi.json. The spec is the single
// source of truth: types and runtime validators both derive from it.
// JSON Schema keywords outside the supported set fail generation loudly so
// the zod mapping is extended deliberately instead of drifting silently.

import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const specPath = join(
	repoRoot,
	"packages/web/src/client/generated/openapi.json",
);
const outPath = join(
	repoRoot,
	"packages/web/src/client/generated/openapi.zod.mts",
);

const ANNOTATION_KEYWORDS = new Set(["description", "format"]);
const SUPPORTED_KEYWORDS = new Set([
	...ANNOTATION_KEYWORDS,
	"$ref",
	"type",
	"properties",
	"required",
	"items",
	"enum",
	"oneOf",
	"minimum",
	"maximum",
]);

const REF_PREFIX = "#/components/schemas/";
const RESERVED_NAMES = new Set(["z", "schemas"]);

function assertSupported(schema, context) {
	for (const key of Object.keys(schema)) {
		if (!SUPPORTED_KEYWORDS.has(key)) {
			throw new Error(
				`generate-openapi-zod: unsupported JSON Schema keyword ${JSON.stringify(key)} in ${context}. Extend scripts/generate-openapi-zod.mjs deliberately.`,
			);
		}
	}
}

function refName(ref, context) {
	if (!ref.startsWith(REF_PREFIX)) {
		throw new Error(
			`generate-openapi-zod: unsupported $ref ${JSON.stringify(ref)} in ${context}`,
		);
	}
	const name = ref.slice(REF_PREFIX.length);
	if (!/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name)) {
		throw new Error(
			`generate-openapi-zod: $ref target ${JSON.stringify(name)} is not a valid identifier`,
		);
	}
	return name;
}

function emitType(type, schema, context) {
	switch (type) {
		case "object": {
			const properties = schema.properties ?? {};
			const required = new Set(schema.required ?? []);
			const entries = Object.entries(properties).map(([key, propSchema]) => {
				const keyExpr = /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(key)
					? key
					: JSON.stringify(key);
				const valueExpr = emitSchema(propSchema, `${context}.${key}`);
				return `${keyExpr}: ${required.has(key) ? valueExpr : `${valueExpr}.optional()`}`;
			});
			return entries.length > 0
				? `z.object({\n${entries.map((entry) => `\t${entry},`).join("\n")}\n})`
				: `z.object({})`;
		}
		case "array": {
			if (schema.items === undefined) {
				throw new Error(
					`generate-openapi-zod: array without "items" in ${context}`,
				);
			}
			return `z.array(${emitSchema(schema.items, `${context}[]`)})`;
		}
		case "string": {
			const enumExpr = emitEnum(schema, context);
			return enumExpr ?? "z.string()";
		}
		case "integer":
			return emitNumber("z.number().int()", schema);
		case "number":
			return emitNumber("z.number()", schema);
		case "boolean":
			return "z.boolean()";
		case "null":
			return "z.null()";
		default:
			throw new Error(
				`generate-openapi-zod: unsupported type ${JSON.stringify(type)} in ${context}`,
			);
	}
}

function emitNumber(base, schema) {
	let expr = base;
	if (typeof schema.minimum === "number") {
		expr += `.min(${schema.minimum})`;
	}
	if (typeof schema.maximum === "number") {
		expr += `.max(${schema.maximum})`;
	}
	return expr;
}

function emitEnum(schema, context) {
	const values = schema.enum;
	if (values === undefined) {
		return null;
	}
	if (values.length === 0) {
		throw new Error(`generate-openapi-zod: empty enum in ${context}`);
	}
	if (values.every((value) => typeof value === "string")) {
		return `z.enum([${values.map((value) => JSON.stringify(value)).join(", ")}])`;
	}
	return `z.union([${values
		.map((value) => `z.literal(${JSON.stringify(value)})`)
		.join(", ")}])`;
}

function emitSchema(schema, context) {
	assertSupported(schema, context);

	let expr;
	if (typeof schema.$ref === "string") {
		expr = refName(schema.$ref, context);
	} else if (Array.isArray(schema.type)) {
		const nullable = schema.type.includes("null");
		const concrete = schema.type.filter((type) => type !== "null");
		if (concrete.length === 0) {
			expr = "z.null()";
		} else {
			const parts = concrete.map((type) =>
				emitType(type, schema, `${context} (${type})`),
			);
			expr = parts.length === 1 ? parts[0] : `z.union([${parts.join(", ")}])`;
			if (nullable) {
				expr = `${expr}.nullable()`;
			}
		}
	} else if (typeof schema.type === "string") {
		expr = emitType(schema.type, schema, context);
	} else if (schema.oneOf !== undefined) {
		expr = `z.union([${schema.oneOf
			.map((branch, index) => emitSchema(branch, `${context}.oneOf[${index}]`))
			.join(", ")}])`;
	} else {
		throw new Error(
			`generate-openapi-zod: schema with neither "type", "$ref" nor "oneOf" in ${context}`,
		);
	}

	const enumExpr = emitEnum(schema, context);
	if (enumExpr !== null) {
		expr = enumExpr;
	}
	return expr;
}

function collectRefs(schema, refs = new Set()) {
	if (Array.isArray(schema)) {
		for (const entry of schema) {
			collectRefs(entry, refs);
		}
	} else if (schema !== null && typeof schema === "object") {
		if (typeof schema.$ref === "string") {
			refs.add(refName(schema.$ref, "dependency scan"));
		}
		for (const [key, value] of Object.entries(schema)) {
			if (!ANNOTATION_KEYWORDS.has(key)) {
				collectRefs(value, refs);
			}
		}
	}
	return refs;
}

function topoSort(schemas) {
	const sorted = [];
	const state = new Map();
	const visit = (name, stack) => {
		const status = state.get(name);
		if (status === "done") return;
		if (status === "visiting") {
			throw new Error(
				`generate-openapi-zod: cyclic $ref chain ${[...stack, name].join(" -> ")}; lazy schemas would be needed`,
			);
		}
		state.set(name, "visiting");
		const deps = [...collectRefs(schemas[name])].sort();
		for (const dep of deps) {
			if (!(dep in schemas)) {
				throw new Error(
					`generate-openapi-zod: schema ${name} references missing schema ${dep}`,
				);
			}
			visit(dep, [...stack, name]);
		}
		state.set(name, "done");
		sorted.push(name);
	};
	for (const name of Object.keys(schemas)) {
		visit(name, []);
	}
	return sorted;
}

const spec = JSON.parse(readFileSync(specPath, "utf8"));
const schemas = spec.components?.schemas;
if (!schemas || typeof schemas !== "object") {
	throw new Error(
		"generate-openapi-zod: openapi.json has no components.schemas",
	);
}

const orderedNames = topoSort(schemas);
for (const name of orderedNames) {
	if (!/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name) || RESERVED_NAMES.has(name)) {
		throw new Error(
			`generate-openapi-zod: schema name ${JSON.stringify(name)} cannot be exported as an identifier`,
		);
	}
}

const declarations = orderedNames.map(
	(name) => `export const ${name} = ${emitSchema(schemas[name], name)};`,
);
const output = `// Generated by scripts/generate-openapi-zod.mjs from generated/openapi.json.
// Do not edit by hand; run \`pnpm generate:openapi\`.
import * as z from "zod";

${declarations.join("\n\n")}

export const schemas = {
${orderedNames.map((name) => `\t${name},`).join("\n")}
};
`;

writeFileSync(outPath, output);
console.log(
	`generate-openapi-zod: wrote ${orderedNames.length} schemas to ${outPath}`,
);
