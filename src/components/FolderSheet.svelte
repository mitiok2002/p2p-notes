<script lang="ts">
  import { onDestroy } from "svelte";
  import { Check } from "@lucide/svelte";
  import { api, type Folder } from "../lib/api";
  import {
    FOLDER_COLORS,
    FOLDER_ICON_KEYS,
    getFolderIcon,
    type FolderIconKey,
  } from "../lib/folderStyle";
  import { t } from "../lib/i18n";
  import { sheetSwipe } from "../lib/sheetSwipe";
  import ModalDialog from "./ModalDialog.svelte";

  type Props = {
    open: boolean;
    narrow: boolean;
    folders: Folder[];
    editing?: Folder | null;
    initialParentId?: string;
    onclose: () => void;
    onsaved: (folderId: string) => void;
    onerror: (e: unknown) => void;
  };

  let {
    open,
    narrow,
    folders,
    editing = null,
    initialParentId = "",
    onclose,
    onsaved,
    onerror,
  }: Props = $props();

  let name = $state("");
  let parentId = $state("");
  let color = $state<string | null>(null);
  let icon = $state<FolderIconKey>("folder");
  let saving = $state(false);
  let closing = $state(false);
  let closeTimer: ReturnType<typeof setTimeout> | undefined;
  let inputEl: HTMLInputElement | undefined = $state();

  function cancelCloseTimer() {
    if (closeTimer !== undefined) {
      clearTimeout(closeTimer);
      closeTimer = undefined;
    }
  }

  function requestClose() {
    if (!narrow) {
      onclose();
      return;
    }
    if (closing) return;
    closing = true;
    cancelCloseTimer();
    const reduced =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;
    closeTimer = setTimeout(() => {
      closeTimer = undefined;
      closing = false;
      onclose();
    }, reduced ? 120 : 200);
  }

  onDestroy(cancelCloseTimer);

  function normalizeIconKey(raw?: string | null): FolderIconKey {
    const trimmed = raw?.trim() as FolderIconKey | undefined;
    if (trimmed && (FOLDER_ICON_KEYS as readonly string[]).includes(trimmed)) {
      return trimmed;
    }
    return "folder";
  }

  // Reset draft whenever sheet opens or target changes.
  $effect(() => {
    if (!open) {
      cancelCloseTimer();
      closing = false;
      return;
    }
    cancelCloseTimer();
    closing = false;
    if (editing) {
      name = editing.name;
      parentId = editing.parent_id || "";
      color = editing.color?.trim() || null;
      icon = normalizeIconKey(editing.icon);
    } else {
      name = "";
      parentId = initialParentId || "";
      color = null;
      icon = "folder";
    }
    saving = false;
  });

  $effect(() => {
    if (!open || !inputEl) return;
    if (narrow && editing) return;
    const id = requestAnimationFrame(() => inputEl?.focus());
    return () => cancelAnimationFrame(id);
  });

  function isDescendant(candidateId: string, ancestorId: string): boolean {
    if (candidateId === ancestorId) return true;
    const byId = new Map(folders.map((f) => [f.id, f]));
    let cur = byId.get(candidateId);
    const seen = new Set<string>();
    while (cur && cur.parent_id && !seen.has(cur.id)) {
      seen.add(cur.id);
      if (cur.parent_id === ancestorId) return true;
      cur = byId.get(cur.parent_id);
    }
    return false;
  }

  function folderPath(target: Folder): string {
    const byId = new Map(folders.map((f) => [f.id, f]));
    const parts = [target.name];
    const seen = new Set<string>([target.id]);
    let cur = target;
    while (cur.parent_id && !seen.has(cur.parent_id)) {
      const parent = byId.get(cur.parent_id);
      if (!parent) break;
      seen.add(parent.id);
      parts.unshift(parent.name);
      cur = parent;
    }
    return parts.join(" / ");
  }

  const parentOptions = $derived.by(() => {
    const list = editing
      ? folders.filter((f) => !isDescendant(f.id, editing.id))
      : folders;
    return list.map((f) => ({ id: f.id, label: folderPath(f) }));
  });

  const PreviewIcon = $derived(getFolderIcon(icon));
  const previewBg = $derived(color ?? "var(--accent)");
  const previewFg = $derived(color ? "#ffffff" : "var(--accent-fg)");
  const canSave = $derived(name.trim().length > 0 && !saving);

  function toggleColor(swatch: string) {
    color = color === swatch ? null : swatch;
  }

  async function save() {
    const trimmed = name.trim();
    if (!trimmed || saving || closing) return;
    saving = true;
    try {
      if (editing) {
        await api.updateFolder(editing.id, { name: trimmed, color, icon });
        const origParent = editing.parent_id || "";
        if (parentId !== origParent) {
          await api.moveFolder(editing.id, parentId);
        }
        onsaved(editing.id);
      } else {
        const newId = await api.createFolder(trimmed, parentId, color, icon);
        onsaved(newId);
      }
      onclose();
    } catch (e) {
      onerror(e);
    } finally {
      saving = false;
    }
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (narrow && open && !closing && e.key === "Escape") {
      e.preventDefault();
      requestClose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

{#snippet sheetContent()}
  <form
    class="flex flex-col gap-4"
    onsubmit={(e) => {
      e.preventDefault();
      void save();
    }}
  >
    <div class="flex items-center justify-between gap-2">
      <button type="button" class="pill-btn" onclick={requestClose}>
        {t("common.cancel")}
      </button>
      <h2 id="folder-sheet-title" class="truncate text-base font-semibold">
        {editing ? t("folder.editTitle") : t("folder.newTitle")}
      </h2>
      <button type="submit" class="pill-btn primary" disabled={!canSave}>
        {t("folder.save")}
      </button>
    </div>

    <div
      class="flex items-center gap-3 rounded-2xl border p-3"
      style="background: var(--bg-card, var(--bg-list)); border-color: var(--border)"
    >
      <div
        class="preview-badge"
        style="background: {previewBg}; color: {previewFg}"
        aria-hidden="true"
      >
        <PreviewIcon size={26} />
      </div>
      <input
        bind:this={inputEl}
        type="text"
        class="name-input"
        placeholder={t("folder.namePlaceholder")}
        aria-label={t("folder.namePlaceholder")}
        bind:value={name}
      />
    </div>

    <label class="flex flex-col gap-1.5">
      <span class="section-label">{t("folder.parentLabel")}</span>
      <select class="parent-select" bind:value={parentId}>
        <option value="">{t("folder.rootLevel")}</option>
        {#each parentOptions as opt (opt.id)}
          <option value={opt.id}>{opt.label}</option>
        {/each}
      </select>
    </label>

    <div class="flex flex-col gap-2">
      <span class="section-label">{t("folder.chooseColor")}</span>
      <div class="grid grid-cols-6 gap-2.5 justify-items-center">
        {#each FOLDER_COLORS as swatch (swatch)}
          {@const selected = color === swatch}
          <button
            type="button"
            class="color-swatch"
            class:selected
            style="background: {swatch}"
            aria-label={swatch}
            aria-pressed={selected}
            onclick={() => toggleColor(swatch)}
          >
            {#if selected}
              <Check size={16} strokeWidth={2.75} color="#ffffff" />
            {/if}
          </button>
        {/each}
      </div>
    </div>

    <div class="flex flex-col gap-2">
      <span class="section-label">{t("folder.chooseIcon")}</span>
      <div class="grid grid-cols-7 gap-2 justify-items-center">
        {#each FOLDER_ICON_KEYS as key (key)}
          {@const IconComp = getFolderIcon(key)}
          {@const selected = icon === key}
          <button
            type="button"
            class="icon-cell"
            class:selected
            style={selected ? `background: ${previewBg}; color: ${previewFg}; border-color: transparent` : undefined}
            aria-label={key}
            aria-pressed={selected}
            onclick={() => (icon = key)}
          >
            <IconComp size={20} />
          </button>
        {/each}
      </div>
    </div>
  </form>
{/snippet}

{#if narrow}
  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="sheet-backdrop"
      class:closing
      onclick={(e) => {
        if (e.target === e.currentTarget) requestClose();
      }}
    >
      <div
        class="sheet-panel rounded-t-[30px]"
        role="dialog"
        aria-modal="true"
        aria-labelledby="folder-sheet-title"
        use:sheetSwipe={onclose}
      >
        <div class="sheet-handle" aria-hidden="true"></div>
        {@render sheetContent()}
      </div>
    </div>
  {/if}
{:else}
  <ModalDialog
    {open}
    {onclose}
    titleId="folder-sheet-title"
    maxWidthClass="max-w-md"
  >
    {@render sheetContent()}
  </ModalDialog>
{/if}

<style>
  .sheet-backdrop {
    position: fixed;
    inset: 0;
    z-index: 70;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    overscroll-behavior: contain;
  }
  .sheet-backdrop::before {
    content: "";
    position: fixed;
    inset: 0;
    background: rgba(10, 16, 16, 0.48);
    opacity: var(--sheet-backdrop-opacity, 1);
    transition: opacity var(--sheet-backdrop-duration, 240ms) var(--ease-drawer);
    pointer-events: none;
  }
  .sheet-backdrop.closing {
    pointer-events: none;
  }
  .sheet-backdrop.closing::before {
    opacity: 0;
    transition-duration: 200ms;
  }
  .sheet-backdrop:global([data-sheet-dragging="true"])::before {
    transition: none;
  }
  .sheet-panel {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: 540px;
    max-height: 92dvh;
    overflow-y: auto;
    padding: 0.55rem 1.1rem calc(1.25rem + max(var(--safe-bottom), var(--ime-bottom, 0px)));
    background: var(--bg-list);
    color: var(--fg);
    border-top: 1px solid var(--border);
    box-shadow: 0 -12px 36px rgba(0, 0, 0, 0.22);
    transform: translate3d(0, 0, 0);
    transition: transform 340ms var(--ease-drawer);
  }
  .sheet-backdrop.closing .sheet-panel {
    transform: translate3d(0, 100%, 0);
    transition-duration: 200ms;
  }
  .sheet-handle {
    width: 38px;
    height: 4px;
    border-radius: 999px;
    background: var(--border);
    margin: 0 auto 0.8rem;
  }
  @starting-style {
    .sheet-backdrop::before {
      opacity: 0;
    }
    .sheet-panel {
      transform: translate3d(0, 100%, 0);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .sheet-panel {
      transition: opacity 120ms var(--ease-out);
    }
    .sheet-backdrop.closing .sheet-panel {
      transform: translate3d(0, 0, 0);
      opacity: 0;
      transition-duration: 120ms;
    }
    @starting-style {
      .sheet-panel {
        transform: translate3d(0, 0, 0);
        opacity: 0;
      }
    }
  }
  .pill-btn {
    padding: 0.4rem 0.9rem;
    border-radius: 999px;
    font-size: 0.875rem;
    font-weight: 500;
    background: var(--bg-hover);
    color: var(--fg);
    flex-shrink: 0;
    min-height: 34px;
    transition: transform 140ms var(--ease-out), background 140ms var(--ease-out);
  }
  .pill-btn:active:not(:disabled) {
    transform: scale(0.97);
  }
  .pill-btn.primary {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .pill-btn:disabled {
    opacity: 0.45;
  }
  .preview-badge {
    width: 48px;
    height: 48px;
    border-radius: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: background 120ms;
  }
  .name-input {
    flex: 1 1 0%;
    min-width: 0;
    background: transparent;
    border: none;
    outline: none;
    font-size: 1rem;
    font-weight: 500;
    color: var(--fg);
    padding: 0.35rem 0;
  }
  .name-input::placeholder {
    color: var(--fg-dim);
    font-weight: 400;
  }
  .section-label {
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--fg-dim);
  }
  .parent-select {
    width: 100%;
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 0.6rem 0.8rem;
    font-size: 0.9rem;
    background: var(--bg-card, var(--bg-list));
    color: var(--fg);
    outline: none;
  }
  .parent-select:focus {
    border-color: var(--accent);
  }
  .color-swatch {
    width: 34px;
    height: 34px;
    border-radius: 999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 2px solid transparent;
    transition: transform 100ms;
  }
  .color-swatch.selected {
    box-shadow: 0 0 0 2px var(--bg-list), 0 0 0 4px var(--fg);
    transform: scale(1.06);
  }
  .icon-cell {
    width: 40px;
    height: 40px;
    border-radius: 12px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--border);
    background: var(--bg-card, var(--bg-list));
    color: var(--fg-dim);
    transition: background 120ms, color 120ms;
  }
  .icon-cell:hover:not(.selected) {
    background: var(--bg-hover);
    color: var(--fg);
  }
</style>
