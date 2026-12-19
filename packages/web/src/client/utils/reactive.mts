import { isTracked, type Derived } from "ripple";

/**
 * A component prop that is either a plain snapshot or a live tracked value.
 *
 * Ripple 0.6 evaluates component props once, so a parent that expects a child
 * to follow a change passes a `Tracked` or `Derived` handle. Presentational
 * tests can keep passing plain data. `read` returns the current value and,
 * inside a reactive scope, subscribes to updates.
 */
export type Reactive<T> = T | Derived<T>;

export function read<T>(value: Reactive<T>): T;
export function read<T>(value: Reactive<T> | undefined): T | undefined;
export function read<T>(value: Reactive<T> | undefined): T | undefined {
	if (value === undefined) return undefined;
	return isTracked(value) ? (value as Derived<T>).value : (value as T);
}
