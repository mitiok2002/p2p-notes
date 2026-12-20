<script lang="ts">
  import {
    Calendar,
    CalendarClock,
    Check,
    ChevronDown,
    ChevronRight,
    ExternalLink,
    FileText,
    Inbox,
    Menu,
    Pencil,
    Plus,
    Search,
    Settings,
    Trash2,
    X,
  } from "@lucide/svelte";
  import {
    api,
    type NoteChecklist,
    type QuickTask,
  } from "../lib/api";
  import { formatDueDate, t, todayIso } from "../lib/i18n";
  import DueDatePopover from "./DueDatePopover.svelte";
  import ModalDialog from "./ModalDialog.svelte";

  let {
    narrow,
    showDrawerToggle = false,
    pane = "list",
    tick = 0,
    hasUpdate = false,
    addTrigger = 0,
    onbackToSidebar,
    onopenDetail,
    onbackToList,
    onopenNote,
    onopenSettings,
    onerror,
    oncountsChanged,
  }: {
    narrow: boolean;
    showDrawerToggle?: boolean;
    pane?: "list" | "editor";
    tick?: number;
    hasUpdate?: boolean;
    addTrigger?: number;
    onbackToSidebar?: () => void;
    onopenDetail?: () => void;
    onbackToList?: () => void;
    onopenNote: (noteId: string, folderId: string) => void;
    onopenSettings?: () => void;
    onerror: (e: unknown) => void;
    oncountsChanged?: (openCount: number) => void;
  } = $props();

  type Section =
    | { kind: "today" }
    | { kind: "upcoming" }
    | { kind: "inbox" }
    | { kind: "note"; noteId: string };

  let quickTasks = $state<QuickTask[]>([]);
  let noteChecklists = $state<NoteChecklist[]>([]);
  let section = $state<Section>({ kind: "today" });
  let loading = $state(true);

  // Quick-add state
  let addText = $state("");
  let addDue = $state<string | null>(todayIso());
  let addingBusy = $state(false);

  // New note-list inline creator
  let creatingList = $state(false);
  let newListTitle = $state("");

  // Inline edit for quick task text
  let editingId = $state<string | null>(null);
  let editText = $state("");

  // Completed drawer
  let completedOpen = $state(false);
  let clearConfirm = $state<{ message: string; action: () => Promise<void> } | null>(null);

  // Mobile collapsing header & local search state
  let scrollEl = $state<HTMLDivElement | null>(null);
  let scrolled = $state(false);
  let searchOpen = $state(false);
  let searchQuery = $state("");
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let addInputEl = $state<HTMLInputElement | null>(null);
  let lastAddTrigger = 0;

  $effect(() => {
    if (addTrigger > 0 && addTrigger !== lastAddTrigger) {
      lastAddTrigger = addTrigger;
      if (scrollEl) scrollEl.scrollTop = 0;
      queueMicrotask(() => {
        addInputEl?.scrollIntoView({ behavior: "smooth", block: "center" });
        addInputEl?.focus();
      });
    }
  });

  function toggleSearch() {
    searchOpen = !searchOpen;
    if (searchOpen) {
      queueMicrotask(() => searchInputEl?.focus());
    } else if (searchQuery) {
      searchQuery = "";
    }
  }

  const today = $derived(todayIso());
  const tomorrow = $derived(todayIso(1));

  type UnifiedTask =
    | {
        kind: "quick";
        key: string;
        id: string;
        text: string;
        due: string | null;
        done: boolean;
        updated_at: number;
      }
    | {
        kind: "note";
        key: string;
        noteId: string;
        noteTitle: string;
        folderId: string;
        itemIdx: number;
        text: string;
        due: string | null;
        done: boolean;
      };

  async function load() {
    try {
      const [qt, nc] = await Promise.all([api.listQuickTasks(), api.listNoteChecklists()]);
      quickTasks = qt;
      noteChecklists = nc;
      const openQuick = qt.filter((x) => !x.done).length;
      const openNote = nc.reduce((acc, l) => acc + l.items.filter((i) => !i.checked).length, 0);
      oncountsChanged?.(openQuick + openNote);
    } catch (e) {
      onerror(e);
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    tick;
    load();
  });

  function selectSection(next: Section) {
    section = next;
    completedOpen = false;
    if (next.kind === "today") addDue = today;
    else if (next.kind === "upcoming") addDue = tomorrow;
    else addDue = null;
  }

  // All unified items across quick tasks + note checklists
  const allUnified = $derived.by<UnifiedTask[]>(() => {
    const out: UnifiedTask[] = [];
    for (const q of quickTasks) {
      out.push({
        kind: "quick",
        key: `q:${q.id}`,
        id: q.id,
        text: q.text,
        due: q.due,
        done: q.done,
        updated_at: q.updated_at,
      });
    }
    for (const nl of noteChecklists) {
      for (const it of nl.items) {
        out.push({
          kind: "note",
          key: `n:${nl.note_id}:${it.item_idx}`,
          noteId: nl.note_id,
          noteTitle: nl.note_title || t("common.untitled"),
          folderId: nl.folder_id,
          itemIdx: it.item_idx,
          text: it.text,
          due: it.due,
          done: it.checked,
        });
      }
    }
    return out;
  });

  // Counts for middle column
  const overdueCount = $derived(
    allUnified.filter((x) => !x.done && x.due !== null && x.due < today).length,
  );
  const todayCount = $derived(
    allUnified.filter((x) => !x.done && x.due !== null && x.due <= today).length,
  );
  const upcomingCount = $derived(
    allUnified.filter((x) => !x.done && x.due !== null && x.due > today).length,
  );
  const inboxCount = $derived(quickTasks.filter((x) => !x.done).length);

  // Sorted note checklists: active (> 0 open) first, then dimmed (0 open) at bottom
  const sortedChecklists = $derived.by(() => {
    return [...noteChecklists]
      .map((nl) => ({
        ...nl,
        openCount: nl.items.filter((i) => !i.checked).length,
      }))
      .sort((a, b) => {
        const aOpen = a.openCount > 0 ? 1 : 0;
        const bOpen = b.openCount > 0 ? 1 : 0;
        if (aOpen !== bOpen) return bOpen - aOpen;
        return b.updated_at - a.updated_at;
      });
  });

  const selectedChecklist = $derived(
    section.kind === "note"
      ? noteChecklists.find((n) => n.note_id === (section as { kind: "note"; noteId: string }).noteId) ?? null
      : null,
  );

  const totalOpenCount = $derived(allUnified.filter((x) => !x.done).length);
  const normSearch = $derived(searchQuery.trim().toLowerCase());
  const filteredUnified = $derived(
    narrow && normSearch
      ? allUnified.filter(
          (x) =>
            x.text.toLowerCase().includes(normSearch) ||
            (x.kind === "note" && x.noteTitle.toLowerCase().includes(normSearch)),
        )
      : allUnified,
  );

  // Active & Completed rows for current section
  type TaskGroup = { key: string; label: string; tone?: "danger" | "accent"; items: UnifiedTask[] };

  const sectionData = $derived.by<{ groups: TaskGroup[]; completed: UnifiedTask[]; emptyText: string }>(() => {
    if (section.kind === "today") {
      const relevant = filteredUnified.filter((x) => x.due !== null && x.due <= today);
      const overdue = relevant.filter((x) => !x.done && x.due! < today);
      const dueToday = relevant.filter((x) => !x.done && x.due! === today);
      const completed = relevant.filter((x) => x.done);
      const groups: TaskGroup[] = [];
      if (overdue.length) groups.push({ key: "overdue", label: t("tasks.overdue"), tone: "danger", items: overdue });
      if (dueToday.length) groups.push({ key: "today", label: t("tasks.today"), tone: "accent", items: dueToday });
      return { groups, completed, emptyText: normSearch && narrow ? t("list.nothingFound") : t("tasks.emptyToday") };
    }
    if (section.kind === "upcoming") {
      const relevant = filteredUnified.filter((x) => x.due !== null && x.due > today);
      const tmrw = relevant.filter((x) => !x.done && x.due === tomorrow);
      const later = relevant
        .filter((x) => !x.done && x.due! > tomorrow)
        .sort((a, b) => (a.due ?? "").localeCompare(b.due ?? ""));
      const completed = relevant.filter((x) => x.done);
      const groups: TaskGroup[] = [];
      if (tmrw.length) groups.push({ key: "tomorrow", label: t("tasks.tomorrow"), tone: "accent", items: tmrw });
      if (later.length) groups.push({ key: "later", label: t("tasks.later"), items: later });
      return { groups, completed, emptyText: normSearch && narrow ? t("list.nothingFound") : t("tasks.emptyUpcoming") };
    }
    if (section.kind === "inbox") {
      const relevant = filteredUnified.filter((x) => x.kind === "quick");
      const active = relevant.filter((x) => !x.done);
      const completed = relevant.filter((x) => x.done);
      return {
        groups: active.length ? [{ key: "inbox", label: "", items: active }] : [],
        completed,
        emptyText: normSearch && narrow ? t("list.nothingFound") : t("tasks.emptyInbox"),
      };
    }
    const nl = selectedChecklist;
    if (!nl) return { groups: [], completed: [], emptyText: t("tasks.emptyList") };
    const relevant = filteredUnified.filter((x) => x.kind === "note" && x.noteId === nl.note_id);
    const active = relevant.filter((x) => !x.done);
    const completed = relevant.filter((x) => x.done);
    return {
      groups: active.length ? [{ key: "note", label: "", items: active }] : [],
      completed,
      emptyText: normSearch && narrow ? t("list.nothingFound") : t("tasks.emptyList"),
    };
  });

  const detailTitle = $derived.by(() => {
    if (section.kind === "today") return t("tasks.today");
    if (section.kind === "upcoming") return t("tasks.upcoming");
    if (section.kind === "inbox") return t("tasks.inbox");
    return selectedChecklist?.note_title || t("common.untitled");
  });

  async function submitNewTask() {
    const text = addText.trim();
    if (!text || addingBusy) return;
    addingBusy = true;
    try {
      if (section.kind === "note") {
        await api.addNoteCheckItem(section.noteId, text, addDue);
      } else {
        await api.createQuickTask(text, addDue);
      }
      addText = "";
      await load();
    } catch (e) {
      onerror(e);
    } finally {
      addingBusy = false;
    }
  }

  async function submitNewList() {
    const title = newListTitle.trim();
    creatingList = false;
    newListTitle = "";
    if (!title) return;
    try {
      const noteId = await api.createNoteList(title, "");
      await load();
      selectSection({ kind: "note", noteId });
    } catch (e) {
      onerror(e);
    }
  }

  async function toggleItem(item: UnifiedTask) {
    try {
      if (item.kind === "quick") {
        await api.updateQuickTask(item.id, { done: !item.done });
      } else {
        await api.toggleNoteCheckItem(item.noteId, item.itemIdx);
      }
      await load();
    } catch (e) {
      onerror(e);
    }
  }

  async function setItemDue(item: UnifiedTask, due: string | null) {
    try {
      if (item.kind === "quick") {
        await api.updateQuickTask(item.id, due === null ? { clearDue: true } : { due });
      } else {
        await api.setNoteCheckDue(item.noteId, item.itemIdx, due);
      }
      await load();
    } catch (e) {
      onerror(e);
    }
  }

  async function saveQuickEdit(item: Extract<UnifiedTask, { kind: "quick" }>) {
    const text = editText.trim();
    editingId = null;
    if (!text || text === item.text) return;
    try {
      await api.updateQuickTask(item.id, { text });
      await load();
    } catch (e) {
      onerror(e);
    }
  }

  async function removeQuickTask(id: string) {
    try {
      await api.deleteQuickTask(id);
      await load();
    } catch (e) {
      onerror(e);
    }
  }

  async function handleClearCompleted() {
    const completed = sectionData.completed;
    if (!completed.length) return;

    if (section.kind === "note") {
      const nid = section.noteId;
      const title = selectedChecklist?.note_title || t("common.untitled");
      clearConfirm = {
        message: t("tasks.clearNoteConfirm", { n: completed.length, title }),
        action: async () => {
          await api.clearNoteCompletedItems(nid);
          await load();
        },
      };
      return;
    }

    const scope = section.kind;
    if (!completed.some((x) => x.kind === "quick")) return;
    try {
      await api.clearCompletedQuickTasks(scope, today);
      await load();
    } catch (e) {
      onerror(e);
    }
  }

  const focusEl = (el: HTMLInputElement) => el.focus();
