export component ErrorDisplay(&{ error }: { error: string }) {
  <div
    class="bg-[var(--color-danger-bg)] border border-[var(--color-danger-border)] text-[var(--color-danger)] p-4 rounded-xl mb-6 font-medium shadow-lg backdrop-blur-sm flex items-center gap-3"
  >
    <span class="text-xl">"⚠️"</span>
    <span>{error}</span>
  </div>
}
