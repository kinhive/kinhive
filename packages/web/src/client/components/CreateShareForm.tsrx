import { track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { getReadOnlyMountError } from "../utils/mountUtils.mts";
import { t } from "../i18n/index.mts";
import { Modal } from "./Modal.tsrx";
import { MountQuickSelect } from "./MountQuickSelect.tsrx";

type Props = {
  isOpen: boolean;
  mounts: MountInfo[];
  /** Devices that receive access to every new Space, by display name. */
  autoGrantPeers: string[];
  onClose: () => void;
  onCreateShare: (name: string, rootPath?: string) => Promise<void>;
  onPickPath?: () => Promise<string | undefined>;
};

export component CreateShareForm(&{
  isOpen,
  mounts,
  autoGrantPeers,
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
        validationError = t("share.pathRequired");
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

  <Modal title={t("share.title")} {isOpen} {onClose} busy={isBusy}>
    <div class="space-y-4">
      <label class="space-y-1 block">
        <span class="field-label field-required">{t("field.name")}</span>
        <input
          class="field-input"
          type="text"
          value={name}
          aria-required="true"
          onInput={(e) => {
            name = (e.target as HTMLInputElement).value;
          }}
          placeholder={t("share.namePlaceholder")}
          disabled={isBusy}
        />
      </label>

      <label class="space-y-1 block">
        <span class="field-label field-required">{t("field.localPath")}</span>
        <div class="flex items-center gap-2">
          <input
            class="field-input"
            type="text"
            value={rootPath}
            aria-required="true"
            onInput={(e) => {
              rootPath = (e.target as HTMLInputElement).value;
              validationError = null;
            }}
            placeholder={t("share.pathPlaceholder")}
            disabled={isBusy}
          />
          <button
            class="action-secondary"
            onClick={pickPath}
            disabled={isBusy || !onPickPath}
          >
            {t("action.choose")}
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

      if (autoGrantPeers.length > 0) {
        <p class="text-xs text-(--color-text-secondary)">
          {`${t("share.autoGrantTo")} ${autoGrantPeers.join(", ")}`}
        </p>
      }

      if (validationError) {
        <div
          class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)"
        >
          {validationError}
        </div>
      }

      <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2 pt-2">
        <button
          class="action-primary"
          onClick={handleCreate}
          disabled={isBusy || !name.trim() || !rootPath.trim()}
        >
          {isBusy ? t("share.creating") : t("share.submit")}
        </button>
        <button class="action-secondary" onClick={onClose} disabled={isBusy}>
          {t("action.cancel")}
        </button>
      </div>
    </div>
  </Modal>
}
