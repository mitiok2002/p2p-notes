<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { ChevronLeft, FileText, Lock, Paperclip, Pin, Search, Settings, SquarePen, Trash2, X } from "@lucide/svelte";
  import { api, type Folder, type NoteRow, type View } from "../lib/api";
  import { formatDate, formatMonthYear, t } from "../lib/i18n";

  let {
    notes,
    folders = [],
    view = { kind: "all" },
    activeTag = null,
    title,
    narrow,
    trash,
    query = $bindable(),
    selected,
    onopen,
    onnew,
    onback,
    onclearTag,
    vault,
  }: {
    notes: NoteRow[];
    folders?: Folder[];
    view?: View;
    activeTag?: string | null;
    title: string;
    narrow: boolean;
    trash: boolean;
    query: string;
    selected: string | null;
    onopen: (id: string) => void;
    onnew: () => void;
    onback: () => void;
    onclearTag?: () => void;
    /** Vault list: lock, settings and a trash toggle in the header. */
    vault?: { onlock: () => void; onsettings: () => void; ontrash: () => void };
  } = $props();

  const hasSubfolders = $derived(
    view.kind === "folder" && folders.some((f) => f.parent_id === view.id),
  );
  let groupMode = $state<"folder" | "date">("folder");
  const effectiveGroupMode = $derived(hasSubfolders && !trash ? groupMode : "date");

  // Reset to folder grouping automatically whenever switching to a parent folder with subfolders
  let lastFolderId = "";
  $effect(() => {
    const cur = view.kind === "folder" ? view.id : "";
    if (cur !== lastFolderId) {
      lastFolderId = cur;
      groupMode = "folder";
    }
  });

  // Thumbnail ObjectURL cache
  let thumbUrls = $state<Record<string, string>>({});
  const pendingThumbs = new Set<string>();
  const missingThumbs = new Set<string>();
  let blobTick = $state(0);

  onMount(() => {
    const onBlob = () => {
      missingThumbs.clear();
      blobTick++;
    };
    window.addEventListener("notes-blob-ready", onBlob);
    return () => window.removeEventListener("notes-blob-ready", onBlob);
  });

  onDestroy(() => {
    for (const url of Object.values(thumbUrls)) URL.revokeObjectURL(url);
  });

  $effect(() => {
    blobTick;
    for (const n of notes) {
      if (!n.thumb_hash || !n.thumb_key) continue;
      const cacheKey = `${n.thumb_hash}:${n.thumb_key}`;
      if (thumbUrls[cacheKey] || pendingThumbs.has(cacheKey) || missingThumbs.has(cacheKey)) continue;
      const hash = n.thumb_hash;
      const key = n.thumb_key;
      const mime = n.thumb_mime || "image/png";
      pendingThumbs.add(cacheKey);
      (async () => {
        try {
          const have = await api.hasAttachment(hash);
          if (!have) {
            missingThumbs.add(cacheKey);
            return;
          }
          const bytes = await api.readAttachment(hash, key);
          const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: mime }));
          thumbUrls = { ...thumbUrls, [cacheKey]: url };
        } catch {
          missingThumbs.add(cacheKey);
        } finally {
          pendingThumbs.delete(cacheKey);
        }
      })();
    }
  });

  type NoteGroup = { key: string; label: string; items: NoteRow[] };

  const groups = $derived.by<NoteGroup[]>(() => {
    if (notes.length === 0) return [];

    if (effectiveGroupMode === "folder" && view.kind === "folder") {
      const rootId = view.id;
      const byParent = new Map<string, Folder[]>();
      for (const f of folders) {
        const list = byParent.get(f.parent_id || "");
        if (list) list.push(f);
        else byParent.set(f.parent_id || "", [f]);
      }

      const orderedFolders: { id: string; label: string }[] = [{ id: rootId, label: t("list.inThisFolder") }];
      const walk = (pid: string, prefix: string, seen: Set<string>) => {
        for (const child of byParent.get(pid) ?? []) {
          if (seen.has(child.id)) continue;
          seen.add(child.id);
          const path = prefix ? `${prefix} / ${child.name}` : child.name;
          orderedFolders.push({ id: child.id, label: path });
          walk(child.id, path, seen);
        }
      };
      walk(rootId, "", new Set([rootId]));

      const byFolder = new Map<string, NoteRow[]>();
      for (const n of notes) {
        const list = byFolder.get(n.folder_id);
        if (list) list.push(n);
        else byFolder.set(n.folder_id, [n]);
      }

      const result: NoteGroup[] = [];
      for (const f of orderedFolders) {
        const items = byFolder.get(f.id);
        if (items?.length) {
          result.push({ key: `f:${f.id}`, label: f.label, items });
          byFolder.delete(f.id);
        }
      }
      for (const [fid, items] of byFolder.entries()) {
        const name = folders.find((f) => f.id === fid)?.name ?? t("list.folder");
        result.push({ key: `f:${fid}`, label: name, items });
      }
      return result;
    }

    // Date grouping: Pinned -> Today -> Yesterday -> Previous 30 days -> <Month Year>
    if (trash) {
      return [{ key: "trash", label: "", items: notes }];
    }

    const now = new Date();
    const startToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const startYesterday = startToday - 86_400_000;
    const start30Days = startToday - 30 * 86_400_000;

    const pinned: NoteRow[] = [];
    const todayItems: NoteRow[] = [];
    const yesterdayItems: NoteRow[] = [];
    const prev30Items: NoteRow[] = [];
    const monthBuckets = new Map<string, { label: string; items: NoteRow[] }>();

    for (const n of notes) {
      if (n.pinned) {
        pinned.push(n);
        continue;
      }
      const ts = n.updated_at || n.created_at;
      if (ts >= startToday) todayItems.push(n);
      else if (ts >= startYesterday) yesterdayItems.push(n);
      else if (ts >= start30Days) prev30Items.push(n);
      else {
        const d = new Date(ts);
        const mk = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
        let bucket = monthBuckets.get(mk);
        if (!bucket) {
          bucket = { label: formatMonthYear(ts), items: [] };
          monthBuckets.set(mk, bucket);
        }
        bucket.items.push(n);
      }
    }

    const result: NoteGroup[] = [];
    if (pinned.length) result.push({ key: "pinned", label: t("list.groupPinned"), items: pinned });
    if (todayItems.length) result.push({ key: "today", label: t("list.groupToday"), items: todayItems });
    if (yesterdayItems.length) result.push({ key: "yesterday", label: t("list.groupYesterday"), items: yesterdayItems });
    if (prev30Items.length) result.push({ key: "prev30", label: t("list.groupPrev30"), items: prev30Items });
    for (const [mk, b] of monthBuckets.entries()) {
      result.push({ key: `m:${mk}`, label: b.label, items: b.items });
    }
    return result;
  });

  function thumbUrl(n: NoteRow): string | null {
    if (!n.thumb_hash || !n.thumb_key) return null;
    return thumbUrls[`${n.thumb_hash}:${n.thumb_key}`] ?? null;
  }
