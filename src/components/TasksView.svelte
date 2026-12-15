<script lang="ts">
  import { onMount } from "svelte";
  import {
    Calendar,
    CalendarClock,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ExternalLink,
    FileText,
    Inbox,
    Plus,
    Trash2,
    X,
  } from "@lucide/svelte";
  import {
    api,
    type NoteChecklist,
    type QuickTask,
  } from "../lib/api";
  import { formatDueDate, t, todayIso } from "../lib/i18n";
  import MiniCalendar from "./MiniCalendar.svelte";

  let {
    narrow,
    pane = "list",
    tick = 0,
    onbackToSidebar,
    onopenDetail,
    onbackToList,
    onopenNote,
    onerror,
    oncountsChanged,
  }: {
    narrow: boolean;
    pane?: "list" | "editor";
    tick?: number;
    onbackToSidebar: () => void;
    onopenDetail: () => void;
    onbackToList: () => void;
    onopenNote: (noteId: string, folderId: string) => void;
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
  let showAddDueMenu = $state(false);
  let addingBusy = $state(false);

  // New note-list inline creator
  let creatingList = $state(false);
  let newListTitle = $state("");

  // Inline edit for quick task text
  let editingId = $state<string | null>(null);
  let editText = $state("");

  // Due picker popover on individual task row
  let dueMenuKey = $state<string | null>(null);

  // Completed drawer
  let completedOpen = $state(false);
  let clearConfirm = $state<{ message: string; action: () => Promise<void> } | null>(null);

  const today = $derived(todayIso());
  const tomorrow = $derived(todayIso(1));
  const in3Days = $derived(todayIso(3));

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

  onMount(() => {
    load();
  });

  $effect(() => {
    tick;
    load();
  });

  function selectSection(next: Section) {
    section = next;
    dueMenuKey = null;
    completedOpen = false;
    if (next.kind === "today") addDue = today;
    else if (next.kind === "upcoming") addDue = tomorrow;
    else addDue = null;
    if (narrow) onopenDetail();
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

  // Active & Completed rows for current section
  type TaskGroup = { key: string; label: string; tone?: "danger" | "accent"; items: UnifiedTask[] };

  const sectionData = $derived.by<{ groups: TaskGroup[]; completed: UnifiedTask[]; emptyText: string }>(() => {
    if (section.kind === "today") {
      const relevant = allUnified.filter((x) => x.due !== null && x.due <= today);
      const overdue = relevant.filter((x) => !x.done && x.due! < today);
      const dueToday = relevant.filter((x) => !x.done && x.due! === today);
      const completed = relevant.filter((x) => x.done);
      const groups: TaskGroup[] = [];
      if (overdue.length) groups.push({ key: "overdue", label: t("tasks.overdue"), tone: "danger", items: overdue });
      if (dueToday.length) groups.push({ key: "today", label: t("tasks.today"), tone: "accent", items: dueToday });
      return { groups, completed, emptyText: t("tasks.emptyToday") };
    }
    if (section.kind === "upcoming") {
      const relevant = allUnified.filter((x) => x.due !== null && x.due > today);
      const tmrw = relevant.filter((x) => !x.done && x.due === tomorrow);
      const later = relevant
        .filter((x) => !x.done && x.due! > tomorrow)
        .sort((a, b) => (a.due ?? "").localeCompare(b.due ?? ""));
      const completed = relevant.filter((x) => x.done);
      const groups: TaskGroup[] = [];
      if (tmrw.length) groups.push({ key: "tomorrow", label: t("tasks.tomorrow"), tone: "accent", items: tmrw });
      if (later.length) groups.push({ key: "later", label: t("tasks.later"), items: later });
      return { groups, completed, emptyText: t("tasks.emptyUpcoming") };
    }
    if (section.kind === "inbox") {
      const relevant = allUnified.filter((x) => x.kind === "quick");
      const active = relevant.filter((x) => !x.done);
      const completed = relevant.filter((x) => x.done);
      return {
        groups: active.length ? [{ key: "inbox", label: "", items: active }] : [],
        completed,
        emptyText: t("tasks.emptyInbox"),
      };
    }
    const nl = selectedChecklist;
    if (!nl) return { groups: [], completed: [], emptyText: t("tasks.emptyList") };
    const relevant = allUnified.filter((x) => x.kind === "note" && x.noteId === nl.note_id);
    const active = relevant.filter((x) => !x.done);
    const completed = relevant.filter((x) => x.done);
    return {
      groups: active.length ? [{ key: "note", label: "", items: active }] : [],
      completed,
      emptyText: t("tasks.emptyList"),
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
      showAddDueMenu = false;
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
    dueMenuKey = null;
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

  function handleWindowPointerDown(e: PointerEvent) {
    if (!showAddDueMenu && dueMenuKey === null) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest(".due-picker-wrap")) return;
    showAddDueMenu = false;
    dueMenuKey = null;
  }

  function handleWindowKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape" && (showAddDueMenu || dueMenuKey !== null)) {
      showAddDueMenu = false;
      dueMenuKey = null;
    }
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} onkeydown={handleWindowKeyDown} />

<div class="flex h-full min-h-0 flex-1 overflow-hidden">
  <!-- Middle column: Sections & Note Checklists -->
  {#if !narrow || pane === "list"}
    <aside
      class="safe-top flex h-full flex-col border-r {narrow ? 'w-full' : 'w-72 shrink-0'}"
      style="background: var(--bg-list); border-color: var(--border)"
    >
      <header class="flex items-center gap-2 px-3 pt-3 pb-2">
        {#if narrow}
          <button type="button" class="icon-btn" onclick={onbackToSidebar} title={t("common.back")}>
            <ChevronLeft size={20} />
          </button>
        {/if}
        <h1 class="flex-1 truncate text-base font-semibold">{t("tasks.title")}</h1>
      </header>

      <div class="flex-1 overflow-y-auto px-2 text-sm" style="padding-bottom: calc(1.25rem + var(--safe-bottom))">
        <button
          type="button"
          class="sec-item"
          class:active={section.kind === "today"}
          onclick={() => selectSection({ kind: "today" })}
        >
          <Calendar size={16} style="color: var(--accent-strong)" />
          <span class="flex-1 truncate">{t("tasks.today")}</span>
          {#if overdueCount > 0}
            <span class="pill-danger">{overdueCount}</span>
          {/if}
          {#if todayCount > 0}
            <span class="pill-count">{todayCount}</span>
          {/if}
        </button>

        <button
          type="button"
          class="sec-item"
          class:active={section.kind === "upcoming"}
          onclick={() => selectSection({ kind: "upcoming" })}
        >
          <CalendarClock size={16} style="color: var(--accent-strong)" />
          <span class="flex-1 truncate">{t("tasks.upcoming")}</span>
          {#if upcomingCount > 0}
            <span class="pill-count">{upcomingCount}</span>
          {/if}
        </button>

        <button
          type="button"
          class="sec-item"
          class:active={section.kind === "inbox"}
          onclick={() => selectSection({ kind: "inbox" })}
        >
          <Inbox size={16} style="color: var(--accent-strong)" />
          <span class="flex-1 truncate">{t("tasks.inbox")}</span>
          {#if inboxCount > 0}
            <span class="pill-count">{inboxCount}</span>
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
            <button
              type="button"
              class="sec-item list-item"
              class:dimmed={isDim}
              class:active={section.kind === "note" && section.noteId === nl.note_id}
              title={nl.note_title || t("common.untitled")}
              onclick={() => selectSection({ kind: "note", noteId: nl.note_id })}
            >
              <div class="flex w-full items-center gap-2">
                <FileText size={15} class="shrink-0" style="color: var(--fg-dim)" />
                <span class="min-w-0 flex-1 truncate">{nl.note_title || t("common.untitled")}</span>
                <span class="pill-count">{nl.openCount}</span>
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

  <!-- Right column: Task list & Quick-Add -->
  {#if !narrow || pane === "editor"}
    <main class="safe-top flex min-w-0 flex-1 flex-col" style="background: var(--bg)">
      <header class="flex items-center gap-2 border-b px-4 py-2.5" style="border-color: var(--border)">
        {#if narrow}
          <button type="button" class="icon-btn" onclick={onbackToList} title={t("common.back")}>
            <ChevronLeft size={20} />
          </button>
        {/if}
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

      <div class="min-h-0 flex-1 overflow-y-auto">
        <div
          class="mx-auto flex max-w-2xl flex-col gap-4 px-3 pt-4 sm:px-5"
          style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
        >
          <!-- Quick-Add Bar -->
          <form
            class="relative flex flex-wrap items-center gap-2 rounded-xl border p-2 shadow-xs"
            style="border-color: var(--border); background: var(--bg-list)"
            onsubmit={(e) => {
              e.preventDefault();
              submitNewTask();
            }}
          >
            <Plus size={16} class="ml-1 shrink-0" style="color: var(--accent-strong)" />
            <input
              class="np-editor-body min-w-[140px] flex-1 bg-transparent text-sm outline-none"
              placeholder={t("tasks.addPlaceholder")}
              bind:value={addText}
            />

            <div class="due-picker-wrap relative flex items-center gap-1.5">
              <button
                type="button"
                class="due-chip"
                class:set={addDue !== null}
                onclick={() => {
                  dueMenuKey = null;
                  showAddDueMenu = !showAddDueMenu;
                }}
              >
                <Calendar size={12} />
                <span>{addDue ? formatDueDate(addDue) : t("tasks.noDue")}</span>
              </button>

              {#if showAddDueMenu}
                <div
                  class="due-popover"
                  style="background: var(--bg-elevated); border-color: var(--border)"
                >
                  <button
                    type="button"
                    class="due-opt"
                    onclick={() => ((addDue = today), (showAddDueMenu = false))}>{t("tasks.today")}</button
                  >
                  <button
                    type="button"
                    class="due-opt"
                    onclick={() => ((addDue = tomorrow), (showAddDueMenu = false))}>{t("tasks.tomorrow")}</button
                  >
                  <button
                    type="button"
                    class="due-opt"
                    onclick={() => ((addDue = in3Days), (showAddDueMenu = false))}>{t("tasks.in3Days")}</button
                  >
                  <button
                    type="button"
                    class="due-opt"
                    onclick={() => ((addDue = null), (showAddDueMenu = false))}>{t("tasks.noDue")}</button
                  >
                  <div class="my-1 border-t" style="border-color: var(--border)"></div>
                  <MiniCalendar
                    value={addDue}
                    onselect={(iso) => {
                      addDue = iso;
                      showAddDueMenu = false;
                    }}
                  />
                </div>
              {/if}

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
                <ul class="task-card" style="border-color: var(--border); background: var(--bg-list)">
                  {#each grp.items as item (item.key)}
                    <li class="task-row">
                      <button
                        type="button"
                        class="check-box"
                        class:checked={item.done}
                        onclick={() => toggleItem(item)}
                        aria-label={item.text}
                      >
                        {#if item.done}<Check size={12} strokeWidth={3} />{/if}
                      </button>

                      <div class="flex min-w-0 flex-1 flex-col gap-1.5 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
                        <div class="min-w-0 flex-1">
                          {#if item.kind === "quick" && editingId === item.id}
                            <input
                              class="np-editor-body w-full rounded border px-1.5 py-0.5 text-sm outline-none"
                              style="border-color: var(--accent); background: var(--bg)"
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
                              {item.noteTitle}
                            </button>
                          {/if}

                          <button
                            type="button"
                            class="due-chip"
                            class:set={item.due !== null}
                            class:overdue={!item.done && item.due !== null && item.due < today}
                            class:today={!item.done && item.due === today}
                            onclick={() => {
                              showAddDueMenu = false;
                              dueMenuKey = dueMenuKey === item.key ? null : item.key;
                            }}
                          >
                            <Calendar size={11} />
                            <span>{item.due ? formatDueDate(item.due) : t("tasks.setDue")}</span>
                          </button>

                          {#if dueMenuKey === item.key}
                            <div
                              class="due-popover"
                              style="background: var(--bg-elevated); border-color: var(--border)"
                            >
                              <button type="button" class="due-opt" onclick={() => setItemDue(item, today)}
                                >{t("tasks.today")}</button
                              >
                              <button type="button" class="due-opt" onclick={() => setItemDue(item, tomorrow)}
                                >{t("tasks.tomorrow")}</button
                              >
                              <button type="button" class="due-opt" onclick={() => setItemDue(item, in3Days)}
                                >{t("tasks.in3Days")}</button
                              >
                              <button type="button" class="due-opt" onclick={() => setItemDue(item, null)}
                                >{t("tasks.noDue")}</button
                              >
                              <div class="my-1 border-t" style="border-color: var(--border)"></div>
                              <MiniCalendar value={item.due} onselect={(iso) => setItemDue(item, iso)} />
                            </div>
                          {/if}

                          {#if item.kind === "quick"}
                            <button
                              type="button"
                              class="del-btn"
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
                  <ul class="task-card opacity-75" style="border-color: var(--border); background: var(--bg-list)">
                    {#each sectionData.completed as item (item.key)}
                      <li class="task-row">
                        <button
                          type="button"
                          class="check-box checked"
                          onclick={() => toggleItem(item)}
                          aria-label={item.text}
                        >
                          <Check size={12} strokeWidth={3} />
                        </button>
                        <div class="flex min-w-0 flex-1 flex-col gap-1.5 sm:flex-row sm:items-center sm:justify-between sm:gap-3">
                          <span class="np-editor-body min-w-0 flex-1 text-sm leading-snug break-words line-through" style="color: var(--fg-dim)">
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
                                  {item.noteTitle}
                                </button>
                              {/if}
                              {#if item.kind === "quick"}
                                <button
                                  type="button"
                                  class="del-btn"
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
  {/if}
</div>

<!-- Clear confirmation modal for Note Lists -->
{#if clearConfirm}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) clearConfirm = null;
    }}
  >
    <div
      class="w-full max-w-sm rounded-xl border p-4 shadow-xl"
      style="background: var(--bg-elevated); border-color: var(--border)"
    >
      <p class="text-sm">{clearConfirm.message}</p>
      <div class="mt-4 flex justify-end gap-2">
        <button
          type="button"
          class="rounded-lg border px-3 py-1.5 text-xs"
          style="border-color: var(--border)"
          onclick={() => (clearConfirm = null)}>{t("common.cancel")}</button
        >
        <button
          type="button"
          class="rounded-lg px-3 py-1.5 text-xs font-semibold text-white"
          style="background: var(--danger)"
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
    </div>
  </div>
{/if}

<style>
  .icon-btn {
    padding: 5px;
    border-radius: 6px;
    color: var(--fg-dim);
  }
  .icon-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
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
    font-weight: 550;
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
  .pill-danger {
    font-size: 0.7rem;
    font-weight: 600;
    padding: 0.04rem 0.4rem;
    border-radius: 999px;
    background: var(--danger-soft);
    color: var(--danger);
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
  .due-chip {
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
  .due-chip:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .due-chip.set {
    color: var(--fg);
  }
  .due-chip.today {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .due-chip.overdue {
    border-color: var(--danger);
    background: var(--danger-soft);
    color: var(--danger);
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
  }
  .del-btn:hover {
    background: var(--bg-hover);
    color: var(--danger);
  }
  .due-popover {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 40;
    min-width: 224px;
    max-width: calc(100vw - 16px);
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0.4rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.18);
  }
  @media (max-width: 639px) {
    .task-row .due-popover {
      left: 0;
      right: auto;
    }
  }
  .due-opt {
    padding: 0.3rem 0.5rem;
    border-radius: 6px;
    text-align: left;
    font-size: 0.78rem;
  }
  .due-opt:hover {
    background: var(--bg-hover);
  }
</style>
