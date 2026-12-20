import { effect, track } from "ripple";
import { NAV_ITEMS } from "../navigation.mts";
import { t } from "../i18n/index.mts";
import { AppHeader } from "./AppHeader.tsrx";
import { AppNav } from "./AppNav.tsrx";
import { PrimaryActionFab } from "./PrimaryActionFab.tsrx";

export function BootShell() @{
  const isNavOpen = track(false);
  const menuButtonEl = track<HTMLButtonElement | null>(null);
  const mainEl = track<HTMLElement | null>(null);

  function toggleNav() {
    isNavOpen.value = !isNavOpen.value;
  }

  function closeNav() {
    isNavOpen.value = false;
    menuButtonEl.value?.focus();
  }

  effect(() => {
    mainEl.value?.toggleAttribute("inert", isNavOpen.value);
  });

  effect(() => {
    const query = window.matchMedia("(min-width: 1024px)");
    const resetDrawer = () => {
      isNavOpen.value = false;
    };
    query.addEventListener("change", resetDrawer);
    return () => {
      query.removeEventListener("change", resetDrawer);
    };
  });

  <div class="min-h-screen">
    <AppHeader
      isNavOpen={isNavOpen}
      onToggleNav={toggleNav}
      onShare={() => {}}
      onJoin={() => {}}
      actionsDisabled={true}
      menuButtonRef={(el: HTMLButtonElement | null) => {
        menuButtonEl.value = el;
      }}
    />

    <PrimaryActionFab
      onShare={() => {}}
      onJoin={() => {}}
      actionsDisabled={true}
    />

    <div class="max-w-350 mx-auto p-4 md:p-8 flex flex-col lg:flex-row lg:items-start gap-4 md:gap-6 xl:min-h-[calc(100vh-140px)]">
      <AppNav
        items={NAV_ITEMS}
        active="status"
        isOpen={isNavOpen}
        disabled={true}
        onSelect={() => {}}
        onClose={closeNav}
      />

      <main
        ref={(el: HTMLElement | null) => {
          mainEl.value = el;
        }}
        class="flex-1 min-w-0 flex items-start gap-4 md:gap-6"
      >
        <section class="flex-1 min-w-0 max-w-[960px] space-y-3">
          <p class="text-sm font-semibold text-(--color-text-heading)">
            {t("overview.checking")}
          </p>
        </section>
      </main>
    </div>
  </div>
}
