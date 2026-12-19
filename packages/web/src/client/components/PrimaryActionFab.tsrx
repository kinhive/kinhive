import { effect, track } from "ripple";
import { t } from "../i18n/index.mts";
import { onGlobalKeydown } from "../utils/platform.mts";
import { read, type Reactive } from "../utils/reactive.mts";

type Props = {
  onShare: () => void;
  onJoin: () => void;
  actionsDisabled?: Reactive<boolean>;
};

export function PrimaryActionFab({ onShare, onJoin, actionsDisabled }: Props) @{
  const isOpen = track(false);
  const rootEl = track<HTMLElement | null>(null);
  const fabEl = track<HTMLButtonElement | null>(null);

  function close(returnFocus: boolean) {
    isOpen.value = false;
    if (returnFocus) fabEl.value?.focus();
  }

  function toggle() {
    if (isOpen.value) {
      close(true);
      return;
    }
    isOpen.value = true;
  }

  function choose(action: () => void) {
    fabEl.value?.focus();
    isOpen.value = false;
    action();
  }

  effect(() => {
    if (!isOpen.value) return;
    return onGlobalKeydown((event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      close(true);
    });
  });

  effect(() => {
    if (!isOpen.value) return;
    const onOutsidePress = (event: MouseEvent) => {
      if (rootEl.value?.contains(event.target as Node)) return;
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
      rootEl.value = el;
    }}
  >
    @if (isOpen.value) {
      <div class="primary-actions-sheet" id="primary-actions-sheet">
        <button
          class="action-primary"
          disabled={read(actionsDisabled)}
          onClick={() => choose(onShare)}
        >
          {t("action.shareFolder")}
        </button>
        <button
          class="action-secondary"
          disabled={read(actionsDisabled)}
          onClick={() => choose(onJoin)}
        >
          {t("action.addFromLink")}
        </button>
      </div>
    }
    <button
      type="button"
      class="action-primary primary-actions-fab"
      aria-expanded={isOpen.value ? "true" : "false"}
      aria-controls={isOpen.value ? "primary-actions-sheet" : undefined}
      onClick={toggle}
      ref={(el: HTMLButtonElement | null) => {
        fabEl.value = el;
      }}
    >
      {t("action.add")}
    </button>
  </div>
}
