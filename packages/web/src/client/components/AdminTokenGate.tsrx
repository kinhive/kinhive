import { track } from "ripple";
import { setAdminToken } from "../utils/adminToken.mts";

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
          "Kinhive"
        </p>
        <h1 class="text-2xl font-semibold text-(--color-text-heading)">
          "Admin Token Required"
        </h1>
      </div>

      <p class="text-sm text-(--color-text-label)">
        "The control plane is locked. Paste the node's admin token (admin.token
        in the data directory) to continue."
      </p>

      <label class="space-y-1 block">
        <span class="field-label">"Admin token"</span>
        <input
          class="field-input"
          type="password"
          value={token}
          onInput={(e) => {
            token = (e.target as HTMLInputElement).value;
          }}
          placeholder="admin token"
          disabled={busy}
        />
      </label>

      <button class="action-secondary w-full" onClick={unlock} disabled={busy}>
        "Unlock"
      </button>
    </div>
  </div>
}
