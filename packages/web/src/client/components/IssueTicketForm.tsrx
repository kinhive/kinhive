import { track } from "ripple";
import type { Share, MountInfo, TicketConstraint } from "../api-contracts.mts";
import { resolveMountForPath } from "../utils/mountUtils.mts";

type Props = {
  shares: Share[];
  mounts: MountInfo[];
  onIssueTicket: (shareId: string, mode: "Read" | "Write", expiresAt?: string, constraints?: TicketConstraint[]) => Promise<void>;
};

function toDateTimeLocalValue(date: Date): string {
  const offsetMs = date.getTimezoneOffset() * 60000;
  return new Date(date.getTime() - offsetMs).toISOString().slice(0, 16);
}

export component IssueTicketForm(&{ shares, mounts, onIssueTicket }: Props) {
  let &[shareId] = track("");
  let &[mode] = track<"Read" | "Write">("Read");
  let &[expiresAt] = track(
    toDateTimeLocalValue(new Date(Date.now() + 60 * 60 * 1000)),
  );
  let &[reuseMode] = track<"single" | "reusable" | "limited">("single");
  let &[maxUses] = track(5);
  let &[error] = track<string | null>(null);
  let &[isBusy] = track(false);

  function buildConstraints(): TicketConstraint[] {
    const constraints: TicketConstraint[] = [];

    if (reuseMode === "single") {
      constraints.push({ type: "max_uses", max: 1 });
    } else if (reuseMode === "limited") {
      constraints.push({ type: "max_uses", max: maxUses });
    }
    // 'reusable' => no max_uses constraint

    if (expiresAt) {
      const now = Date.now();
      const expiry = new Date(expiresAt).getTime();
      const durationSecs = Math.max(1, Math.floor((expiry - now) / 1000));
      constraints.push({ type: "expires_after", durationSecs });
    }

    return constraints;
  }

  async function handleIssueTicket() {
    if (!shareId || isBusy) return;

    const selectedShare = shares.find((s) => s.id === shareId) ?? null;
    const selectedMount =
      selectedShare?.rootPath
        ? resolveMountForPath(selectedShare.rootPath, mounts)
        : null;

    if (mode === "Write" && selectedMount?.isReadOnly) {
      error =
        `Cannot issue Write ticket: ${selectedShare?.rootPath} is on read-only mount ${selectedMount.target}.`;
      return;
    }

    error = null;
    isBusy = true;
    try {
      const expiresAtValue =
        expiresAt ? new Date(expiresAt).toISOString() : undefined;
      const constraints = buildConstraints();
      await onIssueTicket(shareId, mode, expiresAtValue, constraints);
      shareId = "";
      mode = "Read";
      expiresAt = toDateTimeLocalValue(new Date(Date.now() + 60 * 60 * 1000));
      reuseMode = "single";
      maxUses = 5;
      error = null;
    } catch {
      // Error handling done by parent
    } finally {
      isBusy = false;
    }
  }

  <div class="panel p-5 space-y-4">
    <h2 class="text-lg font-semibold text-(--color-text-heading)">
      "Create Link"
    </h2>
    <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-3">
      <label class="space-y-1">
        <span class="field-label">"Folder"</span>
        <select
          class="field-input"
          value={shareId}
          onInput={(e) => {
            shareId = (e.target as HTMLSelectElement).value;
          }}
          disabled={isBusy}
        >
          <option value="">"Select folder"</option>
          for (const s of shares; key s.id) {
            <option value={s.id}>{s.name || s.id}</option>
          }
        </select>
      </label>
      <label class="space-y-1">
        <span class="field-label">"Access Level"</span>
        <select
          class="field-input"
          value={mode}
          onInput={(e) => {
            mode = (e.target as HTMLSelectElement).value as "Read" | "Write";
          }}
          disabled={isBusy}
        >
          <option value="Read">"View"</option>
          <option value="Write">"Edit"</option>
        </select>
      </label>
      <label class="space-y-1">
        <span class="field-label">"Reuse Policy"</span>
        <select
          class="field-input"
          value={reuseMode}
          onInput={(e) => {
            reuseMode =
              (e.target as HTMLSelectElement).value as "single" | "reusable" | "limited";
          }}
          disabled={isBusy}
        >
          <option value="single">"Single-use"</option>
          <option value="reusable">"Reusable (unlimited)"</option>
          <option value="limited">"Limited uses"</option>
        </select>
      </label>
      if (reuseMode === "limited") {
        <label class="space-y-1">
          <span class="field-label">"Max Uses"</span>
          <input
            class="field-input"
            type="number"
            min="2"
            max="10000"
            value={String(maxUses)}
            onInput={(e) => {
              maxUses = Number((e.target as HTMLInputElement).value) || 5;
            }}
            disabled={isBusy}
          />
        </label>
      }
      <label class="space-y-1">
        <span class="field-label">"Expires At"</span>
        <input
          class="field-input"
          type="datetime-local"
          step="60"
          value={expiresAt}
          onInput={(e) => {
            expiresAt = (e.target as HTMLInputElement).value;
          }}
          disabled={isBusy}
        />
      </label>
    </div>
    if (error) {
      <div
        class="rounded-xl border border-(--color-danger-border) bg-(--color-danger-bg) p-3 text-sm text-(--color-danger)"
      >
        {error}
      </div>
    }
    <button
      class="action-secondary"
      onClick={handleIssueTicket}
      disabled={isBusy || !shareId}
    >
      if (isBusy) {
        "Creating..."
      } else {
        "Create Link"
      }
    </button>
  </div>
}
