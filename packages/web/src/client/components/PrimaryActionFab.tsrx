import { effect, track } from "ripple";
import { t } from "../i18n/index.mts";
import { onGlobalKeydown } from "../utils/platform.mts";

type Props = {
  onShare: () => void;
  onJoin: () => void;
  actionsDisabled?: boolean;
};

export component PrimaryActionFab(&{
  onShare,
  onJoin,
  actionsDisabled,
}: Props) {
  let &[isOpen] = track(false);
  let &[rootEl] = track<HTMLElement | null>(null);
  let &[fabEl] = track<HTMLButtonElement | null>(null);

  function close(returnFocus: boolean) {
    isOpen = false;
    if (returnFocus) fabEl?.focus();
  }

  function toggle() {
    if (isOpen) {
      close(true);
      return;
    }
    isOpen = true;
  }

  function choose(action: () => void) {
    fabEl?.focus();
    isOpen = false;
    action();
  }

  effect(() => {
    if (!isOpen) return;
    return onGlobalKeydown((event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      close(true);
    });
  });

  effect(() => {
    if (!isOpen) return;
    const onOutsidePress = (event: MouseEvent) => {
      if (rootEl?.contains(event.target as Node)) return;
      close(false);
    };
    document.addEventListener("mousedown", onOutsidePress);
    return () => {
      document.removeEventListener("mousedown", onOutsidePress);
    };
  });

  <div
    class="primary-actions lg:hidden"
    ref={(el: HTMLElement | null) => {
      rootEl = el;
    }}
  >
    if (isOpen) {
      <div class="primary-actions-sheet" id="primary-actions-sheet">
        <button
          class="action-primary"
          disabled={actionsDisabled}
          onClick={() => choose(onShare)}
        >
          {t("action.shareFolder")}
        </button>
        <button
          class="action-secondary"
          disabled={actionsDisabled}
          onClick={() => choose(onJoin)}
        >
          {t("action.addFromLink")}
        </button>
      </div>
    }
    <button
      type="button"
      class="action-primary primary-actions-fab"
      aria-expanded={isOpen ? "true" : "false"}
      aria-controls={isOpen ? "primary-actions-sheet" : undefined}
      onClick={toggle}
      ref={(el: HTMLButtonElement | null) => {
        fabEl = el;
      }}
    >
      {t("action.add")}
    </button>
  </div>
}
