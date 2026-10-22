import { track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { getReadOnlyMountError } from "../utils/mountUtils.mts";
import { MountQuickSelect } from "./MountQuickSelect.tsrx";

type Props = {
  isOpen: boolean;
  mounts: MountInfo[];
  onClose: () => void;
  onCreateShare: (name: string, rootPath?: string) => Promise<void>;
  onPickPath?: () => Promise<string | undefined>;
};

export component CreateShareForm(&{
  isOpen,
  mounts,
  onClose,
  onCreateShare,
  onPickPath,
}: Props) {
  let &[name] = track("");
  let &[rootPath] = track("");
  let &[validationError] = track<string | null>(null);
  let &[isBusy] = track(false);

  async function handleCreate() {
    const trimmedName = name.trim();
    const trimmedPath = rootPath.trim();
    if (!trimmedName || !trimmedPath) {
      if (!trimmedPath) {
        validationError = "Local directory is required.";
      }
      return;
    }

    const error = getReadOnlyMountError(trimmedPath, mounts, "source");
    if (error) {
      validationError = error;
      return;
    }

    validationError = null;
    isBusy = true;
    try {
      await onCreateShare(trimmedName, trimmedPath);
      name = "";
      rootPath = "";
      validationError = null;
    } catch (e) {
      // Error handling is done by parent
    } finally {
      isBusy = false;
    }
  }

  async function pickPath() {
    if (!onPickPath) return;
    const selectedPath = await onPickPath();
    if (selectedPath) {
      rootPath = selectedPath;
      validationError = null;
    }
  }

  if (isOpen) {
    <div
      class="fixed inset-0 bg-(--color-overlay) backdrop-blur-sm z-50 flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        class="w-full max-w-2xl panel p-5 md:p-6"
        onClick={(e) => e.stopPropagation()}
      >
        <div class="flex items-start justify-between gap-3 mb-4">
          <div>
            <p
              class="text-xs uppercase tracking-[0.2em] text-(--color-text-label)"
            >
              "Create"
            </p>
            <h2 class="text-xl font-semibold text-(--color-text-heading)">
              "New Shared Folder"
            </h2>
          </div>
          <button class="action-secondary" onClick={onClose} disabled={isBusy}>
            "Close"
          </button>
        </div>

        <div class="space-y-4">
          <label class="space-y-1 block">
            <span class="field-label">"Folder Name"</span>
            <input
              class="field-input"
              type="text"
              value={name}
              onInput={(e) => {
                name = (e.target as HTMLInputElement).value;
              }}
              placeholder="Project docs"
              disabled={isBusy}
            />
          </label>

          <label class="space-y-1 block">
            <span class="field-label">"Local Folder (required)"</span>
            <div class="flex items-center gap-2">
              <input
                class="field-input"
                type="text"
                value={rootPath}
                onInput={(e) => {
                  rootPath = (e.target as HTMLInputElement).value;
                  validationError = null;
                }}
                placeholder="/data/shared/docs"
                disabled={isBusy}
              />
              <button
                class="action-secondary"
                onClick={pickPath}
                disabled={isBusy || !onPickPath}
              >
                "Browse"
              </button>
            </div>
          </label>

          <MountQuickSelect
            {mounts}
            onSelectPath={(path) => {
              rootPath = path;
              validationError = null;
            }}
          />

          if (validationError) {
            <div
              class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)"
            >
              {validationError}
            </div>
          }

          <div class="flex justify-end gap-2">
            <button
              class="action-secondary"
              onClick={onClose}
              disabled={isBusy}
            >
              "Cancel"
            </button>
            <button
              class="action-primary"
              onClick={handleCreate}
              disabled={isBusy || !name.trim() || !rootPath.trim()}
            >
              if (isBusy) {
                "Creating..."
              } else {
                "Create"
              }
            </button>
          </div>
        </div>
      </div>
    </div>
  }
}
