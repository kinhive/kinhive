import { effect, track } from "ripple";
import type { NavItem } from "../navigation.mts";
import type { WorkspaceTab } from "../types.mts";
import { onGlobalKeydown } from "../utils/platform.mts";
import { read, type Reactive } from "../utils/reactive.mts";

type Props = {
  items: readonly NavItem[];
  active: Reactive<WorkspaceTab>;
  isOpen: Reactive<boolean>;
  disabled?: Reactive<boolean>;
  onSelect: (tab: WorkspaceTab) => void;
  onClose: () => void;
};

type NavSection = {
  key: string;
  label?: string;
  pinned: boolean;
  items: NavItem[];
};

function buildSections(items: readonly NavItem[]): NavSection[] {
  const sections: NavSection[] = [];
  const byGroup = new Map<string, NavSection>();
  for (const item of items) {
    const key = item.group ?? item.id;
    let section = byGroup.get(key);
    if (!section) {
      section = { key, label: item.group, pinned: false, items: [] };
      byGroup.set(key, section);
      sections.push(section);
    }
    if (item.pinned) section.pinned = true;
    section.items.push(item);
  }
  return sections;
}

export function AppNav({
  items,
  active,
  isOpen,
  disabled,
  onSelect,
  onClose,
}: Props) @{
  const navEl = track<HTMLElement | null>(null);

  effect(() => {
    if (!read(isOpen)) return;
    navEl.value?.querySelector<HTMLElement>('[aria-current="page"]')?.focus();
  });

  effect(() => {
    if (!read(isOpen)) return;
    return onGlobalKeydown((event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      onClose();
    });
  });

  function handleSelect(item: NavItem) {
    onSelect(item.id);
    if (read(isOpen)) onClose();
  }

  <>
    <nav
      id="app-nav"
      class="app-nav"
      data-open={String(read(isOpen))}
      aria-label="Main navigation"
      ref={(el: HTMLElement | null) => {
        navEl.value = el;
      }}
    >
      @for (const section of buildSections(items); key section.key) {
        <div class={section.pinned ? "nav-section nav-footer" : "nav-section"}>
          @if (section.label && !section.pinned) {
            <p class="nav-group">{section.label}</p>
          }
          <ul class="nav-list">
            @for (const item of section.items; key item.id) {
              <li>
                <button
                  type="button"
                  class="nav-item"
                  aria-current={item.id === read(active) ? "page" : undefined}
                  disabled={read(disabled)}
                  onClick={() => handleSelect(item)}
                >
                  {item.label}
                </button>
              </li>
            }
          </ul>
        </div>
      }
    </nav>
    @if (read(isOpen)) {
      <button
        type="button"
        class="nav-scrim"
        aria-label="Close menu"
        tabindex={-1}
        onClick={onClose}
      />
    }
  </>
}
