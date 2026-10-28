import { effect, track } from "ripple";
import {
  isCommandPaletteShortcut,
  onGlobalKeydown,
} from "../utils/platform.mts";
import type { WorkspaceTab } from "../types.mts";
import { NAV_ITEMS } from "../navigation.mts";
import { t } from "../i18n/index.mts";
import { Modal } from "./Modal.tsrx";

type CommandAction = {
  label: string;
  run: () => void;
};

export component CommandPalette(&{
  onNavigate,
  onOpenCreate,
  onOpenJoin,
}: {
  onNavigate: (tab: WorkspaceTab) => void;
  onOpenCreate: () => void;
  onOpenJoin: () => void;
}) {
  let &[isOpen] = track(false);
  let &[filter] = track("");

  const actions: CommandAction[] = [
    ...NAV_ITEMS.map(
      (item) => ({
        label: `${t("command.goTo")} ${item.label}`,
        run: () => {
          onNavigate(item.id);
        },
      }),
    ),
    {
      label: t("action.shareFolder"),
      run: () => {
        onOpenCreate();
      },
    },
    {
      label: t("action.addFromLink"),
      run: () => {
        onOpenJoin();
      },
    },
  ];

  function runCommand(action: CommandAction) {
    action.run();
    isOpen = false;
    filter = "";
  }

  effect(() => {
    return onGlobalKeydown((event) => {
      if (!isCommandPaletteShortcut(event)) return;
      event.preventDefault();
      isOpen = !isOpen;
      if (!isOpen) {
        filter = "";
      }
    });
  });

  function closePalette() {
    isOpen = false;
    filter = "";
  }

  <Modal title={t("command.title")} {isOpen} onClose={closePalette}>
    <input
      class="field-input"
      type="text"
      value={filter}
      onInput={(e) => {
        filter = (e.target as HTMLInputElement).value;
      }}
      placeholder={t("command.placeholder")}
    />
    <div class="mt-3 space-y-2 max-h-72 overflow-y-auto">
      for (const action of actions.filter(
        (a) => a.label.toLowerCase().includes(filter.toLowerCase()),
      ); key action.label) {
        <button
          class="action-row w-full text-left"
          onClick={() => runCommand(action)}
        >
          {action.label}
        </button>
      }
    </div>
  </Modal>
}
