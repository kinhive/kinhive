import { track } from "ripple";
import type { Share, MountInfo, TicketConstraint } from "../api-contracts.mts";
import { resolveMountForPath } from "../utils/mountUtils.mts";
import { t, tf } from "../i18n/index.mts";
import { read, type Reactive } from "../utils/reactive.mts";

type Props = {
  shares: Reactive<Share[]>;
  mounts: Reactive<MountInfo[]>;
  onIssueTicket: (
    shareId: string,
    mode: "Read" | "Write",
    expiresAt?: string,
    constraints?: TicketConstraint[],
  ) => Promise<void>;
};

export type ParsedExpiry =
  | { kind: "none" }
  | { kind: "valid"; iso: string; ms: number }
  | {
      kind: "invalid";
      message: string;
    };

export function parseTicketExpiry(raw: string, now = Date.now()): ParsedExpiry {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { kind: "none" };
  }

  const date = new Date(trimmed);
  const ms = date.getTime();
  const year = date.getUTCFullYear();
  if (!Number.isFinite(ms) || year < 0 || year > 9999) {
    return { kind: "invalid", message: "Invalid expiration date." };
  }
  if (ms <= now) {
    return {
      kind: "invalid",
      message: "Expiration date must be in the future.",
    };
  }

  return { kind: "valid", iso: date.toISOString(), ms };
}

function toDateTimeLocalValue(date: Date): string {
  const offsetMs = date.getTimezoneOffset() * 60000;
  return new Date(date.getTime() - offsetMs).toISOString().slice(0, 16);
}

export function IssueTicketForm({ shares, mounts, onIssueTicket }: Props) @{
  const shareId = track("");
  const mode = track<"Read" | "Write">("Read");
  const expiresAt = track(
    toDateTimeLocalValue(new Date(Date.now() + 60 * 60 * 1000)),
  );
  const reuseMode = track<"single" | "reusable" | "limited">("single");
  const maxUses = track(5);
  const error = track<string | null>(null);
  const isBusy = track(false);

  function buildConstraints(
    now: number,
    expiryMs?: number,
  ): TicketConstraint[] {
    const constraints: TicketConstraint[] = [];

    if (reuseMode.value === "single") {
      constraints.push({ type: "max_uses", max: 1 });
    } else if (reuseMode.value === "limited") {
      constraints.push({ type: "max_uses", max: maxUses.value });
    }
    // 'reusable' => no max_uses constraint

    if (expiryMs !== undefined) {
      const durationSecs = Math.max(1, Math.floor((expiryMs - now) / 1000));
      constraints.push({ type: "expires_after", durationSecs });
    }

    return constraints;
  }

  async function handleIssueTicket() {
    if (!shareId.value || isBusy.value) return;

    const selectedShare =
      read(shares).find((s) => s.id === shareId.value) ?? null;
    const selectedMount = selectedShare?.rootPath
      ? resolveMountForPath(selectedShare.rootPath, read(mounts))
      : null;

    if (mode.value === "Write" && selectedMount?.isReadOnly) {
      error.value = tf("issue.readOnlyEditError", {
        path: selectedShare?.rootPath ?? "",
        target: selectedMount.target,
      });
      return;
    }

    const now = Date.now();
    const parsedExpiry = parseTicketExpiry(expiresAt.value, now);
    if (parsedExpiry.kind === "invalid") {
      error.value = parsedExpiry.message;
      return;
    }

    if (
      reuseMode.value === "limited" &&
      (!Number.isInteger(maxUses.value) ||
        maxUses.value < 2 ||
        maxUses.value > 10000)
    ) {
      error.value = "Maximum uses must be a whole number between 2 and 10000.";
      return;
    }

    error.value = null;
    isBusy.value = true;
    try {
      const expiresAtValue =
        parsedExpiry.kind === "valid" ? parsedExpiry.iso : undefined;
      const constraints = buildConstraints(
        now,
        parsedExpiry.kind === "valid" ? parsedExpiry.ms : undefined,
      );
      await onIssueTicket(
        shareId.value,
        mode.value,
        expiresAtValue,
        constraints,
      );
      shareId.value = "";
      mode.value = "Read";
      expiresAt.value = toDateTimeLocalValue(
        new Date(Date.now() + 60 * 60 * 1000),
      );
      reuseMode.value = "single";
      maxUses.value = 5;
      error.value = null;
    } catch {
      // Error handling done by parent
    } finally {
      isBusy.value = false;
    }
  }

  <div class="panel p-5 space-y-4">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      {t("issue.title")}
    </h2>
    <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-3">
      <label class="space-y-1">
        <span class="field-label">{t("issue.folder")}</span>
        <select
          class="field-input"
          value={shareId.value}
          onInput={(e) => {
            shareId.value = (e.target as HTMLSelectElement).value;
            error.value = null;
          }}
          disabled={isBusy.value}
        >
          <option value="">{t("issue.selectFolder")}</option>
          @for (const s of read(shares); key s.id) {
            <option value={s.id}>{s.name || s.id}</option>
          }
        </select>
      </label>
      <label class="space-y-1">
        <span class="field-label">{t("issue.accessLevel")}</span>
        <select
          class="field-input"
          value={mode.value}
          onInput={(e) => {
            mode.value = (e.target as HTMLSelectElement).value as
              "Read" | "Write";
            error.value = null;
          }}
          disabled={isBusy.value}
        >
          <option value="Read">{t("access.view")}</option>
          <option value="Write">{t("access.edit")}</option>
        </select>
      </label>
      <label class="space-y-1">
        <span class="field-label">{t("issue.reusePolicy")}</span>
        <select
          class="field-input"
          value={reuseMode.value}
          onInput={(e) => {
            reuseMode.value = (e.target as HTMLSelectElement).value as
              "single" | "reusable" | "limited";
            error.value = null;
          }}
          disabled={isBusy.value}
        >
          <option value="single">{t("reuse.single")}</option>
          <option value="reusable">{t("reuse.reusableUnlimited")}</option>
          <option value="limited">{t("reuse.limited")}</option>
        </select>
      </label>
      @if (reuseMode.value === "limited") {
        <label class="space-y-1">
          <span class="field-label">{t("issue.maxUses")}</span>
          <input
            class="field-input"
            type="number"
            min="2"
            max="10000"
            value={String(maxUses.value)}
            onInput={(e) => {
              maxUses.value = Number((e.target as HTMLInputElement).value) || 5;
              error.value = null;
            }}
            disabled={isBusy.value}
          />
        </label>
      }
      <label class="space-y-1">
        <span class="field-label">{t("issue.expiresAt")}</span>
        <input
          class="field-input"
          type="datetime-local"
          step="60"
          value={expiresAt.value}
          onInput={(e) => {
            expiresAt.value = (e.target as HTMLInputElement).value;
            error.value = null;
          }}
          disabled={isBusy.value}
        />
      </label>
    </div>
    @if (error.value) {
      <div
        role="alert"
        class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)"
      >
        {error.value}
      </div>
    }
    <button
      class="action-secondary"
      onClick={handleIssueTicket}
      disabled={isBusy.value || !shareId.value}
    >
      {isBusy.value ? t("issue.creating") : t("issue.title")}
    </button>
  </div>
}
