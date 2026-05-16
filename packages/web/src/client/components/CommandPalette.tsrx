import { effect, track } from "ripple";
import {
  isCommandPaletteShortcut,
  onGlobalKeydown,
} from "../utils/platform.mts";
import type { WorkspaceTab } from "../types.mts";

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
    {
      label: "Go to Status",
      run: () => {
        onNavigate("status");
      },
    },
    {
      label: "Go to Folders",
      run: () => {
        onNavigate("folders");
      },
    },
    {
      label: "Go to Links",
      run: () => {
        onNavigate("links");
      },
    },
    {
      label: "Go to Shared with me",
      run: () => {
        onNavigate("shared");
      },
    },
    {
      label: "Go to People",
      run: () => {
        onNavigate("people");
      },
    },
    {
      label: "Go to Storage",
      run: () => {
        onNavigate("storage");
      },
    },
    {
      label: "Share a Folder",
      run: () => {
        onOpenCreate();
      },
    },
    {
      label: "Join Shared Folder",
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

  if (isOpen) {
    <div
      class="fixed inset-0 bg-(--color-overlay) backdrop-blur-sm z-50 flex items-start justify-center pt-24 px-4"
      onClick={() => {
        isOpen = false;
        filter = "";
      }}
    >
      <div
        class="w-full max-w-xl panel p-4"
        onClick={(e) => e.stopPropagation()}
      >
        <input
          class="field-input"
          type="text"
          value={filter}
          onInput={(e) => {
            filter = (e.target as HTMLInputElement).value;
          }}
          placeholder="Type a command..."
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
      </div>
    </div>
  }
}