</script>

<section
  class="safe-top flex h-full flex-col border-r {narrow ? 'w-full' : 'w-80 shrink-0'}"
  style="background: var(--bg-list); border-color: var(--border)"
>
  <header class="flex items-center gap-2 px-3 pt-3 pb-2">
    {#if narrow}
      <button class="btn" onclick={onback} title={t("list.foldersBack")}><ChevronLeft size={20} /></button>
    {/if}
    <h1 class="flex-1 truncate text-base font-semibold">{title}</h1>
    {#if vault}
      <button
        class="btn"
        class:on={trash}
        onclick={vault.ontrash}
        title={trash ? t("list.backToVault") : t("list.vaultTrash")}><Trash2 size={17} /></button
      >
      <button class="btn" onclick={vault.onsettings} title={t("list.vaultSettings")}><Settings size={17} /></button>
      <button class="btn" onclick={vault.onlock} title={t("list.lockVault")}><Lock size={17} /></button>
    {/if}
    {#if !trash}
      <button class="btn" onclick={onnew} title={t("list.newNoteShortcut")}><SquarePen size={18} /></button>
    {/if}
  </header>

  <div class="px-3 pb-2">
    <label
      class="flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-sm"
      style="background: var(--bg); border-color: var(--border)"
    >
      <Search size={14} style="color: var(--fg-dim)" />
      <input class="flex-1 bg-transparent outline-none" placeholder={t("common.search")} bind:value={query} />
      {#if query}
        <button type="button" class="text-xs opacity-60 hover:opacity-100" onclick={() => (query = "")}>
          <X size={13} />
        </button>
      {/if}
    </label>
  </div>

  {#if activeTag || (hasSubfolders && !trash)}
    <div class="flex flex-wrap items-center justify-between gap-2 px-3 pb-2">
      {#if activeTag}
        <button
          type="button"
          class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-xs font-medium"
          style="background: var(--accent-soft); color: var(--accent-strong)"
          title={t("list.clearTag")}
          onclick={() => onclearTag?.()}
        >
          <span>#{activeTag}</span>
          <X size={12} />
        </button>
      {:else}
        <span></span>
      {/if}

      {#if hasSubfolders && !trash}
        <div class="inline-flex rounded-full border p-0.5 text-xs" style="border-color: var(--border); background: var(--bg)">
          <button
            type="button"
            class="seg-pill"
            class:active={groupMode === "folder"}
            onclick={() => (groupMode = "folder")}>{t("list.groupByFolder")}</button
          >
          <button
            type="button"
            class="seg-pill"
            class:active={groupMode === "date"}
            onclick={() => (groupMode = "date")}>{t("list.groupByDate")}</button
          >
        </div>
      {/if}
    </div>
  {/if}

  {#if trash && !vault}
    <p class="px-4 pb-2 text-xs" style="color: var(--fg-dim)">{t("list.trashNotice")}</p>
  {/if}

  <div class="flex-1 overflow-y-auto" style="padding-bottom: calc(1.25rem + var(--safe-bottom))">
    {#each groups as g (g.key)}
      {#if g.label}
        <div class="group-hdr">{g.label}</div>
      {/if}
      <ul>
        {#each g.items as n (n.id)}
          {@const tUrl = thumbUrl(n)}
          <li>
            <button class="note" class:active={n.id === selected} onclick={() => onopen(n.id)}>
              <div class="flex items-start gap-2.5">
                <div class="min-w-0 flex-1">
                  <!-- Line 1: Title -->
                  <div class="np-editor-body flex items-center gap-1.5">
                    {#if n.pinned}<Pin size={12} class="shrink-0" style="color: var(--accent-strong)" />{/if}
                    <span class="truncate font-semibold">{n.title || t("common.untitled")}</span>
                  </div>
                  <!-- Line 2: Snippet -->
                  <div
                    class="np-editor-body mt-0.5 line-clamp-2 whitespace-pre-line text-xs leading-snug"
                    style="color: var(--fg-dim)"
                  >{n.snippet || t("list.noText")}</div>
                  <!-- Optional PDF match excerpt -->
                  {#if n.pdf_match}
                    <div
                      class="mt-1 flex items-start gap-1 rounded px-1.5 py-1 text-[11px] leading-snug"
                      style="background: var(--accent-soft); color: var(--fg)"
                    >
                      <FileText size={11} class="mt-0.5 shrink-0" style="color: var(--accent-strong)" />
                      <div class="min-w-0 flex-1">
                        <span class="font-medium">{n.pdf_match.name}:</span>
                        <span class="line-clamp-2 opacity-85">{n.pdf_match.excerpt}</span>
                      </div>
                    </div>
                  {/if}
                  <!-- Line 3: Metadata row -->
                  <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11px]" style="color: var(--fg-dim)">
                    <span class="shrink-0">{formatDate(n.updated_at)}</span>
                    {#if n.has_pdf}
                      <span class="meta-pill pdf">PDF</span>
                    {/if}
                    {#if n.has_attachments && !n.has_pdf}
                      <Paperclip size={11} class="shrink-0" />
                    {/if}
                    {#each (n.tags ?? []).slice(0, 3) as tg (tg)}
                      <span class="meta-pill">#{tg}</span>
                    {/each}
                    {#if (n.tags?.length ?? 0) > 3}
                      <span class="text-[10px]">+{n.tags.length - 3}</span>
                    {/if}
                  </div>
                </div>
                {#if tUrl}
                  <img
                    src={tUrl}
                    alt=""
                    class="h-[52px] w-[52px] shrink-0 rounded-lg border object-cover"
                    style="border-color: var(--border)"
                  />
                {/if}
              </div>
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <div class="px-4 py-8 text-center text-sm" style="color: var(--fg-dim)">
        {query ? t("list.nothingFound") : trash ? t("list.trashEmpty") : t("list.noNotes")}
      </div>
    {/each}
  </div>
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
  .seg-pill {
    padding: 0.12rem 0.5rem;
    border-radius: 999px;
    color: var(--fg-dim);
  }
  .seg-pill.active {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 550;
  }
  .group-hdr {
    padding: 0.55rem 0.95rem 0.25rem;
    font-size: 0.7rem;
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--fg-dim);
  }
  .note {
    display: block;
    width: calc(100% - 1rem);
    margin: 0 0.5rem 2px;
    padding: 0.58rem 0.72rem;
    border-radius: 9px;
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
  .meta-pill {
    display: inline-flex;
    align-items: center;
    padding: 0 0.38rem;
    border-radius: 999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
    font-size: 10.5px;
    line-height: 1.45;
  }
  .meta-pill.pdf {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
</style>
