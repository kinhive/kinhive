import { track } from "ripple";
import type { MountInfo } from "../api-contracts.mts";
import { getReadOnlyMountError } from "../utils/mountUtils.mts";
import { t, tf } from "../i18n/index.mts";
import { formatInviteDeadline, inviteDeadlinePassed } from "../invite-meta.mts";
import { Modal } from "./Modal.tsrx";
import { MountQuickSelect } from "./MountQuickSelect.tsrx";

type Props = {
  isOpen: boolean;
  mounts: MountInfo[];
  onClose: () => void;
  onJoinShare: (ticket: string, rootPath?: string) => Promise<void>;
  onPickPath?: () => Promise<string | undefined>;
};

export component JoinShareForm(&{
  isOpen,
  mounts,
  onClose,
  onJoinShare,
  onPickPath,
}: Props) {
  let &[ticket] = track("");
  let &[rootPath] = track("");
  let &[validationError] = track<string | null>(null);
  let &[isBusy] = track(false);

  async function handleJoin() {
    const ticketTrimmed = ticket.trim();
    if (!ticketTrimmed) return;

    const rootPathTrimmed = rootPath.trim();
    if (rootPathTrimmed) {
      const error = getReadOnlyMountError(rootPathTrimmed, mounts, "target");
      if (error) {
        validationError = error;
        return;
      }
    }

    validationError = null;
    isBusy = true;
    try {
      await onJoinShare(ticketTrimmed, rootPathTrimmed || undefined);
      ticket = "";
      rootPath = "";
      validationError = null;
      onClose();
    } catch {
      // Error handling done by parent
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

  function deadlineLabel(invite: string): string | null {
    const deadline = formatInviteDeadline(invite);
    if (!deadline) return null;
    return inviteDeadlinePassed(invite)
      ? tf("join.linkExpired", { date: deadline })
      : tf("join.linkValidUntil", { date: deadline });
  }

  <Modal title={t("join.title")} {isOpen} {onClose} busy={isBusy}>
    <div class="space-y-4">
      <label class="space-y-1 block">
        <span class="field-label field-required">{t("field.inviteLink")}</span>
        <textarea
          class="field-input min-h-28"
          value={ticket}
          aria-required="true"
          onInput={(e) => {
            ticket = (e.target as HTMLTextAreaElement).value;
          }}
          placeholder={t("join.invitePlaceholder")}
          disabled={isBusy}
        />
      </label>

      if (deadlineLabel(ticket)) {
        <p class="text-sm text-(--color-text-secondary)">
          {deadlineLabel(ticket)}
        </p>
      }

      <label class="space-y-1 block">
        <span class="field-label">{t("field.localPath")}</span>
        <div class="flex items-center gap-2">
          <input
            class="field-input"
            type="text"
            value={rootPath}
            onInput={(e) => {
              rootPath = (e.target as HTMLInputElement).value;
              validationError = null;
            }}
            placeholder={t("join.pathPlaceholder")}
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
          onClick={handleJoin}
          disabled={isBusy || !ticket.trim()}
        >
          {isBusy ? t("join.adding") : t("join.submit")}
        </button>
        <button class="action-secondary" onClick={onClose} disabled={isBusy}>
          {t("action.cancel")}
        </button>
      </div>
    </div>
  </Modal>
}
