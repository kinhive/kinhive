/**
 * Per-space directional trust toggles for a single peer (Story 18).
 *
 * Renders three independent capability switches:
 *   - canDiscover    — peer can learn about us on this space
 *   - canSyncFrom    — peer can download content from us for this space
 *   - canAnnounceTo  — we will announce new content availability to this peer
 *
 * Trust is *directional*: these grants are issued by us as granter and
 * apply only to this space. They do not imply or affect any other space.
 *
 * The component is purely presentational — disabled state, request lifecycle,
 * and persistence (POST /api/trust/grant, DELETE /api/trust/grant) are
 * managed by the caller.
 */
export type SpaceTrustValues = {
  canDiscover: boolean;
  canSyncFrom: boolean;
  canAnnounceTo: boolean;
};

export component SpaceTrustControls(&{
  caps,
  disabled,
  onUpdate,
}: {
  caps: SpaceTrustValues;
  disabled?: boolean;
  onUpdate: (next: SpaceTrustValues) => void;
}) {
  function toggle(key: keyof SpaceTrustValues) {
    return (e: Event) => {
      const checked = (e.target as HTMLInputElement).checked;
      onUpdate({ ...caps, [key]: checked });
    };
  }

  <div
    class="flex flex-wrap gap-x-4 gap-y-1.5 text-xs text-(--color-text-secondary) mt-1.5"
    aria-label="Per-space directional trust capabilities"
  >
    <label class="inline-flex items-center gap-1.5 cursor-pointer">
      <input
        type="checkbox"
        class="accent-(--color-accent)"
        checked={caps.canDiscover}
        {disabled}
        onInput={toggle("canDiscover")}
      />
      <span>"Discoverable"</span>
    </label>
    <label class="inline-flex items-center gap-1.5 cursor-pointer">
      <input
        type="checkbox"
        class="accent-(--color-accent)"
        checked={caps.canSyncFrom}
        {disabled}
        onInput={toggle("canSyncFrom")}
      />
      <span>"Sync from us"</span>
    </label>
    <label class="inline-flex items-center gap-1.5 cursor-pointer">
      <input
        type="checkbox"
        class="accent-(--color-accent)"
        checked={caps.canAnnounceTo}
        {disabled}
        onInput={toggle("canAnnounceTo")}
      />
      <span>"Announce to"</span>
    </label>
  </div>
}
