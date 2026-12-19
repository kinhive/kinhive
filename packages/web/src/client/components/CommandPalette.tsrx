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

export function CommandPalette({
  onNavigate,
  onOpenCreate,
  onOpenJoin,
}: {
  onNavigate: (tab: WorkspaceTab) => void;
  onOpenCreate: () => void;
  onOpenJoin: () => void;
}) @{
  const isOpen = track(false);
  const filter = track("");

  const actions: CommandAction[] = [
    ...NAV_ITEMS.map((item) => ({
      label: `${t("command.goTo")} ${item.label}`,
      run: () => {
        onNavigate(item.id);
      },
    })),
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
    isOpen.value = false;
    filter.value = "";
  }

  effect(() => {
    return onGlobalKeydown((event) => {
      if (!isCommandPaletteShortcut(event)) return;
      event.preventDefault();
      isOpen.value = !isOpen.value;
      if (!isOpen.value) {
        filter.value = "";
      }
    });
  });

  function closePalette() {
    isOpen.value = false;
    filter.value = "";
  }

  <Modal title={t("command.title")} isOpen={isOpen} onClose={closePalette}>
    <input
      class="field-input"
      type="text"
      value={filter.value}
      onInput={(e) => {
        filter.value = (e.target as HTMLInputElement).value;
      }}
      placeholder={t("command.placeholder")}
    />
    <div class="mt-3 space-y-2 max-h-72 overflow-y-auto">
      @for (
        const action of actions.filter((a) =>
          a.label.toLowerCase().includes(filter.value.toLowerCase()),
        );
        key action.label
      ) {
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
