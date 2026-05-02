export component ErrorDisplay(&{ error }: { error: string }) {
  <div
    class="bg-red-500/10 border border-red-500/20 text-red-200 p-4 rounded-xl mb-6 font-medium shadow-lg backdrop-blur-sm flex items-center gap-3"
  >
    <span class="text-xl">"⚠️"</span>
    <span>{error}</span>
  </div>
}
