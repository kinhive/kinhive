import type { MountInfo } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";

export component MountsTab(&{
  mounts,
  mountsLoading,
  mountsError,
}: {
  mounts: MountInfo[];
  mountsLoading: boolean;
  mountsError: string | null;
}) {
  <div class="panel p-5 space-y-3">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("nav.settings")}
    </h2>
    if (mountsLoading) {
      <p class="text-sm text-(--color-text-muted)">{t("storage.inspecting")}</p>
    } else if (mountsError) {
      <p class="text-sm text-rose-700">{mountsError}</p>
    } else if (mounts.length === 0) {
      <p class="text-sm text-(--color-text-muted)">{t("storage.empty")}</p>
    } else {
      <div class="space-y-2">
        for (const mount of mounts; key `${mount.source}-${mount.target}`) {
          <div class="action-row">
            <div>
              <p class="text-sm font-semibold text-(--color-text-heading)">
                {mount.target}
              </p>
              <p class="text-xs text-(--color-text-muted)">
                {`${mount.source} · ${mount.fsType}`}
              </p>
            </div>
            <span
              class={`px-2 py-1 rounded text-xs font-semibold ${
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
}
