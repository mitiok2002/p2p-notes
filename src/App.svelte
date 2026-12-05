<script lang="ts">
  import { onMount } from "svelte";
  import {
    api,
    onCoreEvent,
    errorText,
    externalUi,
    type AppInfo,
    type Folder,
    type NoteRow,
    type VaultStatus,
    type View,
  } from "./lib/api";
  import { notifyBlobReady } from "./lib/editor";
  import Sidebar from "./components/Sidebar.svelte";
  import NoteList from "./components/NoteList.svelte";
  import NoteEditor from "./components/NoteEditor.svelte";
  import Devices from "./components/Devices.svelte";
  import VaultGate from "./components/VaultGate.svelte";
  import VaultSettings from "./components/VaultSettings.svelte";

  let info = $state<AppInfo | null>(null);
  let folders = $state<Folder[]>([]);
  let notes = $state<NoteRow[]>([]);
  let view = $state<View>({ kind: "all" });
  let query = $state("");
  let selected = $state<string | null>(null);
  let error = $state<string | null>(null);
  // mobile navigation: which single pane is visible
  let pane = $state<"sidebar" | "list" | "editor">("list");
  let width = $state(window.innerWidth);
  const narrow = $derived(width < 760);

  // remote changes for the open note
  let remote = $state<{ id: string; data: string; n: number } | null>(null);
  let remoteCounter = 0;
  let devicesTick = $state(0);

  // vault
  let vault = $state<VaultStatus | null>(null);
  let vaultTrash = $state(false);
  let vaultSettings = $state(false);
  let gateHold = $state(false);
  const inVault = $derived(view.kind === "vault");
  const gateShown = $derived(inVault && (!vault?.unlocked || gateHold));
  let toastText = $state<string | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  const showError = (e: unknown) => {
    error = errorText(e);
    setTimeout(() => (error = null), 6000);
  };

  async function refreshNotes() {
    try {
      const folder = view.kind === "folder" ? view.id : null;
      const q = query.trim() || null;
      if (view.kind === "vault") notes = vault?.unlocked ? await api.vaultList(q, vaultTrash) : [];
      else notes = view.kind === "devices" ? [] : await api.listNotes(folder, q, view.kind === "trash");
    } catch (e) {
      showError(e);
    }
  }
  async function refreshFolders() {
    try {
      folders = await api.listFolders();
    } catch (e) {
      showError(e);
    }
  }

  let refreshTimer: ReturnType<typeof setTimeout> | undefined;
  function scheduleRefresh() {
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => {
      refreshNotes();
      refreshFolders();
    }, 150);
  }

  $effect(() => {
    // re-query when the view or search changes
    view;
    query;
    vaultTrash;
    vault?.unlocked;
    refreshNotes();
  });

  async function refreshVault() {
    try {
      vault = await api.vaultStatus();
    } catch (e) {
      showError(e);
    }
  }

  function vaultLocked() {
    if (view.kind === "vault") {
      selected = null;
      vaultSettings = false;
      if (narrow) pane = "editor";
    }
    refreshVault();
  }

  // the vault closes when the app goes to the background (but not for our own file pickers)
  function onVisibility() {
    if (document.hidden && vault?.unlocked && !externalUi && !gateHold) api.vaultLock();
  }
  let lastTouch = 0;
  function onActivity() {
    if (view.kind === "vault" && vault?.unlocked && Date.now() - lastTouch > 20_000) {
      lastTouch = Date.now();
      api.vaultTouch();
    }
  }

  onMount(() => {
    const onResize = () => (width = window.innerWidth);
    window.addEventListener("resize", onResize);
    const onPop = () => {
      if (!backEntry) return;
      backEntry = false;
      leaveEditorPane();
    };
    window.addEventListener("popstate", onPop);
    document.addEventListener("visibilitychange", onVisibility);
    const onToast = (e: Event) => {
      toastText = (e as CustomEvent<string>).detail;
      clearTimeout(toastTimer);
      toastTimer = setTimeout(() => (toastText = null), 3500);
    };
    window.addEventListener("notes-toast", onToast);
    api.info().then((i) => (info = i), showError);
    refreshVault();
    refreshFolders();
    const un = onCoreEvent((e) => {
      switch (e.type) {
        case "notes_changed":
          scheduleRefresh();
          break;
        case "note_updated":
          if (e.id === selected) remote = { id: e.id, data: e.data, n: ++remoteCounter };
          scheduleRefresh();
          break;
        case "devices_changed":
          devicesTick++;
          break;
        case "blob_ready":
          notifyBlobReady(e.hash);
          break;
        case "vault_note_updated":
          if (e.id === selected && view.kind === "vault") remote = { id: e.id, data: e.data, n: ++remoteCounter };
          break;
        case "vault_changed":
          refreshVault();
          if (view.kind === "vault") scheduleRefresh();
          break;
        case "vault_locked":
          vaultLocked();
          break;
      }
    });
    return () => {
      window.removeEventListener("resize", onResize);
      window.removeEventListener("popstate", onPop);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("notes-toast", onToast);
      un.then((f) => f());
    };
  });

  function selectView(v: View) {
    const prev = selected;
    if (prev && view.kind !== v.kind) leaveNote(prev, view.kind === "vault");
    view = v;
    query = "";
    vaultTrash = false;
    vaultSettings = false;
    if (v.kind === "devices" || (v.kind === "vault" && !vault?.unlocked)) {
      selected = null;
      pane = "editor";
      pushBack();
    } else {
      pane = "list";
    }
  }

  function openNote(id: string) {
    selected = id;
    pane = "editor";
    pushBack();
  }

  // Phone layout: the system Back gesture walks the webview history, so opening a note (or the
  // devices page) adds an entry and Back returns to the list instead of closing the app.
  let backEntry = false;
  function pushBack() {
    if (narrow && !backEntry) {
      history.pushState({ notes: "editor" }, "");
      backEntry = true;
    }
  }
  function back() {
    if (backEntry) history.back();
    else leaveEditorPane();
  }
  function leaveEditorPane() {
    if (view.kind === "devices" || gateShown) pane = "sidebar";
    else if (vaultSettings) {
      vaultSettings = false;
      pane = "list";
    } else closeEditor();
  }

  async function newNote() {
    try {
      if (view.kind === "vault") {
        vaultTrash = false;
        vaultSettings = false;
        const id = await api.vaultCreateNote();
        await refreshNotes();
        select(id);
        return;
      }
      const folder = view.kind === "folder" ? view.id : "";
      if (view.kind === "trash" || view.kind === "devices") view = { kind: "all" };
      const id = await api.createNote(folder);
      await refreshNotes();
      openNote(id);
    } catch (e) {
      showError(e);
    }
  }

  /** Leaving a note that is still empty throws it away instead of cluttering the list. */
  async function leaveNote(id: string, isVault = view.kind === "vault") {
    // let in-flight edits reach the core before judging the note empty
    await new Promise((r) => setTimeout(r, 400));
    if (selected === id) return;
    const rows = isVault ? api.vaultList(null, false) : api.listNotes(null, null, false);
    const row = (await rows.catch(() => [] as NoteRow[])).find((n) => n.id === id);
    if (row && !row.title && !row.snippet && !row.has_attachments && row.deleted_at == null) {
      try {
        await (isVault ? api.vaultPurge(id) : api.purgeNote(id));
        refreshNotes();
      } catch {}
    }
  }

  function closeEditor() {
    const prev = selected;
    selected = null;
    pane = "list";
    if (prev) leaveNote(prev);
  }

  function select(id: string) {
    const prev = selected;
    if (prev && prev !== id) leaveNote(prev);
    vaultSettings = false;
    openNote(id);
  }

  function openVaultSettings() {
    const prev = selected;
    selected = null;
    if (prev) leaveNote(prev);
    vaultSettings = true;
    pane = "editor";
    pushBack();
  }

  const selectedRow = $derived(notes.find((n) => n.id === selected) ?? null);
  const title = $derived(
    view.kind === "all"
      ? "Все заметки"
      : view.kind === "trash"
        ? "Корзина"
        : view.kind === "devices"
          ? "Устройства"
          : view.kind === "vault"
            ? vaultTrash
              ? "Корзина сейфа"
              : "Сейф"
          : (folders.find((f) => view.kind === "folder" && f.id === view.id)?.name ?? "Папка"),
  );
