<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import {
    CheckSquare,
    ChevronDown,
    ChevronRight,
    FileText,
    Folder as FolderIcon,
    FolderInput,
    FolderPlus,
    Laptop,
    Lock,
    LockOpen,
    MoreHorizontal,
    Palette,
    Pencil,
    Plus,
    Settings,
    Trash2,
    X,
  } from "@lucide/svelte";
  import { api, type Folder, type TagCount, type View } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { getFolderColor, getFolderIcon } from "../lib/folderStyle";
  import { t } from "../lib/i18n";
  import FolderSheet from "./FolderSheet.svelte";
  import ModalDialog from "./ModalDialog.svelte";

  let {
    folders,
    tags = [],
    openTasksCount = 0,
    trashCount = 0,
    pairedDevicesCount = 0,
    onlineDevicesCount = 0,
    view,
    activeTag = null,
    narrow,
    drawer = false,
    vaultOpen = false,
    hasUpdate = false,
    onselect,
    onselectTag,
    onopenSettings,
    oncloseDrawer,
    oncreateFolder,
    oneditFolder,
    onerror,
    onchanged,
  }: {
    folders: Folder[];
    tags?: TagCount[];
    openTasksCount?: number;
    trashCount?: number;
    pairedDevicesCount?: number;
    onlineDevicesCount?: number;
    view: View;
    activeTag?: string | null;
    narrow: boolean;
    drawer?: boolean;
    vaultOpen?: boolean;
    hasUpdate?: boolean;
    onselect: (v: View) => void;
    onselectTag: (tag: string | null) => void;
    onopenSettings: () => void;
    oncloseDrawer?: () => void;
    oncreateFolder?: (parentId: string) => void;
    oneditFolder?: (folder: Folder) => void;
    onerror: (e: unknown) => void;
    onchanged: () => void;
  } = $props();

  let sheetOpen = $state(false);
  let sheetEditing = $state<Folder | null>(null);
  let sheetParentId = $state("");
  let editing = $state<string | null>(null);
  let editName = $state("");
  let collapsed = $state<Record<string, boolean>>({});
  let draggingId = $state<string | null>(null);
  let dropTarget = $state<string | null>(null);
  let movingFolder = $state<Folder | null>(null);

  let menuEl: HTMLElement | undefined = $state();
  let menuFolder = $state<Folder | null>(null);
  let menuOpen = $state(false);
  let menuPos = $state({ top: 8, left: 8 });
  let menuOrigin = $state("top left");
  let wasMenuOpenForPointerDown = false;
  let pressTimer: ReturnType<typeof setTimeout> | null = null;
  let pressStart: { id: number; x: number; y: number } | null = null;
  let suppressClickForId: string | null = null;

  const iconSize = $derived(drawer ? 18 : 16);
  const folderIconSize = $derived(drawer ? 17 : 15);
  const chevronSize = $derived(drawer ? 15 : 13);

  function clearLongPress() {
    if (pressTimer !== null) {
      clearTimeout(pressTimer);
      pressTimer = null;
    }
    pressStart = null;
  }

  function clampMenuPos(rawX: number, rawY: number, menuW = 224, menuH = 220) {
    const vv = window.visualViewport;
    const vvLeft = vv?.offsetLeft ?? 0;
    const vvTop = vv?.offsetTop ?? 0;
    const vvW = vv?.width ?? window.innerWidth;
    const vvH = vv?.height ?? window.innerHeight;
    const maxLeft = Math.max(vvLeft + 8, vvLeft + vvW - Math.max(232, menuW + 8));
    const maxTop = Math.max(vvTop + 8, vvTop + vvH - menuH - 8);
    return {
      left: Math.round(Math.max(vvLeft + 8, Math.min(rawX, maxLeft))),
      top: Math.round(Math.max(vvTop + 8, Math.min(rawY, maxTop))),
    };
  }

  function closeFolderMenu() {
    if (menuEl?.matches(":popover-open")) {
      menuEl.hidePopover();
    }
  }

  function runMenuAction(action: (f: Folder) => void) {
    const target = menuFolder;
    closeFolderMenu();
    if (target) action(target);
  }

  function selectMoveTarget(targetParentId: string) {
    const src = movingFolder;
    if (!src) return;
    movingFolder = null;
    void moveToParent(src.id, targetParentId);
  }

  async function openFolderMenu(f: Folder, rawX: number, rawY: number, originX: "left" | "right" = "left") {
    if (!menuEl) return;
    if (menuEl.matches(":popover-open")) {
      menuEl.hidePopover();
    }
    menuFolder = f;
    menuPos = clampMenuPos(rawX, rawY);
    menuOrigin = `${rawY > menuPos.top + 8 ? "bottom" : "top"} ${originX}`;
    menuEl.showPopover();
    await tick();
    if (menuEl.matches(":popover-open")) {
      const rect = menuEl.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        menuPos = clampMenuPos(rawX, rawY, rect.width, rect.height);
        menuOrigin = `${rawY > menuPos.top + 8 ? "bottom" : "top"} ${originX}`;
      }
    }
  }

  onDestroy(() => {
    clearLongPress();
  });

  const active = (v: View) =>
    v.kind === view.kind && (v.kind !== "folder" || (view.kind === "folder" && view.id === v.id));

  const childrenMap = $derived.by(() => {
    const ids = new Set(folders.map((f) => f.id));
    const map = new Map<string, Folder[]>();
    for (const f of folders) {
      const pid = f.parent_id && ids.has(f.parent_id) && f.parent_id !== f.id ? f.parent_id : "";
      const list = map.get(pid);
      if (list) list.push(f);
      else map.set(pid, [f]);
    }
    return map;
  });

  function childrenOf(parentId: string): Folder[] {
    return childrenMap.get(parentId) ?? [];
  }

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

  function toggleCollapse(id: string, e: MouseEvent) {
    e.stopPropagation();
    collapsed = { ...collapsed, [id]: !collapsed[id] };
  }

  function openCreateFolder(parentId: string, e?: MouseEvent) {
    e?.stopPropagation();
    if (parentId) collapsed = { ...collapsed, [parentId]: false };
    if (oncreateFolder) {
      oncreateFolder(parentId);
      return;
    }
    sheetEditing = null;
    sheetParentId = parentId;
    sheetOpen = true;
  }

  function openEditFolder(f: Folder) {
    if (oneditFolder) {
      oneditFolder(f);
      return;
    }
    sheetEditing = f;
    sheetParentId = f.parent_id || "";
    sheetOpen = true;
  }

  function handleSheetSaved(folderId: string) {
    onchanged();
    if (!sheetEditing) {
      onselect({ kind: "folder", id: folderId });
      if (drawer) oncloseDrawer?.();
    }
  }

  async function rename(f: Folder) {
    const name = editName.trim();
    editing = null;
    if (!name || name === f.name) return;
    try {
      await api.renameFolder(f.id, name);
      onchanged();
    } catch (e) {
      onerror(e);
    }
  }

  async function remove(f: Folder) {
    if (!(await confirmAction({ message: t("sidebar.deleteFolderConfirm", { name: f.name }), confirmLabel: t("common.delete"), danger: true }))) return;
    try {
      await api.deleteFolder(f.id);
      if (view.kind === "folder" && view.id === f.id) onselect({ kind: "all" });
      onchanged();
    } catch (e) {
      onerror(e);
    }
  }

  async function moveToParent(id: string, targetParentId: string) {
    if (!id || id === targetParentId || (targetParentId && isDescendant(targetParentId, id))) return;
    const current = folders.find((f) => f.id === id);
    if (current && (current.parent_id || "") === targetParentId) return;
    try {
      await api.moveFolder(id, targetParentId);
      if (targetParentId) collapsed = { ...collapsed, [targetParentId]: false };
      onchanged();
    } catch (e) {
      onerror(e);
    }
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

  const focus = (el: HTMLInputElement) => el.focus();
</script>

{#snippet folderBranch(parentId: string, depth: number)}
  {#each childrenOf(parentId) as f (f.id)}
    {@const kids = childrenOf(f.id)}
    {@const isOpen = !collapsed[f.id]}
    {@const FIcon = getFolderIcon(f.icon)}
    {#if editing === f.id}
      <input
        class="my-0.5 rounded border px-2 py-1 text-sm outline-none"
        style="margin-left: {0.5 + depth * 0.85}rem; margin-right: 0.5rem; border-color: var(--accent); background: var(--bg)"
        aria-label={t("sidebar.rename")}
        bind:value={editName}
        use:focus
        onblur={() => rename(f)}
        onkeydown={(e) => {
          if (e.key === "Enter") rename(f);
          if (e.key === "Escape") editing = null;
        }}
      />
    {:else}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="group folder-row relative flex items-center"
        class:active={active({ kind: "folder", id: f.id })}
        class:drop-over={dropTarget === f.id}
        style="padding-left: {0.45 + depth * 0.85}rem"
        draggable={!drawer}
        oncontextmenu={(e) => {
          e.preventDefault();
          clearLongPress();
          if (menuOpen && menuFolder?.id === f.id) return;
          void openFolderMenu(f, e.clientX, e.clientY);
        }}
        ondragstart={(e) => {
          draggingId = f.id;
          e.dataTransfer?.setData("text/plain", f.id);
        }}
        ondragend={() => {
          draggingId = null;
          dropTarget = null;
        }}
        ondragover={(e) => {
          if (draggingId && !isDescendant(f.id, draggingId)) {
            e.preventDefault();
            dropTarget = f.id;
          }
        }}
        ondragleave={() => {
          if (dropTarget === f.id) dropTarget = null;
        }}
        ondrop={(e) => {
          e.preventDefault();
          const src = draggingId;
          draggingId = null;
          dropTarget = null;
          if (src) moveToParent(src, f.id);
        }}
      >
        {#if kids.length > 0}
          <button
            type="button"
            class="chevron"
            aria-expanded={isOpen}
            aria-label={isOpen ? t("sidebar.collapseFolder") : t("sidebar.expandFolder")}
            title={isOpen ? t("sidebar.collapseFolder") : t("sidebar.expandFolder")}
            onclick={(e) => toggleCollapse(f.id, e)}
          >
            {#if isOpen}<ChevronDown size={chevronSize} />{:else}<ChevronRight size={chevronSize} />{/if}
          </button>
        {:else}
          <span class="chevron-spacer" aria-hidden="true"></span>
        {/if}
        <button
          type="button"
          class="item-main"
          aria-current={active({ kind: "folder", id: f.id }) ? "page" : undefined}
          onpointerdown={(e) => {
            if (e.pointerType === "mouse" || e.button !== 0) return;
            clearLongPress();
            const rowEl = (e.currentTarget as HTMLElement).closest(".folder-row");
            const startX = e.clientX;
            const startY = e.clientY;
            pressStart = { id: e.pointerId, x: startX, y: startY };
            pressTimer = setTimeout(() => {
              pressTimer = null;
              pressStart = null;
              suppressClickForId = f.id;
              try {
                navigator.vibrate?.(10);
              } catch {
                // ignore unsupported vibrate
              }
              const rect = rowEl?.getBoundingClientRect();
              const anchorX = rect ? rect.left + 24 : startX;
              const anchorY = rect ? rect.bottom + 4 : startY;
              void openFolderMenu(f, anchorX, anchorY);
            }, 450);
          }}
          onpointermove={(e) => {
            if (!pressStart || e.pointerId !== pressStart.id) return;
            if (Math.hypot(e.clientX - pressStart.x, e.clientY - pressStart.y) > 8) {
              clearLongPress();
            }
          }}
          onpointerup={() => {
            clearLongPress();
            if (suppressClickForId === f.id) {
              setTimeout(() => {
                if (suppressClickForId === f.id) suppressClickForId = null;
              }, 120);
            }
          }}
          onpointercancel={() => {
            clearLongPress();
            if (suppressClickForId === f.id) {
              setTimeout(() => {
                if (suppressClickForId === f.id) suppressClickForId = null;
              }, 120);
            }
          }}
          onpointerleave={() => clearLongPress()}
          onclick={(e) => {
            if (suppressClickForId === f.id) {
              suppressClickForId = null;
              e.preventDefault();
              return;
            }
            onselect({ kind: "folder", id: f.id });
            if (drawer) oncloseDrawer?.();
          }}
          ondblclick={() => {
            editing = f.id;
            editName = f.name;
          }}
        >
          <FIcon size={folderIconSize} class="shrink-0" style="color: {getFolderColor(f.color)}" />
          <span class="truncate">{f.name}</span>
        </button>
        <button
          type="button"
          class="more-btn"
          aria-label={t("nav.moreActions")}
          title={t("nav.moreActions")}
          aria-haspopup="menu"
          aria-expanded={menuOpen && menuFolder?.id === f.id}
          aria-controls="folder-actions-menu"
          onpointerdown={() => {
            wasMenuOpenForPointerDown = menuOpen && menuFolder?.id === f.id;
          }}
          onclick={(e) => {
            e.stopPropagation();
            if (wasMenuOpenForPointerDown) {
              wasMenuOpenForPointerDown = false;
              closeFolderMenu();
              return;
            }
            const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
            void openFolderMenu(f, rect.right - 224, rect.bottom + 4, "right");
          }}
        >
          <MoreHorizontal size={15} />
        </button>
      </div>
    {/if}

    {#if isOpen && kids.length > 0}
      {@render folderBranch(f.id, depth + 1)}
    {/if}
  {/each}
{/snippet}

<nav
  aria-label={drawer ? t("nav.folders") : t("app.name")}
  class="safe-top flex h-full flex-col overflow-y-auto border-r select-none {narrow || drawer ? 'w-full' : 'w-60 shrink-0'}"
  class:drawer
  style="background: var(--bg-side); border-color: var(--border)"
>
  <header
    class="flex h-12 shrink-0 items-center justify-between gap-2 border-b px-4"
    style="border-color: var(--border)"
  >
    <span class="truncate text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
      {t("app.name")}
    </span>
    {#if drawer}
      <button
        type="button"
        class="icon"
        aria-label={t("common.close")}
        title={t("common.close")}
        onclick={() => oncloseDrawer?.()}
      >
        <X size={18} />
      </button>
    {/if}
  </header>

  <button
    type="button"
    class="item mt-1.5"
    class:active={active({ kind: "all" }) && !activeTag}
    aria-current={active({ kind: "all" }) && !activeTag ? "page" : undefined}
    onclick={() => {
      onselectTag(null);
      onselect({ kind: "all" });
      if (drawer) oncloseDrawer?.();
    }}
  >
    <FileText size={iconSize} />
    <span class="flex-1 truncate">{t("sidebar.allNotes")}</span>
  </button>

  {#if !drawer}
    <button
      type="button"
      class="item"
      class:active={active({ kind: "tasks" })}
      aria-current={active({ kind: "tasks" }) ? "page" : undefined}
      onclick={() => onselect({ kind: "tasks" })}
    >
      <CheckSquare size={iconSize} />
      <span class="flex-1 truncate">{t("sidebar.tasks")}</span>
      {#if openTasksCount > 0}
        <span class="badge tabular-nums">{openTasksCount}</span>
      {/if}
    </button>

    <button
      type="button"
      class="item"
      class:active={active({ kind: "vault" })}
      aria-current={active({ kind: "vault" }) ? "page" : undefined}
      onclick={() => onselect({ kind: "vault" })}
    >
      {#if vaultOpen}<LockOpen size={iconSize} />{:else}<Lock size={iconSize} />{/if}
      <span class="flex-1 truncate">{t("sidebar.vault")}</span>
    </button>
  {/if}

  <!-- Folders header (also drop target for moving folder back to root) -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="mt-3 flex items-center justify-between rounded px-4 py-1"
    class:drop-over={dropTarget === "__root__"}
    ondragover={(e) => {
      if (draggingId) {
        e.preventDefault();
        dropTarget = "__root__";
      }
    }}
    ondragleave={() => {
      if (dropTarget === "__root__") dropTarget = null;
    }}
    ondrop={(e) => {
      e.preventDefault();
      const src = draggingId;
      draggingId = null;
      dropTarget = null;
      if (src) moveToParent(src, "");
    }}
  >
    <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">{t("sidebar.folders")}</span>
    <button
      type="button"
      class="icon"
      aria-label={t("sidebar.newFolder")}
      title={t("sidebar.newFolder")}
      onclick={(e) => openCreateFolder("", e)}><FolderPlus size={15} /></button
    >
  </div>

  {@render folderBranch("", 0)}

  {#if tags.length > 0}
    <div class="mt-4 px-4 pb-1.5">
      <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">{t("sidebar.tags")}</span>
    </div>
    <div class="flex flex-wrap gap-1.5 px-3 pb-2">
      {#each tags as tg (tg.tag)}
        <button
          type="button"
          class="tag-pill"
          class:active={activeTag === tg.tag}
          aria-pressed={activeTag === tg.tag}
          onclick={() => {
            onselectTag(activeTag === tg.tag ? null : tg.tag);
            if (drawer) oncloseDrawer?.();
          }}
        >
          <span>#{tg.tag}</span>
          <span class="tag-count tabular-nums">{tg.count}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="flex-1"></div>

  <div class="safe-bottom border-t pt-1.5" style="border-color: var(--border)">
    <button
      type="button"
      class="item w-[calc(100%-1rem)]"
      class:active={active({ kind: "trash" })}
      aria-current={active({ kind: "trash" }) ? "page" : undefined}
      onclick={() => {
        onselect({ kind: "trash" });
        if (drawer) oncloseDrawer?.();
      }}
    >
      <Trash2 size={iconSize} />
      <span class="flex-1 truncate">{t("sidebar.trash")}</span>
      {#if trashCount > 0}
        <span class="badge tabular-nums">{trashCount}</span>
      {/if}
    </button>
    {#if !drawer}
      <button
        type="button"
        class="item w-[calc(100%-1rem)]"
        class:active={active({ kind: "devices" })}
        aria-current={active({ kind: "devices" }) ? "page" : undefined}
        onclick={() => onselect({ kind: "devices" })}
      >
        <Laptop size={iconSize} />
        <span class="flex-1 truncate">{t("sidebar.devices")}</span>
        {#if pairedDevicesCount > 0}
          <span class="badge inline-flex items-center gap-1 tabular-nums">
            {#if onlineDevicesCount > 0}
              <span class="online-dot"></span>
            {/if}
            {pairedDevicesCount}
          </span>
        {/if}
      </button>
      <button type="button" class="item w-[calc(100%-1rem)]" onclick={onopenSettings}>
        <Settings size={iconSize} />
        <span class="flex-1 truncate">{t("sidebar.settings")}</span>
        {#if hasUpdate}
          <span
            class="shrink-0"
            style="width: 7px; height: 7px; border-radius: 9999px; background: var(--accent)"
            aria-hidden="true"
          ></span>
        {/if}
      </button>
    {/if}
  </div>
</nav>

<div
  bind:this={menuEl}
  id="folder-actions-menu"
  popover="auto"
  role="menu"
  aria-label={t("sidebar.folderActions")}
  class="np-popover folder-ctx-menu"
  style="top: {menuPos.top}px; left: {menuPos.left}px; transform-origin: {menuOrigin}"
  ontoggle={(e) => {
    menuOpen = (e as ToggleEvent).newState === "open";
    if (!menuOpen && !menuEl?.matches(":popover-open")) {
      menuFolder = null;
      suppressClickForId = null;
    }
  }}
>
  {#if menuFolder}
    {@const f = menuFolder}
    <div class="ctx-header truncate text-xs font-semibold" style="color: var(--fg-dim); border-color: var(--border)">
      {f.name}
    </div>
    <button
      type="button"
      role="menuitem"
      class="ctx-item"
      onclick={() => runMenuAction((target) => openCreateFolder(target.id))}
    >
      <Plus size={15} />
      <span>{t("sidebar.newSubfolder")}</span>
    </button>
    <button
      type="button"
      role="menuitem"
      class="ctx-item"
      onclick={() => runMenuAction((target) => openEditFolder(target))}
    >
      <Palette size={15} />
      <span>{t("folder.editAction")}</span>
    </button>
    <button
      type="button"
      role="menuitem"
      class="ctx-item"
      onclick={() =>
        runMenuAction((target) => {
          movingFolder = target;
        })}
    >
      <FolderInput size={15} />
      <span>{t("sidebar.moveFolder")}</span>
    </button>
    <button
      type="button"
      role="menuitem"
      class="ctx-item"
      onclick={() =>
        runMenuAction((target) => {
          editing = target.id;
          editName = target.name;
        })}
    >
      <Pencil size={15} />
      <span>{t("sidebar.rename")}</span>
    </button>
    <div class="ctx-sep" role="separator"></div>
    <button
      type="button"
      role="menuitem"
      class="ctx-item"
      style="color: var(--danger)"
      onclick={() =>
        runMenuAction((target) => {
          void remove(target);
        })}
    >
      <Trash2 size={15} />
      <span>{t("sidebar.deleteFolder")}</span>
    </button>
  {/if}
</div>

<ModalDialog
  open={Boolean(movingFolder)}
  onclose={() => (movingFolder = null)}
  titleId="move-folder-title"
>
  {#if movingFolder}
    {@const src = movingFolder}
    {@const candidates = folders.filter((cand) => !isDescendant(cand.id, src.id))}
    <div class="flex flex-col gap-3">
      <div class="flex items-center justify-between gap-2">
        <h2 id="move-folder-title" class="truncate text-base font-semibold">
          {t("sidebar.moveFolder")}: {src.name}
        </h2>
        <button
          type="button"
          class="icon"
          aria-label={t("common.close")}
          title={t("common.close")}
          onclick={() => (movingFolder = null)}
        >
          <X size={16} />
        </button>
      </div>
      <div class="flex max-h-72 flex-col gap-1 overflow-y-auto">
        <button
          type="button"
          class="move-target"
          class:current={(src.parent_id || "") === ""}
          disabled={(src.parent_id || "") === ""}
          onclick={() => selectMoveTarget("")}
        >
          <FolderIcon size={15} class="shrink-0" style="color: var(--fg-dim)" />
          <span class="truncate">{t("sidebar.moveToRoot")}</span>
        </button>
        {#each candidates as cand (cand.id)}
          {@const CIcon = getFolderIcon(cand.icon)}
          <button
            type="button"
            class="move-target"
            class:current={(src.parent_id || "") === cand.id}
            disabled={(src.parent_id || "") === cand.id}
            onclick={() => selectMoveTarget(cand.id)}
          >
            <CIcon size={15} class="shrink-0" style="color: {getFolderColor(cand.color)}" />
            <span class="truncate">{folderPath(cand)}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}
</ModalDialog>

<FolderSheet
  open={sheetOpen}
  {narrow}
  {folders}
  editing={sheetEditing}
  initialParentId={sheetParentId}
  onclose={() => (sheetOpen = false)}
  onsaved={handleSheetSaved}
  {onerror}
/>

<style>
  .item {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    margin: 1px 0.5rem;
    padding: 0.38rem 0.6rem;
    border-radius: 7px;
    text-align: left;
    font-size: 0.90625rem;
    min-height: 36px;
  }
  .item:hover {
    background: var(--bg-hover);
  }
  .item.active {
    background: var(--bg-sel);
    color: var(--accent-strong);
    font-weight: 500;
  }
  .folder-row {
    margin: 1px 0.5rem;
    padding-top: 0.15rem;
    padding-bottom: 0.15rem;
    padding-right: 0.35rem;
    border-radius: 7px;
    font-size: 0.90625rem;
    min-height: 36px;
    gap: 0.25rem;
    -webkit-touch-callout: none;
  }
  .folder-row:hover {
    background: var(--bg-hover);
  }
  .folder-row.active {
    background: var(--bg-sel);
    color: var(--accent-strong);
    font-weight: 500;
  }
  .item-main {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex: 1 1 0%;
    min-width: 0;
    padding: 0.22rem 0.15rem;
    text-align: left;
    -webkit-touch-callout: none;
  }
  nav.drawer .item,
  nav.drawer .folder-row {
    font-size: 0.96875rem;
    min-height: 44px;
  }
  nav.drawer .chevron {
    width: 24px;
    height: 32px;
  }
  nav.drawer .chevron-spacer {
    width: 24px;
  }
  nav.drawer .tag-pill {
    min-height: 36px;
    padding: 0.3rem 0.7rem;
    font-size: 0.875rem;
  }
  .badge {
    font-size: 0.7rem;
    font-weight: 600;
    padding: 0.05rem 0.42rem;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .online-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
    display: inline-block;
  }
  .chevron {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 22px;
    border-radius: 4px;
    color: var(--fg-dim);
    flex: none;
  }
  .chevron:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .chevron-spacer {
    width: 18px;
    flex: none;
  }
  .icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 3px;
    border-radius: 4px;
    color: var(--fg-dim);
  }
  .icon:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .more-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 24px;
    height: 24px;
    border-radius: 5px;
    color: var(--fg-dim);
    opacity: 0;
    transition: opacity 0.1s;
  }
  .folder-row:hover .more-btn,
  .folder-row:focus-within .more-btn,
  .more-btn[aria-expanded="true"] {
    opacity: 1;
  }
  .more-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  @media (hover: none) {
    .more-btn {
      display: none;
    }
    .icon,
    .chevron {
      min-width: 28px;
      min-height: 28px;
    }
  }
  .np-popover.folder-ctx-menu {
    position: fixed;
    inset: auto;
    margin: 0;
    width: 224px;
    padding: 0.35rem;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.2);
    transform-origin: top left;
  }
  .ctx-header {
    padding: 0.4rem 0.6rem 0.45rem;
    margin-bottom: 0.2rem;
    border-bottom: 1px solid var(--border);
  }
  .ctx-item {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    width: 100%;
    min-height: 36px;
    padding: 0.42rem 0.6rem;
    border-radius: 7px;
    font-size: 0.875rem;
    text-align: left;
    color: var(--fg);
  }
  .ctx-item:hover {
    background: var(--bg-hover);
  }
  .ctx-sep {
    height: 1px;
    margin: 0.25rem 0.35rem;
    background: var(--border);
  }
  .drop-over {
    outline: 1.5px dashed var(--accent);
    border-radius: 7px;
    background: var(--accent-soft);
  }
  .tag-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    padding: 0.18rem 0.52rem;
    border-radius: 999px;
    font-size: 0.76rem;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
  }
  .tag-pill:hover {
    background: var(--bg-hover);
  }
  .tag-pill.active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 500;
  }
  .tag-count {
    font-size: 0.68rem;
    color: var(--fg-dim);
  }
  .move-target {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    width: 100%;
    padding: 0.5rem 0.65rem;
    border-radius: 8px;
    text-align: left;
    font-size: 0.875rem;
    color: var(--fg);
  }
  .move-target:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .move-target.current,
  .move-target:disabled {
    opacity: 0.5;
    background: var(--bg-sel);
  }
</style>
