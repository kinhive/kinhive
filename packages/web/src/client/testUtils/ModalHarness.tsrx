import { track } from "ripple";
import { Modal } from "../components/Modal.tsrx";
import { type Reactive } from "../utils/reactive.mts";

export function ModalHarness({
  onClose,
  busy,
}: {
  onClose?: () => void;
  busy?: Reactive<boolean>;
}) @{
  const isOpen = track(false);

  <div>
    <button
      id="harness-trigger"
      type="button"
      onClick={() => {
        isOpen.value = true;
      }}
    >
      "open"
    </button>
    <Modal
      title="Probe dialog"
      isOpen={isOpen}
      busy={busy}
      onClose={() => {
        isOpen.value = false;
        onClose?.();
      }}
    >
      <input id="harness-field" />
    </Modal>
  </div>
}
