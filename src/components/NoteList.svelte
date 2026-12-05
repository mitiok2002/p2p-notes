<script lang="ts">
  import { ChevronLeft, Lock, Paperclip, Pin, Search, Settings, SquarePen, Trash2 } from "@lucide/svelte";
  import { formatDate, type NoteRow } from "../lib/api";

  let {
    notes,
    title,
    narrow,
    trash,
    query = $bindable(),
    selected,
    onopen,
    onnew,
    onback,
    vault,
  }: {
    notes: NoteRow[];
    title: string;
    narrow: boolean;
    trash: boolean;
    query: string;
    selected: string | null;
    onopen: (id: string) => void;
    onnew: () => void;
    onback: () => void;
    /** Vault list: lock, settings and a trash toggle in the header. */
    vault?: { onlock: () => void; onsettings: () => void; ontrash: () => void };
  } = $props();
</script>

<section
  class="safe-top flex flex-col border-r {narrow ? 'w-full' : 'w-72 shrink-0'}"
  style="background: var(--bg-list); border-color: var(--border)"
>
  <header class="flex items-center gap-2 px-3 pt-3 pb-2">
    {#if narrow}
      <button class="btn" onclick={onback} title="Папки"><ChevronLeft size={20} /></button>
    {/if}
    <h1 class="flex-1 truncate text-base font-semibold">{title}</h1>
    {#if vault}
      <button class="btn" class:on={trash} onclick={vault.ontrash} title={trash ? "Назад к сейфу" : "Корзина сейфа"}
        ><Trash2 size={17} /></button
      >
      <button class="btn" onclick={vault.onsettings} title="Настройки сейфа"><Settings size={17} /></button>
      <button class="btn" onclick={vault.onlock} title="Закрыть сейф"><Lock size={17} /></button>
    {/if}
    {#if !trash}
      <button class="btn" onclick={onnew} title="Новая заметка (⌘N)"><SquarePen size={18} /></button>
    {/if}
  </header>
  <div class="px-3 pb-2">
    <label
      class="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm"
      style="background: var(--bg-hover)"
    >
      <Search size={14} style="color: var(--fg-dim)" />
      <input class="flex-1 bg-transparent outline-none" placeholder="Поиск" bind:value={query} />
    </label>
  </div>
  {#if trash && !vault}
    <p class="px-4 pb-2 text-xs" style="color: var(--fg-dim)">Заметки удаляются навсегда через 30 дней.</p>
  {/if}

  <ul class="flex-1 overflow-y-auto pb-6">
    {#each notes as n (n.id)}
      <li>
        <button
          class="note"
          class:active={n.id === selected}
          onclick={() => onopen(n.id)}
        >
          <div class="flex items-center gap-1.5">
            {#if n.pinned}<Pin size={12} class="shrink-0 text-accent-strong" />{/if}
            <span class="truncate font-semibold">{n.title || "Новая заметка"}</span>
          </div>
          <div class="flex items-center gap-2 text-xs" style="color: var(--fg-dim)">
            <span class="shrink-0">{formatDate(n.updated_at)}</span>
            <span class="truncate">{n.snippet || "Нет текста"}</span>
            {#if n.has_attachments}<Paperclip size={11} class="shrink-0" />{/if}
          </div>
        </button>
      </li>
    {:else}
      <li class="px-4 py-8 text-center text-sm" style="color: var(--fg-dim)">
        {query ? "Ничего не найдено" : trash ? "Корзина пуста" : "Нет заметок"}
      </li>
    {/each}
  </ul>
</section>

<svelte:window
  onkeydown={(e) => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "n" && !trash) {
      e.preventDefault();
      onnew();
    }
  }}
/>

<style>
  .btn {
    padding: 5px;
    border-radius: 6px;
    color: var(--fg-dim);
  }
  .btn:hover,
  .btn.on {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .note {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: calc(100% - 1rem);
    margin: 0 0.5rem;
    padding: 0.55rem 0.7rem;
    border-radius: 8px;
    text-align: left;
    font-size: 0.875rem;
    border-bottom: 1px solid var(--border);
  }
  .note:hover {
    background: var(--bg-hover);
  }
  .note.active {
    background: var(--bg-sel);
    border-color: transparent;
  }
</style>
