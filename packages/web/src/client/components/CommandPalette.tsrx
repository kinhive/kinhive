import { effect, track } from "ripple";
import {
  isCommandPaletteShortcut,
  onGlobalKeydown,
} from "../utils/platform.mts";

type WorkspaceTab = "overview" | "shares" | "tickets" | "peers" | "mounts";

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
      label: "Go to Overview",
      run: () => {
        onNavigate("overview");
      },
    },
    {
      label: "Go to Shares",
      run: () => {
        onNavigate("shares");
      },
    },
    {
      label: "Go to Tickets",
      run: () => {
        onNavigate("tickets");
      },
    },
    {
      label: "Go to Peers",
      run: () => {
        onNavigate("peers");
      },
    },
    {
      label: "Go to Mounts",
      run: () => {
        onNavigate("mounts");
      },
    },
    {
      label: "Open New Share Modal",
      run: () => {
        onOpenCreate();
      },
    },
    {
      label: "Open Join Ticket Modal",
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
      class="fixed inset-0 bg-[var(--color-overlay)] backdrop-blur-sm z-50 flex items-start justify-center pt-24 px-4"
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
              class="ticket-row w-full text-left"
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
