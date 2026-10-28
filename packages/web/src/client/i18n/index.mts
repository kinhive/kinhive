import { en, type Dictionary, type DictionaryKey } from "./en.mts";
import { pl } from "./pl.mts";

const dictionaries: Record<"en" | "pl", Dictionary> = { en, pl };

// The product ships the Polish labels; en.mts stays the code/fallback
// dictionary. Switching the active language is this one line.
const active: Dictionary = dictionaries.pl;

export type { Dictionary, DictionaryKey };

export function t(key: DictionaryKey): string {
	return active[key];
}

export function tf(
	key: DictionaryKey,
	vars: Record<string, string | number>,
): string {
	return Object.entries(vars).reduce(
		(text, [name, value]) => text.replaceAll(`{${name}}`, String(value)),
		t(key),
	);
}
