import type { MountInfo } from "../api-contracts.mts";

type Props = {
  mounts: MountInfo[];
  onSelectPath: (path: string) => void;
};

export component MountQuickSelect(&{ mounts, onSelectPath }: Props) {
  const readWriteMounts = mounts.filter((m) => !m.isReadOnly);

  if (readWriteMounts.length > 0) {
    <div class="space-y-2">
      <label
        class="text-xs uppercase tracking-[0.2em] text-(--color-text-label)"
      >
        "Quick Select Storage"
      </label>
      <div class="flex flex-wrap gap-2">
        for (const mount of readWriteMounts; key mount.target) {
          <button
            class="px-3 py-1.5 rounded-lg border border-(--color-border-input) bg-(--color-surface-muted) text-xs font-semibold text-(--color-text-nav) hover:bg-(--color-surface-hover) hover:border-(--color-accent-focus) transition-all"
            onClick={() => onSelectPath(mount.target)}
            title={`Select ${mount.target}`}
          >
            {mount.target.split("/").pop() || mount.target}
          </button>
        }
      </div>
    </div>
  }
}
