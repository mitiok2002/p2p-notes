<script lang="ts">
  import { FileText, Folder as FolderIcon, FolderPlus, Laptop, Trash2, Pencil, X, Lock, LockOpen } from "@lucide/svelte";
  import { api, type Folder, type View } from "../lib/api";

  let {
    folders,
    view,
    narrow,
    vaultOpen = false,
    onselect,
    onerror,
    onchanged,
  }: {
    folders: { id: string; name: string; created_at: number }[];
    view: View;
    narrow: boolean;
    vaultOpen?: boolean;
    onselect: (v: View) => void;
    onerror: (e: unknown) => void;
    onchanged: () => void;
  } = $props();

  let adding = $state(false);
  let newName = $state("");
  let editing = $state<string | null>(null);
  let editName = $state("");

  const active = (v: View) =>
    v.kind === view.kind && (v.kind !== "folder" || (view.kind === "folder" && view.id === v.id));

  async function addFolder() {
    const name = newName.trim();
    adding = false;
    newName = "";
    if (!name) return;
    try {
      const id = await api.createFolder(name);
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
    if (!confirm(`Удалить папку «${f.name}»? Заметки из неё останутся во «Всех заметках».`)) return;
    try {
      await api.deleteFolder(f.id);
      if (view.kind === "folder" && view.id === f.id) onselect({ kind: "all" });
      onchanged();
    } catch (e) {
      onerror(e);
    }
  }

  const focus = (el: HTMLInputElement) => el.focus();
</script>

<nav
  class="safe-top flex flex-col overflow-y-auto border-r text-sm select-none {narrow ? 'w-full' : 'w-56 shrink-0'}"
  style="background: var(--bg-side); border-color: var(--border)"
>
  <div class="px-4 pt-4 pb-2 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
    Notes P2P
  </div>
  <button class="item" class:active={active({ kind: "all" })} onclick={() => onselect({ kind: "all" })}>
    <FileText size={16} /> Все заметки
  </button>

  <div class="mt-3 flex items-center justify-between px-4 pb-1">
    <span class="text-xs font-semibold" style="color: var(--fg-dim)">Папки</span>
    <button class="icon" title="Новая папка" onclick={() => (adding = true)}><FolderPlus size={15} /></button>
  </div>
  {#each folders as f (f.id)}
    {#if editing === f.id}
      <input
        class="mx-2 my-0.5 rounded border px-2 py-1"
        style="border-color: var(--color-accent); background: var(--bg)"
        bind:value={editName}
        use:focus
        onblur={() => rename(f)}
        onkeydown={(e) => {
          if (e.key === "Enter") rename(f);
          if (e.key === "Escape") editing = null;
        }}
      />
    {:else}
      <div class="group relative">
        <button
          class="item w-full"
          class:active={active({ kind: "folder", id: f.id })}
          onclick={() => onselect({ kind: "folder", id: f.id })}
          ondblclick={() => {
            editing = f.id;
            editName = f.name;
          }}
        >
          <FolderIcon size={16} /> <span class="truncate">{f.name}</span>
        </button>
        <div class="actions absolute top-1/2 right-2 flex -translate-y-1/2 gap-1">
          <button
            class="icon"
            title="Переименовать"
            onclick={() => {
              editing = f.id;
              editName = f.name;
            }}><Pencil size={13} /></button
          >
          <button class="icon" title="Удалить папку" onclick={() => remove(f)}><X size={13} /></button>
        </div>
      </div>
    {/if}
  {/each}
  {#if adding}
    <input
      class="mx-2 my-0.5 rounded border px-2 py-1"
      style="border-color: var(--color-accent); background: var(--bg)"
      placeholder="Название папки"
      bind:value={newName}
      use:focus
      onblur={addFolder}
      onkeydown={(e) => {
        if (e.key === "Enter") addFolder();
        if (e.key === "Escape") {
          adding = false;
          newName = "";
        }
      }}
    />
  {/if}

  <div class="flex-1"></div>
  <button class="item" class:active={active({ kind: "vault" })} onclick={() => onselect({ kind: "vault" })}>
    {#if vaultOpen}<LockOpen size={16} />{:else}<Lock size={16} />{/if} Сейф
  </button>
  <button class="item" class:active={active({ kind: "trash" })} onclick={() => onselect({ kind: "trash" })}>
    <Trash2 size={16} /> Корзина
  </button>
  <button
    class="item safe-bottom mb-2"
    class:active={active({ kind: "devices" })}
    onclick={() => onselect({ kind: "devices" })}
  >
    <Laptop size={16} /> Устройства
  </button>
</nav>

<style>
  .item {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    margin: 1px 0.5rem;
    padding: 0.4rem 0.6rem;
    border-radius: 6px;
    text-align: left;
    min-height: 2.1rem;
  }
  .item:hover {
    background: var(--bg-hover);
  }
  .item.active {
    background: var(--bg-sel);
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
</style>
