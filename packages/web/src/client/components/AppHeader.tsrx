import type { NodeInfo } from "../api-contracts.mts";
import { t } from "../i18n/index.mts";
import { ThemeToggle } from "./ThemeToggle.tsrx";
import { read, type Reactive } from "../utils/reactive.mts";

type Props = {
  isNavOpen: Reactive<boolean>;
  onToggleNav: () => void;
  onShare: () => void;
  onJoin: () => void;
  actionsDisabled?: Reactive<boolean>;
  menuButtonRef: (el: HTMLButtonElement | null) => void;
  nodeInfo?: Reactive<NodeInfo | null>;
};

/** `version (short-sha)` — the stamp a tester reads off a screenshot. */
export function formatBuildStamp(nodeInfo: NodeInfo | null): string | null {
  if (!nodeInfo?.build) {
    return null;
  }
  const { version, commit } = nodeInfo.build;
  return `${version} (${commit.slice(0, 7)})`;
}

export function AppHeader({
  isNavOpen,
  onToggleNav,
  onShare,
  onJoin,
  actionsDisabled,
  menuButtonRef,
  nodeInfo,
}: Props) @{
  const stamp = formatBuildStamp(read(nodeInfo) ?? null);

  <header class="app-header px-5 md:px-8">
    <div class="max-w-350 mx-auto flex items-center justify-between gap-4">
      <div class="flex items-center gap-3 min-w-0">
        <button
          type="button"
          class="btn btn-ghost btn-icon lg:hidden"
          aria-label={t("app.menu")}
          aria-expanded={read(isNavOpen) ? "true" : "false"}
          aria-controls="app-nav"
          ref={menuButtonRef}
          onClick={onToggleNav}
        >
          "☰"
        </button>
        <div class="min-w-0">
          <h1 class="text-2xl font-semibold text-(--color-text-heading)">
            {t("app.title")}
          </h1>
          @if (stamp) {
            <p
              data-testid="build-stamp"
              class="text-xs text-(--color-text-muted) truncate"
            >
              {stamp}
            </p>
          }
        </div>
      </div>
      <div class="flex items-center gap-2">
        <ThemeToggle />
        <div class="hidden lg:flex items-center gap-2">
          <button
            class="action-secondary"
            onClick={onShare}
            disabled={read(actionsDisabled)}
          >
            {t("action.shareFolder")}
          </button>
          <button
            class="action-primary"
            onClick={onJoin}
            disabled={read(actionsDisabled)}
          >
            {t("action.addFromLink")}
          </button>
        </div>
      </div>
    </div>
  </header>
}
