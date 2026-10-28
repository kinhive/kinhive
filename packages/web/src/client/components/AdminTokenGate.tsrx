import { track } from "ripple";
import { setAdminToken } from "../utils/adminToken.mts";
import { t } from "../i18n/index.mts";

export component AdminTokenGate() {
  let &[token] = track("");
  let &[busy] = track(false);

  function unlock() {
    const trimmed = token.trim();
    if (!trimmed) return;
    busy = true;
    setAdminToken(trimmed);
    globalThis.location?.reload?.();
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

      <p class="text-sm text-(--color-text-label)">
        {t("admin.body")}
      </p>

      <label class="space-y-1 block">
        <span class="field-label">{t("admin.fieldLabel")}</span>
        <input
          class="field-input"
          type="password"
          value={token}
          onInput={(e) => {
            token = (e.target as HTMLInputElement).value;
          }}
          placeholder={t("admin.placeholder")}
          disabled={busy}
        />
      </label>

      <button class="action-secondary w-full" onClick={unlock} disabled={busy}>
        {t("admin.unlock")}
      </button>
    </div>
  </div>
}
