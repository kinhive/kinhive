import {
  useHomeSummary,
  type HomeSummary,
} from "../home/homeSummaryStore.tsrx";

/**
 * Test-only mount point for `useHomeSummary`.
 *
 * The store registers its polls through `effect`, which requires an active
 * component context; a plain unit test cannot call the hook directly. Mounting
 * this component gives the store that context and hands the live summary back
 * through the module-level slot, so a test drives the same code the app runs.
 */

let current: HomeSummary | null = null;

export function probeSummary(): HomeSummary {
  if (!current) throw new Error("HomeSummaryProbe is not mounted");
  return current;
}

export function clearSummaryProbe(): void {
  current = null;
}

export function HomeSummaryProbe() @{
  current = useHomeSummary();

  <span data-testid="HomeSummaryProbe" />
}