</script>

<div class="flex h-full w-full overflow-hidden">
  {#if !narrow || pane === "sidebar"}
    <Sidebar
      {folders}
      {view}
      {narrow}
      vaultOpen={vault?.unlocked ?? false}
      onselect={selectView}
      onerror={showError}
      onchanged={() => {
        refreshFolders();
        refreshNotes();
      }}
    />
  {/if}

  {#if view.kind !== "devices" && !gateShown && (!narrow || pane === "list")}
    <NoteList
      {notes}
      {title}
      {narrow}
      trash={view.kind === "trash" || (inVault && vaultTrash)}
      vault={inVault
        ? {
            onlock: () => api.vaultLock(),
            onsettings: openVaultSettings,
            ontrash: () => {
              vaultTrash = !vaultTrash;
              selected = null;
            },
          }
        : undefined}
      bind:query
      {selected}
      onopen={select}
      onnew={newNote}
      onback={() => (pane = "sidebar")}
    />
  {/if}

  {#if !narrow || pane === "editor"}
    <main class="flex min-w-0 flex-1 flex-col" style="background: var(--bg)">
      {#if view.kind === "devices"}
        <Devices {info} {narrow} tick={devicesTick} onback={back} onerror={showError} />
      {:else if gateShown && vault}
        <VaultGate
          status={vault}
          {narrow}
          onback={back}
          hold={(on) => (gateHold = on)}
          onopened={async () => {
            await refreshVault();
            if (narrow) {
              if (backEntry) {
                backEntry = false;
                history.back();
              }
              pane = "list";
            }
          }}
        />
      {:else if inVault && vaultSettings && vault}
        <VaultSettings status={vault} {narrow} onback={back} onchanged={() => (refreshVault(), refreshNotes())} />
      {:else if selected}
        {#key selected}
          <NoteEditor
            id={selected}
            row={selectedRow}
            {folders}
            {narrow}
            {remote}
            vault={inVault}
            onback={back}
            onerror={showError}
            onremoved={() => {
              if (backEntry) {
                backEntry = false;
                history.back();
              }
              selected = null;
              pane = "list";
              refreshNotes();
            }}
          />
        {/key}
      {:else}
        <div class="flex flex-1 items-center justify-center text-sm" style="color: var(--fg-dim)">
          Выберите заметку или создайте новую
        </div>
      {/if}
    </main>
  {/if}
</div>

{#if toastText}
  <div
    class="fixed bottom-4 left-1/2 z-50 max-w-[90vw] -translate-x-1/2 rounded-lg px-4 py-2 text-sm text-white shadow-lg"
    style="background: #333"
    role="status"
  >
    {toastText}
  </div>
{/if}

<svelte:window onkeydown={onActivity} onpointerdown={onActivity} />

{#if error}
  <div
    class="fixed bottom-4 left-1/2 z-50 max-w-[90vw] -translate-x-1/2 rounded-lg bg-red-600 px-4 py-2 text-sm text-white shadow-lg"
    role="alert"
  >
    {error}
  </div>
{/if}
