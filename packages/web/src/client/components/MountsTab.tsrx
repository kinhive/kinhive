import type { MountInfo } from "../api-contracts.mts";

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
    <h2
      class="text-lg font-semibold text-[var(--color-text-heading)]"
    >"Mounted Storage"</h2>
    if (mountsLoading) {
      <p
        class="text-sm text-[var(--color-text-muted)]"
      >"Inspecting mounts..."</p>
    } else if (mountsError) {
      <p class="text-sm text-rose-700">{mountsError}</p>
    } else if (mounts.length === 0) {
      <p
        class="text-sm text-[var(--color-text-muted)]"
      >"No mount metadata detected."</p>
    } else {
      <div class="space-y-2">
        for (const mount of mounts; key `${mount.source}-${mount.target}`) {
          <div class="ticket-row">
            <div>
              <p class="text-sm font-semibold text-[var(--color-text-heading)]">
                {mount.target}
              </p>
              <p class="text-xs text-[var(--color-text-muted)]">
                {`${mount.source} · ${mount.fsType}`}
              </p>
            </div>
            <span
              class={`px-2 py-1 rounded text-xs font-semibold ${
                mount.isReadOnly
                  ? "bg-[var(--color-danger-bg)] text-[var(--color-danger)] border border-[var(--color-danger-border)]"
                  : "bg-[var(--color-success-bg)] text-[var(--color-success)] border border-[var(--color-success-border)]"
              }`}
            >
              {mount.isReadOnly ? "RO" : "RW"}
            </span>
          </div>
        }
      </div>
    }
  </div>
}
