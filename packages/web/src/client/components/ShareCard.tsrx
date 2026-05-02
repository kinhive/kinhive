import type { Share } from "../api-contracts.mts";

export component ShareCard(&{
  share,
  onViewDetails,
}: {
  share: Share;
  onViewDetails: () => void;
}) {
  <div
    class="group rounded-2xl border border-[var(--color-border-strong)] bg-[var(--color-row-bg)] p-4 transition-all duration-200 hover:shadow-[var(--shadow-card-hover)] cursor-pointer"
    onClick={onViewDetails}
  >
    <div class="flex flex-col md:flex-row gap-4 items-start md:items-center">
      <div class="flex-1 min-w-0 w-full">
        <div class="flex items-center gap-3 mb-1.5">
          <h3
            class="text-lg font-semibold text-[var(--color-text-heading)] leading-snug truncate"
            title={share.name || share.id}
          >
            {share.name || "Unnamed Share"}
          </h3>
          <div class="flex gap-2 shrink-0">
            <span
              class={`px-2 py-0.5 rounded text-[10px] font-bold border ${
                share.capability === "Write"
                  ? "bg-[var(--color-success-bg)] text-[var(--color-success)] border-[var(--color-success-border)]"
                  : "bg-[var(--color-secondary-bg)] text-[var(--color-text-nav)] border-[var(--color-border-strong)]"
              }`}
            >
              {share.capability === "Write" ? "WRITE" : "READ"}
            </span>
          </div>
        </div>

        <div
          class="flex items-center gap-2 text-xs font-mono text-[var(--color-text-secondary)] mb-2"
        >
          <span class="truncate">{share.id}</span>
        </div>

        if (share.rootPath) {
          <p class="text-xs text-[var(--color-text-muted)] truncate">
            "Root: ";
            {share.rootPath}
          </p>
        }
      </div>

      <div class="flex gap-2 w-full md:w-auto shrink-0">
        <button
          class="flex-1 md:flex-none inline-flex items-center justify-center gap-2 px-4 py-2 rounded-lg border border-[var(--color-secondary-border)] bg-[var(--color-secondary-bg)] text-[var(--color-text-heading)] text-xs font-semibold"
          onClick={(e) => {
            e.stopPropagation();
            onViewDetails();
          }}
        >"Details"</button>
      </div>
    </div>
  </div>
}
