import { effect, track } from "ripple";
import { t } from "../i18n/index.mts";
import type { Children } from "ripple";

type Props = {
  title: string;
  isOpen: boolean;
  onClose: () => void;
  busy?: boolean;
  wide?: boolean;
  children?: Children;
};

let modalCount = 0;

export component Modal(&{
  title,
  isOpen,
  onClose,
  busy,
  wide,
  children,
}: Props) {
  const titleId = `modal-title-${modalCount += 1}`;
  let &[dialogEl] = track<HTMLDialogElement | null>(null);
  let trigger: HTMLElement | null = null;

  function restoreFocus() {
    if (dialogEl?.open && dialogEl?.isConnected) return;
    const previous = trigger;
    trigger = null;
    if (previous && previous.isConnected) previous.focus();
  }

  function requestClose() {
    if (busy) return;
    onClose();
    queueMicrotask(() => {
      restoreFocus();
    });
  }

  function handleKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      requestClose();
      return;
    }
    if (e.key !== "Tab") return;
    const el = dialogEl;
    if (!el?.open) return;
    const focusables = [
      ...el.querySelectorAll<HTMLElement>(
        "a[href], button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), summary, [tabindex]:not([tabindex='-1'])",
      ),
    ].filter((node) => node.offsetParent !== null);
    if (focusables.length === 0) return;
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    const active = document.activeElement;
    // Tab navigation inside a modal dialog restarts at the document root
    // after the last control; wrap within the dialog instead so focus never
    // lands outside it.
    if (e.shiftKey) {
      if (active === first || !el.contains(active)) {
        e.preventDefault();
        last?.focus();
      }
    } else if (active === last || !el.contains(active)) {
      e.preventDefault();
      first?.focus();
    }
  }

  function handleCancel(e: Event) {
    if (busy) e.preventDefault();
  }

  function handleBackdropClick(e: MouseEvent) {
    if (e.target === e.currentTarget) requestClose();
  }

  function handleDialogClose() {
    if (isOpen) onClose();
  }

  effect(() => {
    const el = dialogEl;
    const open = isOpen;
    if (!el) return;
    if (open && !el.open) {
      trigger = document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
      el.showModal();
      const firstField = el.querySelector<HTMLElement>(
        "input, textarea, select",
      );
      (firstField ?? el).focus();
    } else if (!open && el.open) {
      el.close();
      restoreFocus();
    }
  });

  <dialog
    class={`modal ${wide ? "modal-wide" : ""}`}
    tabindex={-1}
    ref={(el: HTMLDialogElement | null) => {
      dialogEl = el;
    }}
    aria-labelledby={titleId}
    onKeyDown={handleKeyDown}
    onCancel={handleCancel}
    onClick={handleBackdropClick}
    onClose={handleDialogClose}
  >
    <div class="modal-header">
      <h2 class="modal-title" id={titleId}>
        {title}
      </h2>
      <button
        class="btn btn-ghost btn-icon modal-close"
        type="button"
        aria-label={t("a11y.close")}
        onClick={requestClose}
        disabled={busy}
      >
        "✕"
      </button>
    </div>
    if (isOpen) {
      <div class="modal-body">
        {children}
      </div>
    }
  </dialog>
}
