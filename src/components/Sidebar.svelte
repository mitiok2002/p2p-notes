<script lang="ts">
  import {
    CheckSquare,
    ChevronDown,
    ChevronRight,
    FileText,
    Folder as FolderIcon,
    FolderPlus,
    Laptop,
    Lock,
    LockOpen,
    Pencil,
    Plus,
    Settings,
    Trash2,
    X,
  } from "@lucide/svelte";
  import { api, type Folder, type TagCount, type View } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { t } from "../lib/i18n";

  let {
    folders,
    tags = [],
    openTasksCount = 0,
    pairedDevicesCount = 0,
    onlineDevicesCount = 0,
    view,
    activeTag = null,
    narrow,
    vaultOpen = false,
    hasUpdate = false,
    onselect,
    onselectTag,
    onopenSettings,
    onerror,
    onchanged,
  }: {
    folders: Folder[];
    tags?: TagCount[];
    openTasksCount?: number;
    pairedDevicesCount?: number;
    onlineDevicesCount?: number;
    view: View;
    activeTag?: string | null;
    narrow: boolean;
    vaultOpen?: boolean;
    hasUpdate?: boolean;
    onselect: (v: View) => void;
    onselectTag: (tag: string | null) => void;
    onopenSettings: () => void;
    onerror: (e: unknown) => void;
    onchanged: () => void;
  } = $props();

  // Which parentId currently has an inline "new folder" input (null = none, "" = root)
  let addingParent = $state<string | null>(null);
  let newName = $state("");
  let editing = $state<string | null>(null);
  let editName = $state("");
  let collapsed = $state<Record<string, boolean>>({});
  let draggingId = $state<string | null>(null);
  let dropTarget = $state<string | null>(null);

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

  function startAdding(parentId: string, e?: MouseEvent) {
    e?.stopPropagation();
    if (parentId) collapsed = { ...collapsed, [parentId]: false };
    addingParent = parentId;
    newName = "";
  }

  async function addFolder() {
    const parentId = addingParent;
    const name = newName.trim();
    addingParent = null;
    newName = "";
    if (!name || parentId === null) return;
    try {
      const id = await api.createFolder(name, parentId);
      onchanged();
      onselect({ kind: "folder", id });
    } catch (e) {
      onerror(e);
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
    if (!id || id === targetParentId || isDescendant(targetParentId, id)) return;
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

  const focus = (el: HTMLInputElement) => el.focus();
</script>

{#snippet folderInput(depth: number)}
  <input
    class="my-0.5 rounded border px-2 py-1 text-sm outline-none"
    style="margin-left: {0.5 + depth * 0.85}rem; margin-right: 0.5rem; border-color: var(--accent); background: var(--bg)"
    placeholder={t("sidebar.folderPlaceholder")}
    bind:value={newName}
    use:focus
    onblur={addFolder}
    onkeydown={(e) => {
      if (e.key === "Enter") addFolder();
      if (e.key === "Escape") {
        addingParent = null;
        newName = "";
      }
    }}
  />
{/snippet}

{#snippet folderBranch(parentId: string, depth: number)}
  {#each childrenOf(parentId) as f (f.id)}
    {@const kids = childrenOf(f.id)}
    {@const isOpen = !collapsed[f.id]}
    {#if editing === f.id}
      <input
        class="my-0.5 rounded border px-2 py-1 text-sm outline-none"
        style="margin-left: {0.5 + depth * 0.85}rem; margin-right: 0.5rem; border-color: var(--accent); background: var(--bg)"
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
        class="group relative"
        class:drop-over={dropTarget === f.id}
        draggable="true"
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
        <button
          class="item w-[calc(100%-1rem)]"
          style="padding-left: {0.45 + depth * 0.85}rem"
          class:active={active({ kind: "folder", id: f.id })}
          onclick={() => onselect({ kind: "folder", id: f.id })}
          ondblclick={() => {
            editing = f.id;
            editName = f.name;
          }}
        >
          {#if kids.length > 0}
            <span
              class="chevron"
              role="button"
              tabindex="-1"
              onclick={(e) => toggleCollapse(f.id, e)}
              onkeydown={(e) => {
                if (e.key === "Enter" || e.key === " ") toggleCollapse(f.id, e as unknown as MouseEvent);
              }}
            >
              {#if isOpen}<ChevronDown size={13} />{:else}<ChevronRight size={13} />{/if}
            </span>
          {:else}
            <span class="chevron-spacer"></span>
          {/if}
          <FolderIcon size={15} class="shrink-0" style="color: var(--accent-strong)" />
          <span class="truncate pr-14">{f.name}</span>
        </button>
        <div class="actions absolute top-1/2 right-2.5 flex -translate-y-1/2 gap-0.5">
          <button
            class="icon"
            title={t("sidebar.newSubfolder")}
            onclick={(e) => startAdding(f.id, e)}><Plus size={13} /></button
          >
          <button
            class="icon"
            title={t("sidebar.rename")}
            onclick={(e) => {
              e.stopPropagation();
              editing = f.id;
              editName = f.name;
            }}><Pencil size={12} /></button
          >
          <button
            class="icon"
            title={t("sidebar.deleteFolder")}
            onclick={(e) => {
              e.stopPropagation();
              remove(f);
            }}><X size={13} /></button
          >
        </div>
      </div>
    {/if}

    {#if isOpen && kids.length > 0}
      {@render folderBranch(f.id, depth + 1)}
    {/if}
    {#if addingParent === f.id}
      {@render folderInput(depth + 1)}
    {/if}
  {/each}
{/snippet}

<nav
  class="safe-top flex h-full flex-col overflow-y-auto border-r text-sm select-none {narrow ? 'w-full' : 'w-60 shrink-0'}"
  style="background: var(--bg-side); border-color: var(--border)"
>
  <div class="px-4 pt-4 pb-2 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
    {t("app.name")}
  </div>

  <button
    class="item"
    class:active={active({ kind: "all" }) && !activeTag}
    onclick={() => {
      onselectTag(null);
      onselect({ kind: "all" });
    }}
  >
    <FileText size={16} />
    <span class="flex-1 truncate">{t("sidebar.allNotes")}</span>
  </button>

  <button class="item" class:active={active({ kind: "tasks" })} onclick={() => onselect({ kind: "tasks" })}>
    <CheckSquare size={16} />
    <span class="flex-1 truncate">{t("sidebar.tasks")}</span>
    {#if openTasksCount > 0}
      <span class="badge">{openTasksCount}</span>
    {/if}
  </button>

  <button class="item" class:active={active({ kind: "vault" })} onclick={() => onselect({ kind: "vault" })}>
    {#if vaultOpen}<LockOpen size={16} />{:else}<Lock size={16} />{/if}
    <span class="flex-1 truncate">{t("sidebar.vault")}</span>
  </button>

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
    <button class="icon" title={t("sidebar.newFolder")} onclick={() => startAdding("")}><FolderPlus size={15} /></button>
  </div>

  {@render folderBranch("", 0)}
  {#if addingParent === ""}
    {@render folderInput(0)}
  {/if}

  {#if tags.length > 0}
    <div class="mt-4 px-4 pb-1.5">
      <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">{t("sidebar.tags")}</span>
    </div>
    <div class="flex flex-wrap gap-1.5 px-3 pb-2">
      {#each tags as tg (tg.tag)}
        <button
          class="tag-pill"
          class:active={activeTag === tg.tag}
          onclick={() => onselectTag(activeTag === tg.tag ? null : tg.tag)}
        >
          <span>#{tg.tag}</span>
          <span class="tag-count">{tg.count}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="flex-1"></div>

  <div class="safe-bottom border-t pt-1.5" style="border-color: var(--border)">
    <button class="item w-[calc(100%-1rem)]" class:active={active({ kind: "trash" })} onclick={() => onselect({ kind: "trash" })}>
      <Trash2 size={16} /> {t("sidebar.trash")}
    </button>
    <button
      class="item w-[calc(100%-1rem)]"
      class:active={active({ kind: "devices" })}
      onclick={() => onselect({ kind: "devices" })}
    >
      <Laptop size={16} />
      <span class="flex-1 truncate">{t("sidebar.devices")}</span>
      {#if pairedDevicesCount > 0}
        <span class="badge inline-flex items-center gap-1">
          {#if onlineDevicesCount > 0}
            <span class="online-dot"></span>
          {/if}
          {pairedDevicesCount}
        </span>
      {/if}
    </button>
    <button class="item w-[calc(100%-1rem)]" onclick={onopenSettings}>
      <Settings size={16} />
      <span class="flex-1 truncate">{t("sidebar.settings")}</span>
      {#if hasUpdate}
        <span
          class="shrink-0"
          style="width: 7px; height: 7px; border-radius: 9999px; background: var(--accent)"
          aria-hidden="true"
        ></span>
      {/if}
    </button>
  </div>
</nav>

<style>
  .item {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    margin: 1px 0.5rem;
    padding: 0.38rem 0.6rem;
    border-radius: 7px;
    text-align: left;
    min-height: 2.05rem;
  }
  .item:hover {
    background: var(--bg-hover);
  }
  .item.active {
    background: var(--bg-sel);
    color: var(--accent-strong);
    font-weight: 550;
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
    width: 14px;
    height: 14px;
    color: var(--fg-dim);
    flex: none;
  }
  .chevron:hover {
    color: var(--fg);
  }
  .chevron-spacer {
    width: 14px;
    flex: none;
  }
  .icon {
    padding: 3px;
    border-radius: 4px;
    color: var(--fg-dim);
  }
  .icon:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .actions {
    opacity: 0;
  }
  .group:hover .actions {
    opacity: 1;
  }
  @media (hover: none) {
    .actions {
      opacity: 1;
    }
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
    font-weight: 550;
  }
  .tag-count {
    font-size: 0.68rem;
    color: var(--fg-dim);
  }
</style>
