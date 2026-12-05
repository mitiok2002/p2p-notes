<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    ChevronLeft,
    Heading,
    List,
    ListOrdered,
    ListChecks,
    Paperclip,
    Pin,
    PinOff,
    Trash2,
    RotateCcw,
    FolderInput,
    Bold,
    Italic,
    KeyRound,
  } from "@lucide/svelte";
  import { api, b64ToBytes, formatDate, noteOps, vaultOps, type Folder, type NoteRow } from "../lib/api";
  import { addFiles, insertSecret, openNote, type NoteSession } from "../lib/editor";

  let {
    id,
    row,
    folders,
    narrow,
    remote,
    vault = false,
    onback,
    onerror,
    onremoved,
  }: {
    id: string;
    row: NoteRow | null;
    folders: Folder[];
    narrow: boolean;
    remote: { id: string; data: string; n: number } | null;
    vault?: boolean;
    onback: () => void;
    onerror: (e: unknown) => void;
    onremoved: () => void;
  } = $props();

  let host: HTMLDivElement;
  let fileInput = $state<HTMLInputElement>()!;
  let session = $state<NoteSession | null>(null);
  let loading = $state(true);
  // bumps on every transaction so toolbar active states refresh
  let tick = $state(0);
  let lastRemote = 0;
  const inTrash = $derived(row?.deleted_at != null);
  const ops = $derived(vault ? vaultOps : noteOps);

  onMount(async () => {
    try {
      const snap = await ops.snapshot(id);
      session = openNote(host, id, snap, onerror, ops.push);
      session.editor.on("transaction", () => queueMicrotask(() => tick++));
      session.editor.setEditable(!inTrash);
      if (!row?.title && !inTrash) session.editor.commands.focus("end");
    } catch (e) {
      onerror(e);
    } finally {
      loading = false;
    }
  });
  onDestroy(() => session?.destroy());

  $effect(() => {
    if (remote && remote.id === id && remote.n !== lastRemote && session) {
      lastRemote = remote.n;
      session.importRemote(b64ToBytes(remote.data));
    }
  });
  $effect(() => {
    session?.editor.setEditable(!inTrash);
  });

  const is = (name: string, attrs?: Record<string, unknown>) => {
    tick;
    return session?.editor.isActive(name, attrs) ?? false;
  };
  const chain = () => session!.editor.chain().focus();

  async function pickFiles(e: Event) {
    const files = (e.target as HTMLInputElement).files;
    if (files?.length && session) await addFiles(session.editor, files).catch(onerror);
    if (fileInput) fileInput.value = "";
  }

  async function run(f: () => Promise<unknown>, removed = false) {
    try {
      await f();
      if (removed) onremoved();
    } catch (e) {
      onerror(e);
    }
  }
</script>

<div class="safe-top flex h-full min-h-0 flex-col">
  <!-- keep focus (and the caret) in the editor when a toolbar button is pressed -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="toolbar flex items-center gap-0.5 border-b px-2 py-1.5"
    style="border-color: var(--border)"
    onmousedown={(e) => {
      if ((e.target as HTMLElement).closest("button")) e.preventDefault();
    }}
  >
    {#if narrow}
      <button class="tb" onclick={onback} title="Назад"><ChevronLeft size={20} /></button>
    {/if}
    {#if !inTrash}
      <button class="tb" class:on={is("heading")} title="Заголовок" onclick={() => chain().toggleHeading({ level: 2 }).run()}
        ><Heading size={17} /></button
      >
      <button class="tb" class:on={is("bold")} title="Жирный (⌘B)" onclick={() => chain().toggleBold().run()}
        ><Bold size={16} /></button
      >
      <button class="tb" class:on={is("italic")} title="Курсив (⌘I)" onclick={() => chain().toggleItalic().run()}
        ><Italic size={16} /></button
      >
      <span class="sep"></span>
      <button class="tb" class:on={is("bulletList")} title="Список" onclick={() => chain().toggleBulletList().run()}
        ><List size={17} /></button
      >
      <button
        class="tb"
        class:on={is("orderedList")}
        title="Нумерованный список"
        onclick={() => chain().toggleOrderedList().run()}><ListOrdered size={17} /></button
      >
      <button class="tb" class:on={is("taskList")} title="Чек-лист" onclick={() => chain().toggleTaskList().run()}
        ><ListChecks size={17} /></button
      >
      <span class="sep"></span>
      {#if vault}
        <button class="tb" title="Секретное поле (пароль, PIN, ключ)" onclick={() => session && insertSecret(session.editor)}
          ><KeyRound size={17} /></button
        >
      {/if}
      <button class="tb" title="Прикрепить файл" onclick={() => fileInput?.click()}><Paperclip size={17} /></button>
      <input bind:this={fileInput} type="file" multiple hidden onchange={pickFiles} />
    {/if}
    <div class="flex-1"></div>
    {#if inTrash}
      <button class="tb text-sm" title="Восстановить" onclick={() => run(() => ops.restore(id))}>
        <RotateCcw size={16} /> <span class="ml-1">Восстановить</span>
      </button>
      <button
        class="tb text-sm text-red-500"
        title="Удалить навсегда"
        onclick={() => confirm("Удалить заметку навсегда на всех устройствах?") && run(() => ops.purge(id), true)}
      >
        <Trash2 size={16} />
      </button>
    {:else if row}
      {#if !vault}
      <label class="tb relative" title="Переместить в папку">
        <FolderInput size={17} />
        <select
          class="absolute inset-0 opacity-0"
          value={row.folder_id}
          onchange={(e) => run(() => api.moveNote(id, (e.target as HTMLSelectElement).value))}
        >
          <option value="">Без папки</option>
          {#each folders as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
        </select>
      </label>
      {/if}
      <button
        class="tb"
        class:on={row.pinned}
        title={row.pinned ? "Открепить" : "Закрепить"}
        onclick={() => run(() => ops.pin(id, !row!.pinned))}
      >
        {#if row.pinned}<PinOff size={17} />{:else}<Pin size={17} />{/if}
      </button>
      <button class="tb" title="В корзину" onclick={() => run(() => ops.remove(id), true)}><Trash2 size={17} /></button>
    {/if}
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="mx-auto max-w-3xl px-6 pt-4 sm:px-10">
      {#if row}
        <div class="mb-3 text-center text-xs" style="color: var(--fg-dim)">
          {formatDate(row.updated_at)}{#if inTrash}&nbsp;· в корзине{/if}
        </div>
      {/if}
      {#if loading}<div class="text-sm" style="color: var(--fg-dim)">Загрузка…</div>{/if}
      <div bind:this={host}></div>
    </div>
  </div>
</div>

<style>
  .tb {
    display: inline-flex;
    align-items: center;
    padding: 6px;
    border-radius: 6px;
    color: var(--fg-dim);
  }
  .tb:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .tb.on {
    color: var(--color-accent-strong);
    background: var(--bg-hover);
  }
  .sep {
    width: 1px;
    height: 18px;
    margin: 0 4px;
    background: var(--border);
  }
  .toolbar {
    overflow-x: auto;
    scrollbar-width: none;
  }
</style>
