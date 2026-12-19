import { track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { getReadOnlyMountError } from "../utils/mountUtils.mts";
import { t } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";
import { Modal } from "./Modal.tsrx";
import { MountQuickSelect } from "./MountQuickSelect.tsrx";

type Props = {
  isOpen: Reactive<boolean>;
  mounts: Reactive<MountInfo[]>;
  /** Devices that receive access to every new Space, by display name. */
  autoGrantPeers: Reactive<string[]>;
  onClose: () => void;
  onCreateShare: (name: string, rootPath?: string) => Promise<void>;
  onPickPath?: () => Promise<string | undefined>;
};

export function CreateShareForm({
  isOpen,
  mounts,
  autoGrantPeers,
  onClose,
  onCreateShare,
  onPickPath,
}: Props) @{
  const name = track("");
  const rootPath = track("");
  const validationError = track<string | null>(null);
  const isBusy = track(false);

  async function handleCreate() {
    const trimmedName = name.value.trim();
    const trimmedPath = rootPath.value.trim();
    if (!trimmedName || !trimmedPath) {
      if (!trimmedPath) {
        validationError.value = t("share.pathRequired");
      }
      return;
    }

    const error = getReadOnlyMountError(trimmedPath, read(mounts), "source");
    if (error) {
      validationError.value = error;
      return;
    }

    validationError.value = null;
    isBusy.value = true;
    try {
      await onCreateShare(trimmedName, trimmedPath);
      name.value = "";
      rootPath.value = "";
      validationError.value = null;
    } catch (e) {
      // Error handling is done by parent
    } finally {
      isBusy.value = false;
    }
  }

  async function pickPath() {
    if (!onPickPath) return;
    const selectedPath = await onPickPath();
    if (selectedPath) {
      rootPath.value = selectedPath;
      validationError.value = null;
    }
  }

  <Modal
    title={t("share.title")}
    isOpen={isOpen}
    onClose={onClose}
    busy={isBusy}
  >
    <div class="space-y-4">
      <label class="space-y-1 block">
        <span class="field-label field-required">{t("field.name")}</span>
        <input
          class="field-input"
          type="text"
          value={name.value}
          aria-required="true"
          onInput={(e) => {
            name.value = (e.target as HTMLInputElement).value;
          }}
          placeholder={t("share.namePlaceholder")}
          disabled={isBusy.value}
        />
      </label>

      <label class="space-y-1 block">
        <span class="field-label field-required">{t("field.localPath")}</span>
        <div class="flex items-center gap-2">
          <input
            class="field-input"
            type="text"
            value={rootPath.value}
            aria-required="true"
            onInput={(e) => {
              rootPath.value = (e.target as HTMLInputElement).value;
              validationError.value = null;
            }}
            placeholder={t("share.pathPlaceholder")}
            disabled={isBusy.value}
          />
          <button
            class="action-secondary"
            onClick={pickPath}
            disabled={isBusy.value || !onPickPath}
          >
            {t("action.choose")}
          </button>
        </div>
      </label>

      <MountQuickSelect
        mounts={mounts}
        onSelectPath={(path) => {
          rootPath.value = path;
          validationError.value = null;
        }}
      />

      @if (read(autoGrantPeers).length > 0) {
        <p class="text-xs text-(--color-text-secondary)">
          {`${t("share.autoGrantTo")} ${read(autoGrantPeers).join(", ")}`}
        </p>
      }

      @if (validationError.value) {
        <div class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)">
          {validationError.value}
        </div>
      }

      <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2 pt-2">
        <button
          class="action-primary"
          onClick={handleCreate}
          disabled={
            isBusy.value || !name.value.trim() || !rootPath.value.trim()
          }
        >
          {isBusy.value ? t("share.creating") : t("share.submit")}
        </button>
        <button
          class="action-secondary"
          onClick={onClose}
          disabled={isBusy.value}
        >
          {t("action.cancel")}
        </button>
      </div>
    </div>
  </Modal>
}
