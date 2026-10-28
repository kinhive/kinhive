import { track } from "ripple";
import { Modal } from "../components/Modal.tsrx";

export component ModalHarness(&{
  onClose,
  busy,
}: {
  onClose?: () => void;
  busy?: boolean;
}) {
  let &[isOpen] = track(false);

  <div>
    <button
      id="harness-trigger"
      type="button"
      onClick={() => {
        isOpen = true;
      }}
    >
      "open"
    </button>
    <Modal
      title="Probe dialog"
      {isOpen}
      {busy}
      onClose={() => {
        isOpen = false;
        onClose?.();
      }}
    >
      <input id="harness-field" />
    </Modal>
  </div>
}
