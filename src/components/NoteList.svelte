<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    ChevronDown,
    ChevronLeft,
    FileText,
    Folder as FolderIcon,
    Lock,
    Menu,
    Mic,
    Paperclip,
    Pin,
    PinOff,
    RotateCcw,
    Search,
    Settings,
    SquarePen,
    Trash2,
    X,
  } from "@lucide/svelte";
  import { api, type Folder, type NoteRow, type TagCount, type View, type VoiceResult } from "../lib/api";
  import { getFolderColor, getFolderIcon } from "../lib/folderStyle";
  import { formatDate, formatMonthYear, t } from "../lib/i18n";
  import { prefs } from "../lib/prefs";
  import { swipeRow } from "../lib/swipeRow";
  import { createHoldTapHandlers, formatHotkeyDisplay, voiceState } from "../lib/voice.svelte";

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
    onselectFolder,
    onopenDrawer,
    onopenSettings,
    onemptyTrash,
    onpin,
    ondelete,
    onrestore,
    onpurge,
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
    onselectFolder?: (folderId: string | null) => void;
    onopenDrawer?: () => void;
    onopenSettings?: () => void;
    onemptyTrash?: () => void | Promise<void>;
    onpin?: (id: string, pinned: boolean) => void | Promise<void>;
    ondelete?: (id: string) => void | Promise<void>;
    onrestore?: (id: string) => void | Promise<void>;
    onpurge?: (id: string) => void | Promise<void>;
    /** Vault list: lock, settings and a trash toggle in the header. */
    vault?: { onlock: () => void; onsettings: () => void; ontrash: () => void };
  } = $props();

  let narrowRootEl = $state<HTMLElement | null>(null);
  let largeTitleEl = $state<HTMLHeadingElement | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let scrolled = $state(false);
  let searchOpen = $state(false);
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let pinnedExpanded = $state(true);

  $effect(() => {
    if (query.trim() && narrow) searchOpen = true;
  });

  function toggleSearch() {
    searchOpen = !searchOpen;
    if (searchOpen) {
      queueMicrotask(() => searchInputEl?.focus());
    } else if (query) {
      query = "";
    }
  }

  function updateScrollProgress(top: number) {
    const h1H = largeTitleEl?.offsetHeight || 40;
    const outP = Math.max(0, Math.min(1, (top - 4) / Math.max(24, h1H * 0.65)));
    const inP = Math.max(0, Math.min(1, (top - h1H * 0.62) / 28));
    narrowRootEl?.style.setProperty("--list-title-out", outP.toFixed(3));
    narrowRootEl?.style.setProperty("--list-title-in", inP.toFixed(3));
    const isScrolled = top > 24;
    if (isScrolled !== scrolled) scrolled = isScrolled;
  }

  function handleScroll() {
    updateScrollProgress(scrollEl?.scrollTop ?? 0);
  }

  const hasSubfolders = $derived(
    view.kind === "folder" && folders.some((f) => f.parent_id === view.id),
  );
  let groupMode = $state<"folder" | "date">("folder");
  const effectiveGroupMode = $derived(hasSubfolders && !trash ? groupMode : "date");

  const folderIds = $derived(new Set(folders.map((f) => f.id)));
  const topFolders = $derived(
    folders.filter((f) => !f.parent_id || !folderIds.has(f.parent_id)),
  );
  const currentFolder = $derived(
    view.kind === "folder" ? folders.find((f) => f.id === view.id) ?? null : null,
  );
  const CurrentFolderIcon = $derived(currentFolder ? getFolderIcon(currentFolder.icon) : null);

  // Reset to folder grouping automatically whenever switching to a parent folder with subfolders
  let lastFolderId = "";
  $effect(() => {
    const cur = view.kind === "folder" ? view.id : "";
    if (cur !== lastFolderId) {
      lastFolderId = cur;
      groupMode = "folder";
      if (scrollEl) scrollEl.scrollTop = 0;
      narrowRootEl?.style.setProperty("--list-title-out", "0");
      narrowRootEl?.style.setProperty("--list-title-in", "0");
      scrolled = false;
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

  function noteFolder(folderId: string): Folder | null {
    if (!folderId) return null;
    return folders.find((f) => f.id === folderId) ?? null;
  }
</script>

{#if narrow}
  <section
    bind:this={narrowRootEl}
    class="relative flex h-full w-full flex-col overflow-hidden"
    style="background: var(--bg-list);"
  >
    <!-- Sticky Top Bar: ONLY Search & Settings circles -->
    <div
      class="absolute inset-x-0 top-0 z-20 px-4 pb-2 transition-[background-color,opacity] duration-200"
      class:np-sticky-blur={scrolled || searchOpen}
      style="padding-top: calc(var(--safe-top) + 6px); background: {scrolled || searchOpen ? 'var(--np-blur-grad)' : 'transparent'};"
    >
      <div class="flex h-11 items-center justify-between gap-2">
        <div class="flex min-w-0 items-center gap-2">
          {#if vault && trash}
            <button
              type="button"
              class="np-circle-btn"
              aria-label={t("list.backToVault")}
              title={t("list.backToVault")}
              onclick={vault.ontrash}
            >
              <ChevronLeft size={19} />
            </button>
          {:else if trash && !vault}
            <button
              type="button"
              class="np-circle-btn"
              aria-label={t("common.back")}
              title={t("common.back")}
              onclick={() => onselectFolder?.(null)}
            >
              <ChevronLeft size={19} />
            </button>
          {/if}
          <h2
            class="np-list-sticky-title truncate text-lg font-bold tracking-tight {scrolled || searchOpen
              ? ''
              : 'pointer-events-none'}"
            class:force-visible={searchOpen}
          >
            {title}
          </h2>
        </div>

        <div class="flex shrink-0 items-center gap-2">
          <button
            type="button"
            class="np-circle-btn"
            class:search-active={searchOpen}
            aria-label={t("common.search")}
            aria-expanded={searchOpen}
            onclick={toggleSearch}
          >
            {#if searchOpen}
              <X size={17} />
            {:else}
              <Search size={18} />
            {/if}
          </button>
          <button
            type="button"
            class="np-circle-btn relative"
            aria-label={t("sidebar.settings")}
            title={t("sidebar.settings")}
            onclick={() => onopenSettings?.()}
          >
            <Settings size={18} />
            {#if hasUpdate}
              <span class="update-dot" aria-hidden="true"></span>
            {/if}
          </button>
        </div>
      </div>

      {#if searchOpen}
        <div class="np-pop-anim mt-2">
          <div
            class="flex h-10 items-center gap-2 rounded-full px-3.5"
            style="background: var(--bg-card); box-shadow: var(--np-btn-shadow);"
          >
            <Search size={15} class="shrink-0" style="color: var(--fg-dim)" />
            <input
              bind:this={searchInputEl}
              type="text"
              class="search-input flex-1 bg-transparent text-sm outline-none"
              style="color: var(--fg)"
              placeholder={t("common.search")}
              aria-label={t("common.search")}
              bind:value={query}
            />
            {#if query}
              <button
                type="button"
                class="inline-flex h-6 w-6 items-center justify-center rounded-full opacity-70 hover:opacity-100"
                aria-label={t("common.clear")}
                onclick={() => (query = "")}
              >
                <X size={13} />
              </button>
            {/if}
          </div>
        </div>
      {/if}
    </div>

    <!-- Scrollable content area -->
    <div
      bind:this={scrollEl}
      class="no-scrollbar flex-1 overflow-y-auto px-4"
      style="padding-top: calc(var(--safe-top) + {searchOpen ? '106px' : '58px'}); padding-bottom: calc(6.5rem + var(--safe-bottom));"
      onscroll={handleScroll}
    >
      <!-- Large collapsing header -->
      <div class="mb-4 px-0.5">
        <h1
          bind:this={largeTitleEl}
          class="np-list-large-title flex items-center gap-2.5 text-[32px] leading-tight font-bold tracking-tight"
        >
          {#if currentFolder && CurrentFolderIcon}
            <CurrentFolderIcon size={26} style="color: {getFolderColor(currentFolder.color)}" class="shrink-0" />
          {/if}
          <span class="truncate">{title}</span>
        </h1>
      </div>

      <!-- Vault horizontal pill bar (matches Notes & Tasks) -->
      {#if vault}
        <div class="no-scrollbar -mx-4 mb-5 flex items-center gap-2 overflow-x-auto px-4 pb-1">
          <button
            type="button"
            class="flex h-9 w-9 shrink-0 items-center justify-center rounded-full transition-transform active:scale-95"
            style="background: var(--bg-card); box-shadow: var(--np-btn-shadow); color: var(--fg);"
            aria-label={t("list.vaultSettings")}
            title={t("list.vaultSettings")}
            onclick={vault.onsettings}
          >
            <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M12 2.5 4.5 5.6v5.9c0 4.9 3.2 9 7.5 10.4 4.3-1.4 7.5-5.5 7.5-10.4V5.6L12 2.5Z" stroke-width="1.8" />
              <circle cx="12" cy="11.8" r="2.2" stroke-width="1.65" />
              <path d="M12 7.8v1.7M12 14.1v1.7M15.46 9.8l-1.47.85M8.54 13.8l1.47-.85M15.46 13.8l-1.47-.85M8.54 9.8l1.47.85" stroke-width="1.65" />
            </svg>
          </button>

          <button
            type="button"
            class="folder-pill"
            class:active={!trash}
            onclick={() => {
              if (trash) vault.ontrash();
            }}
          >
            <span>{t("nav.allTags")}</span>
          </button>

          <button
            type="button"
            class="folder-pill"
            class:active={trash}
            onclick={() => {
              if (!trash) vault.ontrash();
            }}
          >
            <Trash2 size={13} />
            <span>{t("sidebar.trash")}</span>
          </button>

          <button
            type="button"
            class="ml-auto inline-flex h-9 shrink-0 items-center gap-1.5 rounded-full px-3.5 text-[13px] font-semibold transition-transform active:scale-[0.97]"
            style="background: var(--accent-soft); color: var(--accent-strong);"
            onclick={vault.onlock}
          >
            <Lock size={13} strokeWidth={2.2} />
            <span>{t("vault.lockBtn")}</span>
          </button>
        </div>
      {/if}

      <!-- Horizontal folder pills bar (Notes view only) -->
      {#if !vault && !trash}
        <div class="no-scrollbar -mx-4 mb-5 flex items-center gap-2 overflow-x-auto px-4 pb-1">
          <button
            type="button"
            class="flex h-9 w-9 shrink-0 items-center justify-center rounded-full transition-transform active:scale-95"
            style="background: var(--bg-card); box-shadow: var(--np-btn-shadow); color: var(--fg);"
            aria-label={t("nav.folders")}
            title={t("nav.folders")}
            onclick={() => (onopenDrawer ? onopenDrawer() : onback())}
          >
            <FolderIcon size={17} strokeWidth={1.9} />
          </button>

          <button
            type="button"
            class="folder-pill"
            class:active={view.kind === "all" && !activeTag}
            onclick={() => onselectFolder?.(null)}
          >
            <span>{t("nav.allTags")}</span>
          </button>

          {#each topFolders as f (f.id)}
            {@const Icon = getFolderIcon(f.icon)}
            {@const fColor = getFolderColor(f.color)}
            {@const isActive = view.kind === "folder" && view.id === f.id}
            <button
              type="button"
              class="folder-pill"
              class:active={isActive}
              onclick={() => onselectFolder?.(f.id)}
            >
              <Icon size={14} style="color: {isActive ? 'var(--sel-fg)' : fColor}" class="shrink-0" />
              <span class="max-w-[140px] truncate">{f.name}</span>
            </button>
          {/each}
        </div>
      {/if}

      <!-- Active tag filter & subfolder grouping toggle -->
      {#if activeTag || (hasSubfolders && !trash)}
        <div class="mb-4 flex flex-wrap items-center justify-between gap-2 px-0.5">
          {#if activeTag}
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-xs font-medium"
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
              style="border-color: var(--border); background: var(--bg-card)"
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

      {#if trash}
        <div class="mb-3 flex flex-wrap items-center justify-between gap-2 px-1">
          {#if !vault}
            <p class="min-w-0 flex-1 text-xs" style="color: var(--fg-dim)">{t("list.trashNotice")}</p>
          {:else}
            <span></span>
          {/if}
          {#if notes.length > 0 && onemptyTrash}
            <button
              type="button"
              class="empty-trash-pill"
              onclick={() => void onemptyTrash()}
            >
              <Trash2 size={13} />
              <span>{t("list.emptyTrashBtn")}</span>
            </button>
          {/if}
        </div>
      {/if}

      <!-- Grouped rounded cards -->
      <div class="space-y-5">
        {#each groups as g (g.key)}
          {@const isPinned = g.key === "pinned"}
          <div>
            {#if g.label}
              {#if isPinned}
                <button
                  type="button"
                  class="mb-2 flex w-full items-center justify-between px-1 text-left"
                  aria-expanded={pinnedExpanded}
                  onclick={() => (pinnedExpanded = !pinnedExpanded)}
                >
                  <span
                    class="inline-flex items-center gap-1.5 text-xs font-semibold tracking-wider uppercase"
                    style="color: var(--fg-dim)"
                  >
                    <Pin size={12} style="color: var(--accent-strong)" />
                    <span>{g.label}</span>
                    <span class="tabular-nums opacity-75">({g.items.length})</span>
                  </span>
                  <ChevronDown
                    size={15}
                    style="color: var(--fg-dim)"
                    class="transition-transform duration-150 {pinnedExpanded ? '' : '-rotate-90'}"
                  />
                </button>
              {:else}
                <div
                  class="mb-2 px-1 text-xs font-semibold tracking-wider uppercase"
                  style="color: var(--fg-dim)"
                >
                  {g.label}
                </div>
              {/if}
            {/if}

            <div
              class="accordion-card overflow-hidden rounded-[20px]"
              class:open={!isPinned || pinnedExpanded}
              style="background: var(--bg-card); box-shadow: 0 1px 3px rgba(15, 45, 45, 0.05);"
              inert={isPinned && !pinnedExpanded}
            >
              <div class="accordion-inner">
                <ul>
                  {#each g.items as n (n.id)}
                    {@const tUrl = thumbUrl(n)}
                    {@const nf = !vault && view.kind !== "folder" ? noteFolder(n.folder_id) : null}
                    {@const NfIcon = nf ? getFolderIcon(nf.icon) : null}
                    <li
                      class="m-note-li"
                      use:swipeRow={{
                        enabled: narrow && (trash ? Boolean(onrestore || onpurge) : Boolean(onpin || ondelete)),
                        dismissRight: trash && Boolean(onrestore),
                        dismissLeft: !trash && Boolean(ondelete),
                        onSwipeRight: trash
                          ? onrestore
                            ? () => onrestore(n.id)
                            : undefined
                          : onpin
                            ? () => void onpin(n.id, !n.pinned)
                            : undefined,
                        onSwipeLeft: trash
                          ? onpurge
                            ? () => void onpurge(n.id)
                            : undefined
                          : ondelete
                            ? () => ondelete(n.id)
                            : undefined,
                      }}
                    >
                      {#if trash ? onrestore : onpin}
                        <div
                          class="swipe-bg swipe-bg-left {trash ? 'tone-ok' : 'tone-accent'}"
                          aria-hidden="true"
                        >
                          <span class="swipe-bg-icon">
                            {#if trash}
                              <RotateCcw size={18} />
                            {:else if n.pinned}
                              <PinOff size={18} />
                            {:else}
                              <Pin size={18} />
                            {/if}
                          </span>
                          <span class="swipe-bg-label">
                            {trash
                              ? t("list.swipeRestore")
                              : n.pinned
                                ? t("list.swipeUnpin")
                                : t("list.swipePin")}
                          </span>
                        </div>
                      {/if}
                      {#if trash ? onpurge : ondelete}
                        <div class="swipe-bg swipe-bg-right tone-danger" aria-hidden="true">
                          <span class="swipe-bg-label">
                            {trash ? t("list.swipePurge") : t("list.swipeTrash")}
                          </span>
                          <span class="swipe-bg-icon">
                            <Trash2 size={18} />
                          </span>
                        </div>
                      {/if}
                      <button
                        type="button"
                        class="m-note-row"
                        data-swipe-fg
                        aria-current={selected === n.id ? "true" : undefined}
                        onclick={() => onopen(n.id)}
                      >
                        <div class="flex items-start gap-3">
                          <div class="min-w-0 flex-1">
                            <div class="np-editor-body flex items-center gap-1.5">
                              {#if n.pinned}
                                <Pin size={12} class="shrink-0" style="color: var(--accent-strong)" />
                              {/if}
                              <span class="truncate text-[15px] font-semibold">
                                {n.title || t("common.untitled")}
                              </span>
                            </div>
                            <div
                              class="np-editor-body mt-0.5 line-clamp-2 whitespace-pre-line text-[13px] leading-snug"
                              style="color: var(--fg-dim)"
                            >{n.snippet || t("list.noText")}</div>
                            {#if n.pdf_match}
                              <div
                                class="mt-1.5 flex items-start gap-1 rounded-lg px-2 py-1 text-[11px] leading-snug"
                                style="background: var(--accent-soft); color: var(--fg)"
                              >
                                <FileText size={11} class="mt-0.5 shrink-0" style="color: var(--accent-strong)" />
                                <div class="min-w-0 flex-1">
                                  <span class="font-medium">{n.pdf_match.name}:</span>
                                  <span class="line-clamp-2 opacity-85">{n.pdf_match.excerpt}</span>
                                </div>
                              </div>
                            {/if}
                            <div
                              class="mt-2 flex flex-wrap items-center gap-1.5 text-[11.5px]"
                              style="color: var(--fg-dim)"
                            >
                              <span class="shrink-0 tabular-nums">{formatDate(n.updated_at)}</span>
                              {#if nf && NfIcon}
                                <span class="inline-flex items-center gap-1">
                                  <NfIcon size={11} style="color: {getFolderColor(nf.color)}" />
                                  <span class="max-w-[110px] truncate">{nf.name}</span>
                                </span>
                              {/if}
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
                                <span class="text-[10.5px]">+{n.tags.length - 3}</span>
                              {/if}
                            </div>
                          </div>
                          {#if tUrl}
                            <img
                              src={tUrl}
                              alt=""
                              class="h-[56px] w-[56px] shrink-0 rounded-xl border object-cover"
                              style="border-color: var(--border)"
                            />
                          {/if}
                        </div>
                      </button>
                    </li>
                  {/each}
                </ul>
              </div>
            </div>
          </div>
        {:else}
          <div class="px-4 py-12 text-center text-sm" style="color: var(--fg-dim)">
            {query ? t("list.nothingFound") : trash ? t("list.trashEmpty") : t("list.noNotes")}
          </div>
        {/each}
      </div>
    </div>
  </section>
{:else}
  <section
    class="safe-top relative flex h-full flex-col border-r {showDrawerToggle ? 'w-72 shrink-0' : 'w-80 shrink-0'}"
    style="background: var(--bg-list); border-color: var(--border)"
  >
    <header class="flex h-12 shrink-0 items-center gap-2 border-b px-3" style="border-color: var(--border)">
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
      {#if currentFolder && CurrentFolderIcon}
        <CurrentFolderIcon size={16} style="color: {getFolderColor(currentFolder.color)}" class="shrink-0" />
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

    {#if trash}
      <div class="flex flex-wrap items-center justify-between gap-2 px-4 pb-2">
        {#if !vault}
          <p class="min-w-0 flex-1 text-xs" style="color: var(--fg-dim)">{t("list.trashNotice")}</p>
        {:else}
          <span class="text-xs font-medium" style="color: var(--fg-dim)">{t("list.vaultTrash")}</span>
        {/if}
        {#if notes.length > 0 && onemptyTrash}
          <button
            type="button"
            class="empty-trash-btn"
            onclick={() => void onemptyTrash()}
          >
            <Trash2 size={12} />
            <span>{t("list.emptyTrashBtn")}</span>
          </button>
        {/if}
      </div>
    {/if}

    <div
      class="flex-1 overflow-y-auto"
      style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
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
  </section>
{/if}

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
    top: 7px;
    right: 7px;
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: var(--accent);
  }
  .search-active {
    color: var(--accent-strong);
  }
  .folder-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 36px;
    padding: 0 14px;
    border-radius: 9999px;
    background: var(--bg-card);
    color: var(--fg);
    font-size: 13px;
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    box-shadow: 0 1px 3px rgba(15, 45, 45, 0.06);
    transition: background 140ms var(--ease-out), color 140ms var(--ease-out), transform 140ms var(--ease-out);
  }
  .folder-pill:active {
    transform: scale(0.97);
  }
  .folder-pill.active {
    background: var(--bg-sel);
    color: var(--sel-fg);
    font-weight: 600;
  }
  .accordion-card {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    visibility: hidden;
    transition:
      grid-template-rows 220ms var(--ease-out),
      opacity 180ms var(--ease-out),
      visibility 0ms linear 220ms;
  }
  .accordion-card.open {
    grid-template-rows: 1fr;
    opacity: 1;
    visibility: visible;
    transition:
      grid-template-rows 220ms var(--ease-out),
      opacity 180ms var(--ease-out),
      visibility 0ms linear 0ms;
  }
  .accordion-inner {
    overflow: hidden;
    min-height: 0;
  }
  .m-note-li {
    position: relative;
    overflow: hidden;
  }
  .m-note-li:not(:last-child)::after {
    content: "";
    position: absolute;
    left: 16px;
    right: 16px;
    bottom: 0;
    height: 1px;
    background: var(--border);
    pointer-events: none;
    z-index: 2;
  }
  .m-note-row {
    position: relative;
    z-index: 1;
    display: block;
    width: 100%;
    padding: 13px 16px;
    text-align: left;
    background: var(--bg-card);
    touch-action: pan-y;
    transition: background 0.14s ease;
  }
  .m-note-row:active {
    background: var(--bg-hover);
  }
  .swipe-bg {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 18px;
    font-size: 12px;
    font-weight: 600;
    opacity: 0;
    pointer-events: none;
    transition: opacity 160ms ease-out;
  }
  .swipe-bg-left {
    justify-content: flex-start;
  }
  .swipe-bg-right {
    justify-content: flex-end;
  }
  .swipe-bg.tone-accent {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .swipe-bg.tone-ok {
    background: var(--ok);
    color: #ffffff;
  }
  .swipe-bg.tone-danger {
    background: var(--danger-solid);
    color: var(--danger-fg);
  }
  .swipe-bg-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: transform 140ms var(--ease-out);
  }
  .m-note-li:global([data-swipe="right"]) .swipe-bg-left,
  .m-note-li:global([data-swipe="left"]) .swipe-bg-right {
    opacity: var(--swipe-p, 0);
    transition: none;
  }
  .m-note-li:global([data-swipe="right"]) .swipe-bg-left .swipe-bg-icon,
  .m-note-li:global([data-swipe="left"]) .swipe-bg-right .swipe-bg-icon {
    transform: scale(calc(0.8 + 0.2 * var(--swipe-p, 0)));
    transition: none;
  }
  .m-note-li:global([data-swipe-ready="true"]) .swipe-bg-left .swipe-bg-icon,
  .m-note-li:global([data-swipe-ready="true"]) .swipe-bg-right .swipe-bg-icon {
    transform: scale(1.16);
    transition: transform 150ms var(--ease-out);
  }
  @media (prefers-reduced-motion: reduce) {
    .accordion-card {
      transition: none;
    }
    .swipe-bg-icon,
    .m-note-li:global([data-swipe="right"]) .swipe-bg-left .swipe-bg-icon,
    .m-note-li:global([data-swipe="left"]) .swipe-bg-right .swipe-bg-icon,
    .m-note-li:global([data-swipe-ready="true"]) .swipe-bg-left .swipe-bg-icon,
    .m-note-li:global([data-swipe-ready="true"]) .swipe-bg-right .swipe-bg-icon {
      transform: none;
      transition: none;
    }
  }
  .empty-trash-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 30px;
    padding: 0 12px;
    border-radius: 9999px;
    background: var(--danger-soft);
    color: var(--danger-soft-fg);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    transition: transform 140ms var(--ease-out), filter 120ms var(--ease-out);
  }
  .empty-trash-pill:active {
    transform: scale(0.97);
  }
  .empty-trash-btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px 9px;
    border-radius: 8px;
    background: var(--danger-soft);
    color: var(--danger-soft-fg);
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    transition: filter 0.12s ease;
  }
  .empty-trash-btn:hover {
    filter: brightness(0.96);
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
</style>
