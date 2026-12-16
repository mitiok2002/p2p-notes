<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    ChevronLeft,
    FileText,
    Lock,
    Menu,
    Mic,
    MoreHorizontal,
    Paperclip,
    Pin,
    Plus,
    Search,
    Settings,
    SquarePen,
    Trash2,
    X,
  } from "@lucide/svelte";
  import { api, type Folder, type NoteRow, type TagCount, type View, type VoiceResult } from "../lib/api";
  import { formatDate, formatMonthYear, t } from "../lib/i18n";
  import { prefs } from "../lib/prefs";
  import { createHoldTapHandlers, formatHotkeyDisplay, voiceState } from "../lib/voice.svelte";
  import VoiceHud from "./VoiceHud.svelte";

  let {
    notes,
    folders = [],
    tags: _tags = [],
    view = { kind: "all" },
    activeTag = null,
    title,
    narrow,
    showDrawerToggle = false,
    trash,
    query = $bindable(),
    selected,
    hasUpdate = false,
    onopen,
    onnew,
    onvoice,
    onback,
    onclearTag,
    onselectTag: _onselectTag,
    onopenDrawer,
    onopenSettings,
    vault,
  }: {
    notes: NoteRow[];
    folders?: Folder[];
    tags?: TagCount[];
    view?: View;
    activeTag?: string | null;
    title: string;
    narrow: boolean;
    showDrawerToggle?: boolean;
    trash: boolean;
    query: string;
    selected: string | null;
    hasUpdate?: boolean;
    onopen: (id: string) => void;
    onnew: () => void;
    onvoice?: (result: VoiceResult) => void | Promise<void>;
    onback: () => void;
    onclearTag?: () => void;
    onselectTag?: (tag: string | null) => void;
    onopenDrawer?: () => void;
    onopenSettings?: () => void;
    /** Vault list: lock, settings and a trash toggle in the header. */
    vault?: { onlock: () => void; onsettings: () => void; ontrash: () => void };
  } = $props();

  let vaultMenuEl: HTMLElement | undefined = $state();
  let vaultMenuBtn: HTMLButtonElement | undefined = $state();
  let vaultMenuOpen = $state(false);
  let vaultMenuPos = $state({ top: 52, right: 12 });
  let wasVaultMenuOpenOnPointerDown = false;

  function toggleVaultMenu() {
    if (wasVaultMenuOpenOnPointerDown) {
      wasVaultMenuOpenOnPointerDown = false;
      return;
    }
    if (!vaultMenuEl) return;
    if (vaultMenuBtn) {
      const rect = vaultMenuBtn.getBoundingClientRect();
      vaultMenuPos = {
        top: Math.round(rect.bottom + 6),
        right: Math.max(8, Math.round(window.innerWidth - rect.right)),
      };
    }
    vaultMenuEl.togglePopover();
  }

  function closeVaultMenu() {
    if (vaultMenuEl?.matches(":popover-open")) {
      vaultMenuEl.hidePopover();
    }
  }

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
    const needed = new Set<string>();
    for (const n of notes) {
      if (n.thumb_hash && n.thumb_key) {
        needed.add(`${n.thumb_hash}:${n.thumb_key}`);
      }
    }
    const currentThumbs = untrack(() => thumbUrls);
    let pruned = false;
    const nextThumbs: Record<string, string> = {};
    for (const [k, url] of Object.entries(currentThumbs)) {
      if (needed.has(k)) {
        nextThumbs[k] = url;
      } else {
        URL.revokeObjectURL(url);
        pruned = true;
      }
    }
    if (pruned) {
      thumbUrls = nextThumbs;
    }

    for (const n of notes) {
      if (!n.thumb_hash || !n.thumb_key) continue;
      const cacheKey = `${n.thumb_hash}:${n.thumb_key}`;
      if (nextThumbs[cacheKey] || pendingThumbs.has(cacheKey) || missingThumbs.has(cacheKey)) continue;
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
          const stillNeeded = notes.some((item) => item.thumb_hash === hash && item.thumb_key === key);
          if (!stillNeeded) {
            URL.revokeObjectURL(url);
            return;
          }
          thumbUrls = { ...untrack(() => thumbUrls), [cacheKey]: url };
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

  const voiceHandlers = createHoldTapHandlers(
    () => "list",
    () => Boolean(vault),
    (res) => onvoice?.(res),
  );
  const listRecording = $derived(voiceState.status === "recording" && voiceState.target === "list");
  const voiceBusy = $derived(voiceState.status === "transcribing");

  function thumbUrl(n: NoteRow): string | null {
    if (!n.thumb_hash || !n.thumb_key) return null;
    return thumbUrls[`${n.thumb_hash}:${n.thumb_key}`] ?? null;
  }
</script>

<section
  class="safe-top relative flex h-full flex-col border-r {narrow ? 'w-full' : showDrawerToggle ? 'w-72 shrink-0' : 'w-80 shrink-0'}"
  style="background: var(--bg-list); border-color: var(--border)"
>
  <header class="flex h-12 shrink-0 items-center gap-2 border-b px-3" style="border-color: var(--border)">
    {#if narrow && !vault}
      <button
        type="button"
        class="btn"
        aria-label={t("nav.folders")}
        title={t("nav.folders")}
        onclick={() => (onopenDrawer ? onopenDrawer() : onback())}
      >
        <Menu size={20} />
      </button>
      <h1 class="flex-1 truncate text-base font-semibold">{title}</h1>
      <button
        type="button"
        class="btn relative"
        aria-label={t("sidebar.settings")}
        title={t("sidebar.settings")}
        onclick={() => onopenSettings?.()}
      >
        <Settings size={18} />
        {#if hasUpdate}
          <span class="update-dot" aria-hidden="true"></span>
        {/if}
      </button>
    {:else if narrow && vault}
      {#if trash}
        <button
          type="button"
          class="btn"
          aria-label={t("list.backToVault")}
          title={t("list.backToVault")}
          onclick={vault.ontrash}
        >
          <ChevronLeft size={20} />
        </button>
      {/if}
      <h1 class="flex-1 truncate text-base font-semibold">{title}</h1>
      <button
        type="button"
        class="btn"
        aria-label={t("list.lockVault")}
        title={t("list.lockVault")}
        onclick={vault.onlock}
      >
        <Lock size={17} />
      </button>
      <button
        bind:this={vaultMenuBtn}
        type="button"
        class="btn"
        aria-label={t("nav.moreActions")}
        title={t("nav.moreActions")}
        aria-haspopup="menu"
        aria-expanded={vaultMenuOpen}
        aria-controls="vault-more-menu"
        onpointerdown={() => {
          wasVaultMenuOpenOnPointerDown = vaultMenuOpen;
        }}
        onclick={toggleVaultMenu}
      >
        <MoreHorizontal size={18} />
      </button>
      <div
        bind:this={vaultMenuEl}
        id="vault-more-menu"
        popover="auto"
        role="menu"
        aria-label={t("nav.moreActions")}
        class="np-popover vault-menu"
        style="top: {vaultMenuPos.top}px; right: {vaultMenuPos.right}px"
        ontoggle={(e) => (vaultMenuOpen = (e as ToggleEvent).newState === "open")}
      >
        <button
          type="button"
          role="menuitem"
          class="vault-menu-item"
          class:active={trash}
          onclick={() => {
            closeVaultMenu();
            vault.ontrash();
          }}
        >
          <Trash2 size={15} />
          <span>{trash ? t("list.backToVault") : t("list.vaultTrash")}</span>
        </button>
        <button
          type="button"
          role="menuitem"
          class="vault-menu-item"
          onclick={() => {
            closeVaultMenu();
            vault.onsettings();
          }}
        >
          <Settings size={15} />
          <span>{t("list.vaultSettings")}</span>
        </button>
      </div>
    {:else}
      {#if showDrawerToggle}
        <button
          type="button"
          class="btn"
          aria-label={t("nav.folders")}
          title={t("nav.folders")}
          onclick={() => onopenDrawer?.()}
        >
          <Menu size={18} />
        </button>
      {/if}
      <h1 class="flex-1 truncate text-base font-semibold">{title}</h1>
      {#if vault}
        <button
          type="button"
          class="btn"
          class:on={trash}
          aria-pressed={trash}
          aria-label={trash ? t("list.backToVault") : t("list.vaultTrash")}
          title={trash ? t("list.backToVault") : t("list.vaultTrash")}
          onclick={vault.ontrash}><Trash2 size={17} /></button
        >
        <button
          type="button"
          class="btn"
          aria-label={t("list.vaultSettings")}
          title={t("list.vaultSettings")}
          onclick={vault.onsettings}><Settings size={17} /></button
        >
        <button
          type="button"
          class="btn"
          aria-label={t("list.lockVault")}
          title={t("list.lockVault")}
          onclick={vault.onlock}><Lock size={17} /></button
        >
      {/if}
      {#if !trash}
        {#if onvoice}
          <button
            type="button"
            class="btn mic-hdr-btn"
            class:recording={listRecording}
            disabled={voiceBusy}
            aria-label={t("voice.micLabel")}
            title={t("voice.quickTooltip", { hotkey: formatHotkeyDisplay(prefs.voiceHotkey) })}
            {...voiceHandlers}
          >
            <Mic size={17} />
          </button>
        {/if}
        <button
          type="button"
          class="btn"
          aria-label={t("list.newNoteShortcut")}
          title={t("list.newNoteShortcut")}
          onclick={onnew}><SquarePen size={18} /></button
        >
      {/if}
    {/if}
  </header>

  <div class="px-3 pt-2.5 pb-2">
    <label
      class="search-box flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-sm"
      style="background: var(--bg); border-color: var(--border)"
    >
      <Search size={14} style="color: var(--fg-dim)" />
      <input
        class="search-input flex-1 bg-transparent outline-none"
        placeholder={t("common.search")}
        aria-label={t("common.search")}
        bind:value={query}
      />
      {#if query}
        <button
          type="button"
          class="inline-flex min-h-[28px] min-w-[28px] items-center justify-center rounded opacity-60 hover:opacity-100"
          aria-label={t("common.clear")}
          title={t("common.clear")}
          onclick={() => (query = "")}
        >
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
          aria-label={t("list.clearTag")}
          onclick={() => onclearTag?.()}
        >
          <span>#{activeTag}</span>
          <X size={12} />
        </button>
      {:else}
        <span></span>
      {/if}

      {#if hasSubfolders && !trash}
        <div
          class="inline-flex rounded-full border p-0.5 text-xs"
          style="border-color: var(--border); background: var(--bg)"
          role="group"
          aria-label={t("list.groupByFolder")}
        >
          <button
            type="button"
            class="seg-pill"
            class:active={groupMode === "folder"}
            aria-pressed={groupMode === "folder"}
            onclick={() => (groupMode = "folder")}>{t("list.groupByFolder")}</button
          >
          <button
            type="button"
            class="seg-pill"
            class:active={groupMode === "date"}
            aria-pressed={groupMode === "date"}
            onclick={() => (groupMode = "date")}>{t("list.groupByDate")}</button
          >
        </div>
      {/if}
    </div>
  {/if}

  {#if trash && !vault}
    <p class="px-4 pb-2 text-xs" style="color: var(--fg-dim)">{t("list.trashNotice")}</p>
  {/if}

  <div
    class="flex-1 overflow-y-auto"
    style={narrow ? "padding-bottom: calc(5rem + var(--safe-bottom))" : "padding-bottom: calc(1.25rem + var(--safe-bottom))"}
  >
    {#each groups as g (g.key)}
      {#if g.label}
        <div class="group-hdr">{g.label}</div>
      {/if}
      <ul>
        {#each g.items as n (n.id)}
          {@const tUrl = thumbUrl(n)}
          <li>
            <button
              type="button"
              class="note"
              class:active={n.id === selected}
              aria-current={selected === n.id ? "true" : undefined}
              onclick={() => onopen(n.id)}
            >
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
                    {#if n.source === "voice"}
                      <span class="meta-pill voice">
                        <Mic size={10} />
                        <span>{vault ? t("voice.badgeLocal") : t("voice.badge")}</span>
                      </span>
                    {/if}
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

  {#if narrow && !trash}
    <div class="fab-layer">
      {#if voiceState.target === "list" && voiceState.status !== "idle"}
        <div class="self-center">
          <VoiceHud narrow={true} />
        </div>
      {/if}
      <div class="fab-cluster">
        {#if onvoice}
          <button
            type="button"
            class="fab-mic"
            class:recording={listRecording}
            disabled={voiceBusy}
            aria-label={t("voice.micLabel")}
            title={t("voice.micLabel")}
            {...voiceHandlers}
          >
            <Mic size={20} />
          </button>
        {/if}
        <button
          type="button"
          class="inline-flex min-h-[44px] items-center gap-1.5 rounded-full px-4 text-sm font-semibold shadow-lg"
          style="background: var(--accent); color: var(--accent-fg)"
          onclick={onnew}
        >
          <Plus size={17} />
          <span>{t("nav.newNote")}</span>
          {#if vault}
            <Lock size={14} class="opacity-90" />
          {/if}
        </button>
      </div>
    </div>
  {/if}
</section>

<style>
  .btn {
    padding: 5px;
    border-radius: 6px;
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .btn:hover,
  .btn.on {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .update-dot {
    position: absolute;
    top: 4px;
    right: 4px;
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: var(--accent);
  }
  .np-popover.vault-menu {
    position: fixed;
    inset: auto;
    margin: 0;
    min-width: 196px;
    padding: 0.35rem;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.2);
  }
  .vault-menu-item {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    width: 100%;
    padding: 0.5rem 0.65rem;
    border-radius: 7px;
    font-size: 0.85rem;
    text-align: left;
    color: var(--fg);
  }
  .vault-menu-item:hover {
    background: var(--bg-hover);
  }
  .vault-menu-item.active {
    background: var(--bg-sel);
    color: var(--sel-fg);
    font-weight: 500;
  }
  .search-box {
    transition: border-color 0.12s, box-shadow 0.12s;
  }
  .search-box:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  .search-input:focus-visible {
    outline: none;
  }
  .seg-pill {
    padding: 0.12rem 0.5rem;
    border-radius: 999px;
    color: var(--fg-dim);
  }
  .seg-pill.active {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 500;
  }
  .group-hdr {
    padding: 0.55rem 0.95rem 0.25rem;
    font-size: 0.7rem;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--fg-dim);
  }
  .note {
    position: relative;
    display: block;
    width: calc(100% - 1rem);
    margin: 0 0.5rem 2px;
    padding: 0.58rem 0.72rem;
    border-radius: 9px;
    text-align: left;
    font-size: 0.875rem;
  }
  .note::after {
    content: "";
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 0;
    height: 1px;
    background: var(--border);
    pointer-events: none;
  }
  .note:hover {
    background: var(--bg-hover);
  }
  .note.active {
    background: var(--bg-sel);
  }
  .note:hover::after,
  .note.active::after,
  li:last-child .note::after {
    display: none;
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
  .meta-pill.voice {
    gap: 3px;
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
  .mic-hdr-btn {
    color: var(--accent-strong);
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    -webkit-tap-highlight-color: transparent;
    touch-action: none;
  }
  .mic-hdr-btn.recording {
    background: var(--danger-solid);
    color: var(--danger-fg);
  }
  .mic-hdr-btn:disabled {
    opacity: 0.48;
  }
  .fab-layer {
    position: absolute;
    left: 12px;
    right: 12px;
    bottom: 12px;
    z-index: 20;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 8px;
    pointer-events: none;
  }
  .fab-layer > :global(*) {
    pointer-events: auto;
  }
  .fab-cluster {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .fab-mic {
    width: 44px;
    height: 44px;
    border-radius: 9999px;
    background: var(--bg-elevated);
    color: var(--accent-strong);
    border: 1px solid var(--border);
    box-shadow: 0 6px 18px rgba(0, 0, 0, 0.14);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: transform 120ms, background 150ms, border-color 150ms, color 150ms;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    -webkit-tap-highlight-color: transparent;
    touch-action: none;
  }
  .fab-mic:hover:not(:disabled) {
    border-color: var(--accent);
    background: var(--bg-list);
  }
  .fab-mic:active:not(:disabled),
  .fab-mic.recording {
    transform: scale(0.95);
    background: var(--danger-solid);
    color: var(--danger-fg);
    border-color: var(--danger-solid);
  }
  .fab-mic:disabled {
    opacity: 0.48;
  }
</style>
