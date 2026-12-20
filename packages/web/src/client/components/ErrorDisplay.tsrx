import { read, type Reactive } from "../utils/reactive.mts";

export function ErrorDisplay({ error }: { error: Reactive<string> }) @{
  <div class="bg-(--color-danger-bg) border border-(--color-danger-border) text-(--color-danger) p-4 rounded-xl mb-6 font-medium shadow-lg backdrop-blur-sm flex items-center gap-3">
    <span class="text-xl">"⚠️"</span>
    <span>{read(error)}</span>
  </div>
}
