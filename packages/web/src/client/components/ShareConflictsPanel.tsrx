import type {
  ConflictResolveInput,
  SyncConflictRecord,
} from "../api-contracts.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

/**
 * Sync conflicts for one Space.
 *
 * Lists every recorded conflict with its kind and both timestamps and offers
 * the three per-conflict strategies plus the two bulk ones. Resolution is
 * delegated: the caller owns the API call and the reload that follows it, so
 * the panel only reports which strategy was chosen for which path.
 */
export function ShareConflictsPanel({
  conflicts,
  onResolve,
  onResolveAll,
}: {
  conflicts: Reactive<SyncConflictRecord[]>;
  onResolve: (
    relativePath: string,
    kind: ConflictResolveInput["kind"],
    strategy: ConflictResolveInput["strategy"],
  ) => void;
  onResolveAll: (strategy: ConflictResolveInput["strategy"]) => void;
}) @{
  <div>
    <div class="mb-3">
      <div class="text-(--color-danger) mb-1 font-semibold">
        {`${read(conflicts).length} ${
          read(conflicts).length === 1 ? t("conflict.one") : t("conflict.many")
        }`}
      </div>
      <p class="text-xs text-(--color-text-muted)">
        {t("details.conflictsIntro")}
      </p>
      @if (read(conflicts).length > 1) {
        <div class="flex gap-2 mt-2">
          <button
            class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
            onClick={() => onResolveAll("keep_local")}
          >
            {t("details.resolveAllLocal")}
          </button>
          <button
            class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
            onClick={() => onResolveAll("keep_remote")}
          >
            {t("details.resolveAllRemote")}
          </button>
        </div>
      }
    </div>
    <ul class="space-y-2">
      @for (const c of read(conflicts); key c.relativePath) {
        <li class="bg-(--color-danger-bg) border border-(--color-danger-border) rounded-xl p-3 text-sm">
          <div class="flex items-start justify-between gap-2">
            <div class="min-w-0">
              <p class="font-mono text-xs text-(--color-text-heading) break-all">
                {c.relativePath}
              </p>
              <p class="text-xs text-(--color-text-muted) mt-1">{c.details}</p>
              <p class="text-xs text-(--color-text-muted) mt-1">
                {tf("details.conflictTimes", {
                  created: new Date(c.createdAt).toLocaleString(),
                  updated: new Date(c.updatedAt).toLocaleString(),
                })}
              </p>
            </div>
            <span class="px-2 py-0.5 rounded text-[10px] font-bold border bg-(--color-danger-bg) text-(--color-danger) border-(--color-danger-border) shrink-0">
              {c.kind}
            </span>
          </div>
          <div class="flex gap-2 mt-2">
            <button
              class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
              onClick={() => onResolve(c.relativePath, c.kind, "keep_local")}
            >
              {t("details.keepLocal")}
            </button>
            <button
              class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
              onClick={() => onResolve(c.relativePath, c.kind, "keep_remote")}
            >
              {t("details.keepRemote")}
            </button>
            <button
              class="px-2 py-1 rounded text-xs bg-(--color-surface) border border-(--color-border) hover:bg-(--color-surface-hover)"
              onClick={() => onResolve(c.relativePath, c.kind, "keep_both")}
            >
              {t("details.keepBoth")}
            </button>
          </div>
        </li>
      }
    </ul>
  </div>
}