</script>

<div class="flex h-full min-h-0 flex-1 overflow-hidden">
  <!-- Desktop middle column: Sections & Note Checklists -->
  {#if !narrow}
    <aside
      class="safe-top flex h-full w-72 shrink-0 flex-col border-r"
      style="background: var(--bg-list); border-color: var(--border)"
    >
      <header class="flex h-12 shrink-0 items-center gap-2 border-b px-3" style="border-color: var(--border)">
        {#if showDrawerToggle}
          <button
            type="button"
            class="icon-btn"
            aria-label={t("nav.folders")}
            title={t("nav.folders")}
            onclick={() => onbackToSidebar?.()}
          >
            <Menu size={18} />
          </button>
        {/if}
        <h1 class="flex-1 truncate text-base font-semibold">{t("tasks.title")}</h1>
      </header>

      <div class="flex-1 overflow-y-auto px-2 pt-2 text-sm" style="padding-bottom: calc(1.25rem + var(--safe-bottom))">
        <button
          type="button"
          class="sec-item"
          class:active={section.kind === "today"}
          aria-current={section.kind === "today" ? "page" : undefined}
          onclick={() => selectSection({ kind: "today" })}
        >
          <Calendar size={16} style="color: var(--accent-strong)" />
          <span class="flex-1 truncate">{t("tasks.today")}</span>
          {#if overdueCount > 0}
            <span
              class="overdue-dot"
              title={`${t("tasks.overdue")}: ${overdueCount}`}
              aria-label={`${t("tasks.overdue")}: ${overdueCount}`}
            ></span>
          {/if}
          {#if todayCount > 0}
            <span class="pill-count tabular-nums">{todayCount}</span>
          {/if}
        </button>

        <button
          type="button"
          class="sec-item"
          class:active={section.kind === "upcoming"}
          aria-current={section.kind === "upcoming" ? "page" : undefined}
          onclick={() => selectSection({ kind: "upcoming" })}
        >
          <CalendarClock size={16} style="color: var(--accent-strong)" />
          <span class="flex-1 truncate">{t("tasks.upcoming")}</span>
          {#if upcomingCount > 0}
            <span class="pill-count tabular-nums">{upcomingCount}</span>
          {/if}
        </button>

        <button
          type="button"
          class="sec-item"
          class:active={section.kind === "inbox"}
          aria-current={section.kind === "inbox" ? "page" : undefined}
          onclick={() => selectSection({ kind: "inbox" })}
        >
          <Inbox size={16} style="color: var(--accent-strong)" />
          <span class="flex-1 truncate">{t("tasks.inbox")}</span>
          {#if inboxCount > 0}
            <span class="pill-count tabular-nums">{inboxCount}</span>
          {/if}
        </button>

        <!-- Note Checklists -->
        <div class="mt-4 flex items-center justify-between px-2 pb-1">
          <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
            {t("tasks.noteLists")}
          </span>
          <button
            type="button"
            class="text-xs font-medium hover:underline"
            style="color: var(--accent-strong)"
            onclick={() => (creatingList = true)}
          >
            {t("tasks.newList")}
          </button>
        </div>

        {#if creatingList}
          <input
            class="mb-1.5 w-full rounded-lg border px-2.5 py-1.5 text-sm outline-none"
            style="border-color: var(--accent); background: var(--bg)"
            placeholder={t("tasks.newListPh")}
            aria-label={t("tasks.newListPh")}
            bind:value={newListTitle}
            use:focusEl
            onblur={submitNewList}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                submitNewList();
              }
              if (e.key === "Escape") {
                creatingList = false;
                newListTitle = "";
              }
            }}
          />
        {/if}

        <div class="flex flex-col gap-0.5">
          {#each sortedChecklists as nl (nl.note_id)}
            {@const total = nl.items.length}
            {@const done = total - nl.openCount}
            {@const pct = total ? Math.round((done / total) * 100) : 0}
            {@const isDim = nl.openCount === 0}
            {@const isNoteActive = section.kind === "note" && section.noteId === nl.note_id}
            <button
              type="button"
              class="sec-item list-item"
              class:dimmed={isDim}
              class:active={isNoteActive}
              aria-current={isNoteActive ? "page" : undefined}
              title={nl.note_title || t("common.untitled")}
              onclick={() => selectSection({ kind: "note", noteId: nl.note_id })}
            >
              <div class="flex w-full items-center gap-2">
                <FileText size={15} class="shrink-0" style="color: var(--fg-dim)" />
                <span class="min-w-0 flex-1 truncate">{nl.note_title || t("common.untitled")}</span>
                <span class="pill-count tabular-nums">{nl.openCount}</span>
              </div>
              <div class="flex w-full items-center gap-2 pl-6">
                <div class="h-1 flex-1 overflow-hidden rounded-full" style="background: var(--border)">
                  <div
                    class="h-full rounded-full transition-all"
                    style="width: {pct}%; background: var(--accent-strong)"
                  ></div>
                </div>
                <span class="text-[10.5px] tabular-nums" style="color: var(--fg-dim)">{done}/{total}</span>
              </div>
            </button>
          {/each}
        </div>

        <p class="mt-4 px-2 text-[11px]" style="color: var(--fg-dim)">{t("tasks.vaultHint")}</p>
      </div>
    </aside>
  {/if}

  <!-- Task list & Quick-Add (unified screen on narrow, right column on desktop) -->
  <main
    class="relative flex min-w-0 flex-1 flex-col {narrow ? '' : 'safe-top'}"
    style="background: {narrow ? 'var(--bg-list)' : 'var(--bg)'}"
  >
    {#if narrow}
      <!-- Sticky Top Bar: ONLY Search & Settings circles -->
      <div
        class="absolute inset-x-0 top-0 z-20 px-4 pb-2 transition-all duration-200"
        class:np-sticky-blur={scrolled || searchOpen}
        style="padding-top: calc(var(--safe-top) + 6px); background: {scrolled || searchOpen ? 'var(--np-blur-grad)' : 'transparent'};"
      >
        <div class="flex h-11 items-center justify-between gap-2">
          <h2
            class="truncate text-lg font-bold tracking-tight transition-all duration-200 {scrolled || searchOpen
              ? 'translate-y-0 opacity-100'
              : 'pointer-events-none translate-y-1 opacity-0'}"
          >
            {t("tasks.title")}
          </h2>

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
            {#if onopenSettings}
              <button
                type="button"
                class="np-circle-btn relative"
                aria-label={t("sidebar.settings")}
                title={t("sidebar.settings")}
                onclick={onopenSettings}
              >
                <Settings size={18} />
                {#if hasUpdate}
                  <span class="update-dot m-dot" aria-hidden="true"></span>
                {/if}
              </button>
            {/if}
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
                class="flex-1 bg-transparent text-sm outline-none"
                style="color: var(--fg)"
                placeholder={t("common.search")}
                aria-label={t("common.search")}
                bind:value={searchQuery}
              />
              {#if searchQuery}
                <button
                  type="button"
                  class="inline-flex h-6 w-6 items-center justify-center rounded-full opacity-70 hover:opacity-100"
                  aria-label={t("common.clear")}
                  onclick={() => (searchQuery = "")}
                >
                  <X size={13} />
                </button>
              {/if}
            </div>
          </div>
        {/if}
      </div>
    {:else}
      <header class="flex h-12 shrink-0 items-center gap-2 border-b px-4" style="border-color: var(--border)">
        <h2 class="min-w-0 flex-1 truncate text-base font-semibold">{detailTitle}</h2>
        {#if section.kind === "note" && selectedChecklist}
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-medium hover:opacity-90"
            style="border-color: var(--border); background: var(--bg-list)"
            onclick={() => onopenNote(selectedChecklist.note_id, selectedChecklist.folder_id)}
          >
            <ExternalLink size={13} />
            <span>{t("tasks.openNote")}</span>
          </button>
        {/if}
      </header>
    {/if}

    <div
      bind:this={scrollEl}
      class="min-h-0 flex-1 overflow-y-auto {narrow ? 'no-scrollbar' : ''}"
      onscroll={() => {
        if (narrow) scrolled = (scrollEl?.scrollTop ?? 0) > 36;
      }}
    >
      <div
        class="mx-auto flex max-w-2xl flex-col gap-4 {narrow ? 'px-4' : 'px-3 pt-4 sm:px-5'}"
        style={narrow
          ? `padding-top: calc(var(--safe-top) + ${searchOpen ? "106px" : "58px"}); padding-bottom: calc(6.5rem + var(--safe-bottom));`
          : "padding-bottom: calc(1.25rem + var(--safe-bottom))"}
      >
        {#if narrow}
          <!-- Large collapsing header -->
          <div class="px-0.5">
            <h1 class="text-[32px] leading-tight font-bold tracking-tight">{t("tasks.title")}</h1>
          </div>

          <!-- Horizontal filter pills styled like Notes folder pills -->
          <div
            class="no-scrollbar -mx-4 flex items-center gap-2 overflow-x-auto px-4 pb-1"
            role="group"
            aria-label={t("tasks.title")}
          >
            <button
              type="button"
              class="m-filter-pill"
              class:active={section.kind === "today"}
              class:danger={overdueCount > 0}
              aria-pressed={section.kind === "today"}
              onclick={() => selectSection({ kind: "today" })}
            >
              <Calendar size={14} />
              <span>{t("tasks.today")}</span>
              {#if todayCount > 0}
                <span class="chip-count tabular-nums">{todayCount}</span>
              {/if}
            </button>

            <button
              type="button"
              class="m-filter-pill"
              class:active={section.kind === "upcoming"}
              aria-pressed={section.kind === "upcoming"}
              onclick={() => selectSection({ kind: "upcoming" })}
            >
              <CalendarClock size={14} />
              <span>{t("tasks.upcoming")}</span>
              {#if upcomingCount > 0}
                <span class="chip-count tabular-nums">{upcomingCount}</span>
              {/if}
            </button>

            <button
              type="button"
              class="m-filter-pill"
              class:active={section.kind === "inbox"}
              aria-pressed={section.kind === "inbox"}
              onclick={() => selectSection({ kind: "inbox" })}
            >
              <Inbox size={14} />
              <span>{t("tasks.inbox")}</span>
              {#if inboxCount > 0}
                <span class="chip-count tabular-nums">{inboxCount}</span>
              {/if}
            </button>

            {#each sortedChecklists as nl (nl.note_id)}
              {@const isNoteActive = section.kind === "note" && section.noteId === nl.note_id}
              <button
                type="button"
                class="m-filter-pill"
                class:active={isNoteActive}
                aria-pressed={isNoteActive}
                onclick={() => selectSection({ kind: "note", noteId: nl.note_id })}
              >
                <FileText size={14} />
                <span class="max-w-[140px] truncate">{nl.note_title || t("common.untitled")}</span>
                {#if nl.openCount > 0}
                  <span class="chip-count tabular-nums">{nl.openCount}</span>
                {/if}
              </button>
            {/each}

            <button
              type="button"
              class="m-filter-pill"
              style="color: var(--accent-strong)"
              onclick={() => (creatingList = true)}
            >
              {t("tasks.newList")}
            </button>
          </div>

          {#if section.kind === "note" && selectedChecklist}
            <div class="flex justify-end">
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs font-medium"
                style="background: var(--bg-card); color: var(--sel-fg); box-shadow: 0 1px 2px rgba(15,45,45,0.06);"
                onclick={() => onopenNote(selectedChecklist.note_id, selectedChecklist.folder_id)}
              >
                <ExternalLink size={12} />
                <span>{t("tasks.openNote")}</span>
              </button>
            </div>
          {/if}
        {/if}
        {#if narrow && creatingList}
          <input
            class="w-full rounded-xl border px-3 py-2 text-sm outline-none"
            style="border-color: var(--accent); background: var(--bg-list)"
            placeholder={t("tasks.newListPh")}
            aria-label={t("tasks.newListPh")}
            bind:value={newListTitle}
            use:focusEl
            onblur={submitNewList}
            onkeydown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                submitNewList();
              }
              if (e.key === "Escape") {
                creatingList = false;
                newListTitle = "";
              }
            }}
          />
        {/if}

        <!-- Quick-Add Bar -->
        <form
          class="relative flex flex-wrap items-center gap-2 {narrow ? 'rounded-[18px] p-2.5' : 'rounded-xl border p-2 shadow-xs'}"
          style={narrow
            ? "background: var(--bg-card); box-shadow: 0 1px 3px rgba(15, 45, 45, 0.05);"
            : "border-color: var(--border); background: var(--bg-list)"}
          onsubmit={(e) => {
            e.preventDefault();
            submitNewTask();
          }}
        >
          <Plus size={16} class="ml-1 shrink-0" style="color: var(--accent-strong)" />
          <input
            bind:this={addInputEl}
            class="np-editor-body min-w-[140px] flex-1 bg-transparent text-sm outline-none"
            placeholder={t("tasks.addPlaceholder")}
            aria-label={t("tasks.addPlaceholder")}
            bind:value={addText}
          />

          <div class="due-picker-wrap relative flex items-center gap-1.5">
            <DueDatePopover
              value={addDue}
              onselect={(iso) => (addDue = iso)}
              triggerLabel={addDue ? `${t("tasks.setDue")}: ${formatDueDate(addDue)}` : t("tasks.noDue")}
              triggerTitle={t("tasks.setDue")}
              triggerClass={`due-chip ${addDue !== null ? "set" : ""}`}
              triggerText={addDue ? formatDueDate(addDue) : t("tasks.noDue")}
              showClear={true}
            />

            <button
              type="submit"
              class="rounded-lg px-3 py-1 text-xs font-semibold disabled:opacity-45"
              style="background: var(--accent); color: var(--accent-fg)"
              disabled={!addText.trim() || addingBusy}
            >
              {t("tasks.addBtn")}
            </button>
          </div>
        </form>

        {#if loading}
          <div class="py-6 text-center text-sm" style="color: var(--fg-dim)">{t("common.loading")}</div>
        {:else}
          <!-- Active Task Groups -->
          {#each sectionData.groups as grp (grp.key)}
            <section class="flex flex-col gap-1.5">
              {#if grp.label}
                <h3
                  class="px-1 text-xs font-semibold tracking-wide uppercase"
                  style="color: {grp.tone === 'danger' ? 'var(--danger)' : grp.tone === 'accent' ? 'var(--accent-strong)' : 'var(--fg-dim)'}"
                >
                  {grp.label} ({grp.items.length})
                </h3>
              {/if}
              <ul
                class={narrow ? "m-task-list" : "task-card"}
                style={narrow
                  ? "background: var(--bg-card);"
                  : "border-color: var(--border); background: var(--bg-list)"}
              >
                {#each grp.items as item (item.key)}
                  <li class="task-row" class:m-task-row={narrow}>
                    <button
                      type="button"
                      role="checkbox"
                      aria-checked={item.done}
                      aria-label={t("tasks.toggleTask")}
                      aria-describedby="task-text-{item.key}"
                      class="check-box"
                      class:circle={narrow}
                      class:checked={item.done}
                      onclick={() => toggleItem(item)}
                    >
                      {#if item.done}<Check size={12} strokeWidth={3} />{/if}
                    </button>

                    <div class="flex min-w-0 flex-1 flex-col gap-1.5 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
                      <div class="min-w-0 flex-1">
                        {#if item.kind === "quick" && editingId === item.id}
                          <input
                            class="np-editor-body w-full rounded border px-1.5 py-0.5 text-sm outline-none"
                            style="border-color: var(--accent); background: var(--bg)"
                            aria-label={t("tasks.editTask")}
                            bind:value={editText}
                            use:focusEl
                            onblur={() => saveQuickEdit(item)}
                            onkeydown={(e) => {
                              if (e.key === "Enter") {
                                e.preventDefault();
                                saveQuickEdit(item);
                              }
                              if (e.key === "Escape") editingId = null;
                            }}
                          />
                        {:else}
                          <!-- svelte-ignore a11y_no_static_element_interactions -->
                          <span
                            id="task-text-{item.key}"
                            class="np-editor-body block text-sm leading-snug break-words"
                            ondblclick={() => {
                              if (item.kind === "quick") {
                                editingId = item.id;
                                editText = item.text;
                              }
                            }}
                          >
                            {item.text || t("common.untitled")}
                          </span>
                        {/if}
                      </div>

                      <div class="due-picker-wrap relative flex flex-wrap items-center gap-1.5 sm:shrink-0 sm:flex-nowrap">
                        {#if item.kind === "note" && section.kind !== "note"}
                          <button
                            type="button"
                            class="origin-chip max-w-[180px] sm:max-w-[160px] truncate"
                            title={item.noteTitle}
                            onclick={() => onopenNote(item.noteId, item.folderId)}
                          >
                            {narrow ? `↗ ${item.noteTitle}` : item.noteTitle}
                          </button>
                        {/if}

                        <DueDatePopover
                          value={item.due}
                          onselect={(iso) => setItemDue(item, iso)}
                          triggerLabel={item.due ? `${t("tasks.setDue")}: ${formatDueDate(item.due)}` : t("tasks.setDue")}
                          triggerTitle={t("tasks.setDue")}
                          triggerClass={`due-chip ${item.due !== null ? "set" : ""} ${!item.done && item.due !== null && item.due < today ? "overdue" : ""} ${!item.done && item.due === today ? "today" : ""}`}
                          triggerText={item.due ? formatDueDate(item.due) : t("tasks.setDue")}
                          showClear={item.due !== null}
                        />

                        {#if item.kind === "quick"}
                          {#if editingId !== item.id}
                            <button
                              type="button"
                              class="del-btn"
                              aria-label={`${t("tasks.editTask")}: ${item.text || t("common.untitled")}`}
                              title={t("tasks.editTask")}
                              onclick={() => {
                                editingId = item.id;
                                editText = item.text;
                              }}
                            >
                              <Pencil size={14} />
                            </button>
                          {/if}
                          <button
                            type="button"
                            class="del-btn"
                            aria-label={`${t("common.delete")}: ${item.text || t("common.untitled")}`}
                            title={t("common.delete")}
                            onclick={() => removeQuickTask(item.id)}
                          >
                            <X size={14} />
                          </button>
                        {/if}
                      </div>
                    </div>
                  </li>
                {/each}
              </ul>
            </section>
          {:else}
            {#if sectionData.completed.length === 0}
              <div class="py-10 text-center text-sm" style="color: var(--fg-dim)">{sectionData.emptyText}</div>
            {/if}
          {/each}

          <!-- Collapsible Completed Drawer -->
          {#if sectionData.completed.length > 0}
            <div class="mt-2">
              <div class="flex items-center justify-between px-1 pb-1.5">
                <button
                  type="button"
                  class="inline-flex items-center gap-1.5 text-xs font-semibold"
                  style="color: var(--fg-dim)"
                  aria-expanded={completedOpen}
                  onclick={() => (completedOpen = !completedOpen)}
                >
                  {#if completedOpen}<ChevronDown size={14} />{:else}<ChevronRight size={14} />{/if}
                  <span>{t("tasks.completed", { n: sectionData.completed.length })}</span>
                </button>

                {#if section.kind === "note" || sectionData.completed.some((x) => x.kind === "quick")}
                  <button
                    type="button"
                    class="inline-flex items-center gap-1 text-xs font-medium hover:underline"
                    style="color: var(--danger)"
                    onclick={handleClearCompleted}
                  >
                    <Trash2 size={12} />
                    <span>{t("common.clear")}</span>
                  </button>
                {/if}
              </div>

              {#if completedOpen}
                <ul
                  class="{narrow ? 'm-task-list' : 'task-card'} opacity-75"
                  style={narrow
                    ? "background: var(--bg-card);"
                    : "border-color: var(--border); background: var(--bg-list)"}
                >
                  {#each sectionData.completed as item (item.key)}
                    <li class="task-row" class:m-task-row={narrow}>
                      <button
                        type="button"
                        role="checkbox"
                        aria-checked={item.done}
                        aria-label={t("tasks.toggleTask")}
                        aria-describedby="task-text-{item.key}"
                        class="check-box checked"
                        class:circle={narrow}
                        onclick={() => toggleItem(item)}
                      >
                        <Check size={12} strokeWidth={3} />
                      </button>
                      <div class="flex min-w-0 flex-1 flex-col gap-1.5 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
                        <span
                          id="task-text-{item.key}"
                          class="np-editor-body min-w-0 flex-1 text-sm leading-snug break-words line-through"
                          style="color: var(--fg-dim)"
                        >
                          {item.text || t("common.untitled")}
                        </span>
                        {#if (item.kind === "note" && section.kind !== "note") || item.kind === "quick"}
                          <div class="flex flex-wrap items-center gap-1.5 sm:shrink-0">
                            {#if item.kind === "note" && section.kind !== "note"}
                              <button
                                type="button"
                                class="origin-chip max-w-[180px] sm:max-w-[160px] truncate"
                                title={item.noteTitle}
                                onclick={() => onopenNote(item.noteId, item.folderId)}
                              >
                                {narrow ? `↗ ${item.noteTitle}` : item.noteTitle}
                              </button>
                            {/if}
                            {#if item.kind === "quick"}
                              <button
                                type="button"
                                class="del-btn"
                                aria-label={`${t("common.delete")}: ${item.text || t("common.untitled")}`}
                                title={t("common.delete")}
                                onclick={() => removeQuickTask(item.id)}
                              >
                                <X size={14} />
                              </button>
                            {/if}
                          </div>
                        {/if}
                      </div>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/if}
        {/if}
      </div>
    </div>
  </main>
</div>

<!-- Clear confirmation modal for Note Lists -->
{#if clearConfirm}
  <ModalDialog open={true} onclose={() => (clearConfirm = null)} ariaLabel={clearConfirm.message}>
    <p class="text-sm">{clearConfirm.message}</p>
    <div class="mt-4 flex justify-end gap-2">
      <!-- svelte-ignore a11y_autofocus -->
      <button
        type="button"
        class="rounded-lg border px-3 py-1.5 text-xs"
        style="border-color: var(--border)"
        autofocus
        onclick={() => (clearConfirm = null)}>{t("common.cancel")}</button
      >
      <button
        type="button"
        class="rounded-lg px-3 py-1.5 text-xs font-semibold"
        style="background: var(--danger-solid); color: var(--danger-fg)"
        onclick={async () => {
          const fn = clearConfirm!.action;
          clearConfirm = null;
          try {
            await fn();
          } catch (e) {
            onerror(e);
          }
        }}>{t("common.clear")}</button
      >
    </div>
  </ModalDialog>
{/if}

<style>
  .icon-btn {
    padding: 5px;
    border-radius: 6px;
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .icon-btn:hover {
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
  .update-dot.m-dot {
    top: 7px;
    right: 7px;
  }
  .search-active {
    color: var(--accent-strong);
  }
  .m-filter-pill {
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
    transition: background 0.14s ease, color 0.14s ease, transform 0.1s ease;
  }
  .m-filter-pill:active {
    transform: scale(0.96);
  }
  .m-filter-pill.active {
    background: var(--bg-sel);
    color: var(--sel-fg);
    font-weight: 600;
  }
  .m-filter-pill.danger:not(.active) {
    background: var(--danger-soft);
    color: var(--danger-soft-fg);
  }
  .m-task-list {
    border-radius: 18px;
    overflow: hidden;
    box-shadow: 0 1px 3px rgba(15, 45, 45, 0.05);
  }
  .task-row.m-task-row {
    padding: 12px 15px;
    gap: 12px;
  }
  .check-box.circle {
    width: 22px;
    height: 22px;
    margin-top: 0;
    border-radius: 9999px;
  }
  .chip-count {
    font-size: 0.7rem;
    opacity: 0.85;
  }
  .sec-item {
    display: flex;
    align-items: center;
    gap: 0.55rem;
    width: 100%;
    padding: 0.42rem 0.6rem;
    border-radius: 8px;
    text-align: left;
  }
  .sec-item:hover {
    background: var(--bg-hover);
  }
  .sec-item.active {
    background: var(--bg-sel);
    color: var(--accent-strong);
    font-weight: 500;
  }
  .sec-item.dimmed {
    opacity: 0.52;
  }
  .sec-item.list-item {
    flex-direction: column;
    align-items: stretch;
    gap: 0.3rem;
  }
  .pill-count {
    font-size: 0.72rem;
    color: var(--fg-dim);
  }
  .overdue-dot {
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: var(--danger);
    flex: none;
  }
  .task-card {
    border: 1px solid var(--border);
    border-radius: 12px;
    overflow: visible;
  }
  .task-row {
    display: flex;
    align-items: flex-start;
    gap: 0.6rem;
    padding: 0.55rem 0.75rem;
  }
  .task-row + .task-row {
    border-top: 1px solid var(--border);
  }
  .check-box {
    position: relative;
    width: 18px;
    height: 18px;
    margin-top: 2px;
    border-radius: 5px;
    border: 1.5px solid var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    color: var(--accent-fg);
    background: var(--bg);
  }
  .check-box.checked {
    background: var(--accent);
    border-color: var(--accent);
  }
  .due-picker-wrap :global(.due-chip) {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    padding: 0.16rem 0.48rem;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg-dim);
    font-size: 0.72rem;
    font-weight: 500;
  }
  .due-picker-wrap :global(.due-chip:hover) {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .due-picker-wrap :global(.due-chip.set) {
    color: var(--fg);
  }
  .due-picker-wrap :global(.due-chip.today) {
    border-color: var(--accent);
    background: var(--bg-sel);
    color: var(--sel-fg);
  }
  .due-picker-wrap :global(.due-chip.overdue) {
    border-color: var(--danger);
    background: var(--danger-soft);
    color: var(--danger-soft-fg);
  }
  .origin-chip {
    padding: 0.14rem 0.48rem;
    border-radius: 999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
    font-size: 0.72rem;
  }
  .origin-chip:hover {
    color: var(--accent-strong);
    background: var(--accent-soft);
  }
  .del-btn {
    padding: 3px;
    border-radius: 5px;
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .del-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  @media (pointer: coarse) {
    .check-box::after {
      content: "";
      position: absolute;
      inset: -10px;
    }
    .del-btn {
      min-width: 34px;
      min-height: 34px;
    }
  }
</style>
