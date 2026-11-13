import { track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import {
  fetchDiagnosticsBundle,
  saveBlob,
} from "../utils/diagnosticsExport.mts";
import { isDirectoryMount } from "../utils/mountUtils.mts";

export component SettingsTab(&{
  mounts,
  mountsLoading,
  mountsError,
}: {
  mounts: MountInfo[];
  mountsLoading: boolean;
  mountsError: string | null;
}) {
  const locations = mounts.filter(isDirectoryMount);
  let &[exportState] = track<"idle" | "saving" | "saved" | "failed">("idle");

  async function exportDiagnostics() {
    exportState = "saving";
    try {
      const bundle = await fetchDiagnosticsBundle();
      saveBlob(bundle.blob, bundle.filename);
      exportState = "saved";
    } catch {
      exportState = "failed";
    }
  }

  <div class="space-y-4">
    <div class="panel p-5 space-y-3">
      <h2 class="text-lg font-semibold text-(--color-text-heading)">
        {t("settings.locations")}
      </h2>
      if (mountsLoading) {
        <p class="text-sm text-(--color-text-muted)">
          {t("storage.inspecting")}
        </p>
      } else if (mountsError) {
        <p class="text-sm text-rose-700">{mountsError}</p>
      } else if (locations.length === 0) {
        <p class="text-sm text-(--color-text-muted)">{t("storage.empty")}</p>
      } else {
        <div class="space-y-2">
          for (const mount of locations; key `${mount.source}-${mount.target}`) {
            <div class="action-row">
              <div class="min-w-0">
                <p
                  class="text-sm font-semibold text-(--color-text-heading) truncate"
                >
                  {mount.target}
                </p>
                <details>
                  <summary
                    class="min-h-11 flex items-center text-xs font-semibold text-(--color-text-muted) cursor-pointer"
                  >
                    {t("device.tech")}
                  </summary>
                  <p class="text-xs text-(--color-text-muted) break-all">
                    {`${mount.source} · ${mount.fsType}`}
                  </p>
                </details>
              </div>
              <span
                class={`shrink-0 px-2 py-1 rounded text-xs font-semibold ${
                  mount.isReadOnly
                    ? "bg-(--color-danger-bg) text-(--color-danger) border border-(--color-danger-border)"
                    : "bg-(--color-success-bg) text-(--color-success) border border-(--color-success-border)"
                }`}
              >
                {mount.isReadOnly
                  ? t("storage.readOnly")
                  : t("storage.readWrite")}
              </span>
            </div>
          }
        </div>
      }
    </div>

    <div class="panel p-5 space-y-3">
      <h2 class="text-lg font-semibold text-(--color-text-heading)">
        {t("settings.diagnostics")}
      </h2>
      <p class="text-sm text-(--color-text-muted)">
        {t("settings.diagnosticsBody")}
      </p>
      <button
        type="button"
        class="action-secondary"
        disabled={exportState === "saving"}
        onClick={exportDiagnostics}
      >
        {t("settings.exportDiagnostics")}
      </button>
      if (exportState === "saved") {
        <p class="text-sm text-(--color-text-muted)">
          {t("settings.exportSaved")}
        </p>
      } else if (exportState === "failed") {
        <p class="text-sm text-rose-700">{t("settings.exportFailed")}</p>
      }
    </div>
  </div>
}
