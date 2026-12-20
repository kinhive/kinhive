import { track } from "ripple";
import type { ShareSelection } from "../api-contracts.mts";
import {
  buildSelectionTree,
  toggleFileRule,
  toggleFolderRule,
  type FileRow,
  type FolderRow,
} from "../home/selectionTree.mts";
import { t, tf } from "../i18n/index.mts";
import { formatBytes } from "../utils/formatters.mts";
import { read, type Reactive } from "../utils/reactive.mts";

/**
 * The download-selection tree for one joined Space.
 *
 * One row per manifest path, each carrying the state the effective selection
 * puts it in. A folder row states what a tick means for files that do not exist
 * yet, because a checkbox has two states and this feature has three: whole
 * folder, files only, not mirrored — plus the exception a `-` carves out of a
 * whole folder.
 *
 * The caller owns the API calls and the selection text; this panel reports the
 * text it wants written and renders whatever the server answered last.
 */
export function SelectionTreePanel({
  selection,
  draft,
  saving,
  onDraftChange,
  onSave,
}: {
  selection: Reactive<ShareSelection>;
  draft: Reactive<string>;
  saving: Reactive<boolean>;
  onDraftChange: (text: string) => void;
  onSave: () => void;
}) @{
  const tree = () => buildSelectionTree(read(selection).manifest);

  function stateLabel(folder: FolderRow): string {
    switch (folder.state) {
      case "whole":
        return t("selection.folder.whole");
      case "files":
        return tf("selection.folder.files", { count: folder.selectedFiles });
      case "exception":
        return tf("selection.folder.exception", {
          count: folder.excludedFiles,
        });
      default:
        return t("selection.folder.none");
    }
  }

  function stateDetail(folder: FolderRow): string {
    switch (folder.state) {
      case "whole":
        return t("selection.folder.wholeHint");
      case "files":
        return t("selection.folder.filesHint");
      case "exception":
        return tf("selection.folder.exceptionHint", {
          size: formatBytes(folder.excludedBytes),
        });
      default:
        return t("selection.folder.noneHint");
    }
  }

  function kindLabel(kind: string): string {
    switch (kind) {
      case "mirrored":
        return t("selection.kind.mirrored");
      case "freed":
        return t("selection.kind.freed");
      default:
        return t("selection.kind.available");
    }
  }

  function fileMeta(file: FileRow): string {
    const size =
      file.sizeBytes === null ? "" : ` · ${formatBytes(file.sizeBytes)}`;
    return `${kindLabel(file.kind)}${size}`;
  }

  function onFolderToggle(folder: FolderRow) {
    onDraftChange(toggleFolderRule(read(draft), folder).text);
  }

  function onFileToggle(file: FileRow) {
    onDraftChange(toggleFileRule(read(draft), file).text);
  }

  <section class="space-y-3" data-testid="SelectionTreePanel">
    <div class="flex flex-wrap items-baseline justify-between gap-2">
      <h3 class="text-base font-semibold text-(--color-text-heading)">
        {t("selection.title")}
      </h3>
      <p class="text-xs text-(--color-text-muted) tabular-nums">
        {tf("selection.counts", {
          selected: read(selection).selectedPaths,
          excluded: read(selection).excludedPaths,
        })}
      </p>
    </div>

    @if (read(selection).error) {
      <div
        class="bg-(--color-danger-bg) border border-(--color-danger-border) text-(--color-danger) p-3 rounded-xl text-sm"
        role="alert"
        data-testid="SelectionParseError"
      >
        <p class="font-semibold">{t("selection.parseError")}</p>
        <p class="font-mono text-xs mt-1 break-all">{read(selection).error}</p>
        <p class="text-xs mt-1">{t("selection.parseErrorHint")}</p>
      </div>
    }

    @if (read(selection).manifest.length === 0) {
      <p class="text-sm text-(--color-text-muted)">{t("selection.empty")}</p>
    } @else {
      <ul class="space-y-1" data-testid="SelectionTree">
        @for (
          const row of tree().rows;
          key row.folder?.path ?? row.file?.path
        ) {
          @if (row.type === "folder" && row.folder) {
            const folder = track(() => row.folder as FolderRow);
            <li
              class="flex flex-wrap items-start gap-2 rounded-lg px-2 py-1.5 hover:bg-(--color-surface-hover)"
              style={`padding-left: ${folder.value.depth * 16 + 8}px`}
              data-testid="SelectionFolderRow"
              data-state={folder.value.state}
            >
              <input
                type="checkbox"
                class="mt-1"
                checked={folder.value.state === "whole"}
                aria-label={tf("selection.toggleFolder", {
                  name: folder.value.path,
                })}
                onClick={() => onFolderToggle(folder.value)}
              />
              <div class="min-w-0 flex-1">
                <p class="text-sm font-medium text-(--color-text-heading) break-all">
                  {`${folder.value.name}/`}
                </p>
                <p class="text-xs text-(--color-text-secondary)">
                  {stateLabel(folder.value)}
                </p>
                <p class="text-xs text-(--color-text-muted)">
                  {stateDetail(folder.value)}
                </p>
                @if (folder.value.inherited && folder.value.rule) {
                  <p class="text-xs text-(--color-text-muted)">
                    {tf("selection.inherited", { rule: folder.value.rule })}
                  </p>
                }
              </div>
            </li>
          } @else if (row.file) {
            const file = track(() => row.file as FileRow);
            <li
              class="flex flex-wrap items-start gap-2 rounded-lg px-2 py-1.5 hover:bg-(--color-surface-hover)"
              style={`padding-left: ${file.value.depth * 16 + 8}px`}
              data-testid="SelectionFileRow"
              data-state={file.value.state}
            >
              <input
                type="checkbox"
                class="mt-1"
                checked={file.value.selected}
                aria-label={tf("selection.toggleFile", {
                  name: file.value.path,
                })}
                onClick={() => onFileToggle(file.value)}
              />
              <div class="min-w-0 flex-1">
                <p class="text-sm font-medium text-(--color-text-heading) break-all">
                  {file.value.name}
                </p>
                <p class="text-xs text-(--color-text-muted)">
                  {fileMeta(file.value)}
                </p>
                @if (file.value.inherited && file.value.rule) {
                  <p class="text-xs text-(--color-text-muted)">
                    {tf("selection.inherited", { rule: file.value.rule })}
                  </p>
                }
              </div>
            </li>
          }
        }
      </ul>
    }

    <div class="space-y-2">
      <label class="field-label" for="selection-draft">
        {t("selection.fileLabel")}
      </label>
      <textarea
        id="selection-draft"
        class="w-full font-mono text-xs rounded-lg border border-(--color-border) bg-(--color-modal-inset) p-2"
        rows={Math.min(Math.max(read(draft).split("\n").length, 3), 12)}
        value={read(draft)}
        disabled={read(saving)}
        onInput={(event: Event) =>
          onDraftChange((event.target as HTMLTextAreaElement).value)
        }
      />
      <p class="text-xs text-(--color-text-muted)">{t("selection.fileHint")}</p>
      <button
        type="button"
        class="action-primary disabled:opacity-50"
        onClick={onSave}
        disabled={read(saving) || read(selection).error !== null}
      >
        {read(saving) ? t("selection.saving") : t("selection.save")}
      </button>
    </div>
  </section>
}
