import { effect, track } from "ripple";
import { NAV_ITEMS } from "../navigation.mts";
import { t } from "../i18n/index.mts";
import { AppHeader } from "./AppHeader.tsrx";
import { AppNav } from "./AppNav.tsrx";
import { PrimaryActionFab } from "./PrimaryActionFab.tsrx";

export component BootShell() {
  let &[isNavOpen] = track(false);
  let &[menuButtonEl] = track<HTMLButtonElement | null>(null);
  let &[mainEl] = track<HTMLElement | null>(null);

  function toggleNav() {
    isNavOpen = !isNavOpen;
  }

  function closeNav() {
    isNavOpen = false;
    menuButtonEl?.focus();
  }

  effect(() => {
    mainEl?.toggleAttribute("inert", isNavOpen);
  });

  effect(() => {
    const query = window.matchMedia("(min-width: 1024px)");
    const resetDrawer = () => {
      isNavOpen = false;
    };
    query.addEventListener("change", resetDrawer);
    return () => {
      query.removeEventListener("change", resetDrawer);
    };
  });

  <div class="min-h-screen">
    <AppHeader
      {isNavOpen}
      onToggleNav={toggleNav}
      onShare={() => {}}
      onJoin={() => {}}
      actionsDisabled={true}
      menuButtonRef={(el: HTMLButtonElement | null) => {
        menuButtonEl = el;
      }}
    />

    <PrimaryActionFab
      onShare={() => {}}
      onJoin={() => {}}
      actionsDisabled={true}
    />

    <div
      class="max-w-350 mx-auto p-4 md:p-8 flex flex-col lg:flex-row lg:items-start gap-4 md:gap-6 xl:min-h-[calc(100vh-140px)]"
    >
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
          mainEl = el;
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
