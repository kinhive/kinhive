import { effect, track } from "ripple";
import type { NavItem } from "../navigation.mts";
import type { WorkspaceTab } from "../types.mts";
import { onGlobalKeydown } from "../utils/platform.mts";

type Props = {
  items: readonly NavItem[];
  active: WorkspaceTab;
  isOpen: boolean;
  onSelect: (tab: WorkspaceTab) => void;
  onClose: () => void;
};

const PINNED_GROUP = "Settings";

type NavSection = {
  key: string;
  label?: string;
  items: NavItem[];
};

function buildSections(items: readonly NavItem[]): NavSection[] {
  const sections: NavSection[] = [];
  const byGroup = new Map<string, NavSection>();
  for (const item of items) {
    const key = item.group ?? item.id;
    let section = byGroup.get(key);
    if (!section) {
      section = { key, label: item.group, items: [] };
      byGroup.set(key, section);
      sections.push(section);
    }
    section.items.push(item);
  }
  return sections;
}

export component AppNav(&{ items, active, isOpen, onSelect, onClose }: Props) {
  let &[navEl] = track<HTMLElement | null>(null);

  effect(() => {
    if (!isOpen) return;
    navEl?.querySelector<HTMLElement>("[aria-current=\"page\"]")?.focus();
  });

  effect(() => {
    if (!isOpen) return;
    return onGlobalKeydown((event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      onClose();
    });
  });

  function handleSelect(item: NavItem) {
    onSelect(item.id);
    if (isOpen) onClose();
  }

  <nav
    id="app-nav"
    class="app-nav"
    data-open={String(isOpen)}
    aria-label="Main navigation"
    ref={(el: HTMLElement | null) => {
      navEl = el;
    }}
  >
    for (const section of buildSections(items); key section.key) {
      <div
        class={section.label === PINNED_GROUP
          ? "nav-section nav-footer"
          : "nav-section"}
      >
        if (section.label && section.label !== PINNED_GROUP) {
          <p class="nav-group">{section.label}</p>
        }
        <ul class="nav-list">
          for (const item of section.items; key item.id) {
            <li>
              <button
                type="button"
                class="nav-item"
                aria-current={item.id === active ? "page" : undefined}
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
  if (isOpen) {
    <button
      type="button"
      class="nav-scrim"
      aria-label="Close menu"
      tabindex={-1}
      onClick={onClose}
    />
  }
}
