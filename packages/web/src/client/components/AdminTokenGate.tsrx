import { track } from "ripple";
import {
  consumeAdminTokenRejected,
  setAdminToken,
} from "../utils/adminToken.mts";
import { t } from "../i18n/index.mts";

export function AdminTokenGate() @{
  const token = track("");
  const busy = track(false);
  const rejected = track(consumeAdminTokenRejected());

  function unlock() {
    const trimmed = token.value.trim();
    if (!trimmed) return;
    busy.value = true;
    setAdminToken(trimmed);
    globalThis.location?.reload?.();
  }

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    unlock();
  }

  <div class="min-h-screen flex items-center justify-center px-5">
    <div class="panel w-full max-w-md p-6 space-y-4">
      <div>
        <p class="text-xs uppercase tracking-[0.2em] text-(--color-text-label)">
          {t("app.title")}
        </p>
        <h1 class="text-2xl font-semibold text-(--color-text-heading)">
          {t("admin.title")}
        </h1>
      </div>

      <p class="text-sm text-(--color-text-label)">{t("admin.body")}</p>

      @if (rejected.value) {
        <p
          role="alert"
          class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)"
        >
          {t("admin.rejected")}
        </p>
      }

      <form class="space-y-4" onSubmit={handleSubmit}>
        <label class="space-y-1 block">
          <span class="field-label">{t("admin.fieldLabel")}</span>
          <input
            class="field-input"
            type="password"
            value={token.value}
            onInput={(e) => {
              token.value = (e.target as HTMLInputElement).value;
            }}
            placeholder={t("admin.placeholder")}
            disabled={busy.value}
          />
        </label>

        <button
          type="submit"
          class="action-secondary w-full"
          disabled={busy.value}
        >
          {t("admin.unlock")}
        </button>
      </form>
    </div>
  </div>
}
