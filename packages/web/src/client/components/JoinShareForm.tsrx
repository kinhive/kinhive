import { track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { getReadOnlyMountError } from "../utils/mountUtils.mts";
import { t, tf } from "../i18n/index.mts";
import { formatInviteDeadline, inviteDeadlinePassed } from "../invite-meta.mts";
import { read, type Reactive } from "../utils/reactive.mts";
import { Modal } from "./Modal.tsrx";
import { MountQuickSelect } from "./MountQuickSelect.tsrx";

type Props = {
  isOpen: Reactive<boolean>;
  mounts: Reactive<MountInfo[]>;
  onClose: () => void;
  onJoinShare: (ticket: string, rootPath?: string) => Promise<void>;
  onPickPath?: () => Promise<string | undefined>;
};

export function JoinShareForm({
  isOpen,
  mounts,
  onClose,
  onJoinShare,
  onPickPath,
}: Props) @{
  const ticket = track("");
  const rootPath = track("");
  const validationError = track<string | null>(null);
  const isBusy = track(false);

  async function handleJoin() {
    const ticketTrimmed = ticket.value.trim();
    if (!ticketTrimmed) return;

    const rootPathTrimmed = rootPath.value.trim();
    if (rootPathTrimmed) {
      const error = getReadOnlyMountError(
        rootPathTrimmed,
        read(mounts),
        "target",
      );
      if (error) {
        validationError.value = error;
        return;
      }
    }

    validationError.value = null;
    isBusy.value = true;
    try {
      await onJoinShare(ticketTrimmed, rootPathTrimmed || undefined);
      ticket.value = "";
      rootPath.value = "";
      validationError.value = null;
      onClose();
    } catch {
      // Error handling done by parent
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

  function deadlineLabel(invite: string): string | null {
    const deadline = formatInviteDeadline(invite);
    if (!deadline) return null;
    return inviteDeadlinePassed(invite)
      ? tf("join.linkExpired", { date: deadline })
      : tf("join.linkValidUntil", { date: deadline });
  }

  <Modal
    title={t("join.title")}
    isOpen={isOpen}
    onClose={onClose}
    busy={isBusy}
  >
    <div class="space-y-4">
      <label class="space-y-1 block">
        <span class="field-label field-required">{t("field.inviteLink")}</span>
        <textarea
          class="field-input min-h-28"
          value={ticket.value}
          aria-required="true"
          onInput={(e) => {
            ticket.value = (e.target as HTMLTextAreaElement).value;
          }}
          placeholder={t("join.invitePlaceholder")}
          disabled={isBusy.value}
        />
      </label>

      @if (deadlineLabel(ticket.value)) {
        <p class="text-sm text-(--color-text-secondary)">
          {deadlineLabel(ticket.value)}
        </p>
      }

      <label class="space-y-1 block">
        <span class="field-label">{t("field.localPath")}</span>
        <div class="flex items-center gap-2">
          <input
            class="field-input"
            type="text"
            value={rootPath.value}
            onInput={(e) => {
              rootPath.value = (e.target as HTMLInputElement).value;
              validationError.value = null;
            }}
            placeholder={t("join.pathPlaceholder")}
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

      @if (validationError.value) {
        <div class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)">
          {validationError.value}
        </div>
      }

      <div class="flex flex-col-reverse sm:flex-row sm:justify-end gap-2 pt-2">
        <button
          class="action-primary"
          onClick={handleJoin}
          disabled={isBusy.value || !ticket.value.trim()}
        >
          {isBusy.value ? t("join.adding") : t("join.submit")}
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
