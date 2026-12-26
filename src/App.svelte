<script lang="ts">
  import { onMount } from "svelte";
  import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { FileText, X } from "@lucide/svelte";
  import {
    api,
    onCoreEvent,
    errorText,
    externalUi,
    type AppInfo,
    type Folder,
    type NoteChecklist,
    type NoteRow,
    type TagCount,
    type VaultStatus,
    type View,
    type VoiceResult,
  } from "./lib/api";
  import { notifyBlobReady, toast } from "./lib/editor";
  import { confirmAction, confirmState, settleConfirm } from "./lib/confirm.svelte";
  import { t } from "./lib/i18n";
  import { initPrefs, prefs, setVoiceHotkeyGlobal } from "./lib/prefs";
  import { initUpdater, updater, dismissUpdateBanner } from "./lib/updater.svelte";
  import {
    cancelRecording,
    closeVoiceModelDialog,
    initVoice,
    isHotkeyReleased,
    matchesHotkey,
    refreshVoiceModels,
    startRecording,
    stopRecording,
    voiceState,
  } from "./lib/voice.svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import MobileTabBar from "./components/MobileTabBar.svelte";
  import NoteList from "./components/NoteList.svelte";
  import NoteEditor from "./components/NoteEditor.svelte";
  import TasksView from "./components/TasksView.svelte";
  import Devices from "./components/Devices.svelte";
  import VaultGate from "./components/VaultGate.svelte";
  import VaultSettings from "./components/VaultSettings.svelte";
  import SettingsModal from "./components/SettingsModal.svelte";
  import FolderSheet from "./components/FolderSheet.svelte";
  import ConfirmDialog from "./components/ConfirmDialog.svelte";
  import VoiceHud from "./components/VoiceHud.svelte";
  import VoiceModelDialog from "./components/VoiceModelDialog.svelte";

  initPrefs();

  let info = $state<AppInfo | null>(null);
  let folders = $state<Folder[]>([]);
  let tags = $state<TagCount[]>([]);
  let notes = $state<NoteRow[]>([]);
  let view = $state<View>({ kind: "all" });
  let activeTag = $state<string | null>(null);
  let query = $state("");
  let selected = $state<string | null>(null);
  let error = $state<string | null>(null);
  let errorTimer: ReturnType<typeof setTimeout> | undefined;
  let refreshNotesSeq = 0;
  // mobile navigation: list vs editor, slide-over folders drawer, and back stack
  let pane = $state<"list" | "editor">("list");
  let drawerOpen = $state(false);
  let drawerClosing = $state(false);
  let drawerCloseTimer: ReturnType<typeof setTimeout> | undefined;

  function openDrawer() {
    clearTimeout(drawerCloseTimer);
    drawerCloseTimer = undefined;
    drawerClosing = false;
    drawerOpen = true;
  }

  function closeDrawer() {
    if (!drawerOpen || drawerClosing) return;
    drawerClosing = true;
    clearTimeout(drawerCloseTimer);
    const ms = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ? 120 : 200;
    drawerCloseTimer = setTimeout(() => {
      drawerCloseTimer = undefined;
      drawerOpen = false;
      drawerClosing = false;
    }, ms);
  }

  function resetDrawerImmediate() {
    clearTimeout(drawerCloseTimer);
    drawerCloseTimer = undefined;
    drawerClosing = false;
    drawerOpen = false;
  }
  let editorReturnView = $state<View | null>(null);
  let hasHistoryTrap = $state(false);
  let programmaticBack = $state(false);
  const narrowQuery = window.matchMedia("(max-width: 759px)");
  const mediumQuery = window.matchMedia("(min-width: 760px) and (max-width: 1023px)");
  let narrow = $state(narrowQuery.matches);
  let medium = $state(mediumQuery.matches);

  // remote changes for the open note
  let remote = $state<{ id: string; data: string; n: number } | null>(null);
  let remoteCounter = 0;
  let devicesTick = $state(0);
  let pairedDevicesCount = $state(0);
  let onlineDevicesCount = $state(0);
  let tasksTick = $state(0);
  let tasksAddTrigger = $state(0);
  let activeTasksNoteId = $state<string | null>(null);
  let openTasksCount = $state(0);
  let trashCount = $state(0);
  let settingsOpen = $state(false);
  let settingsSubView = $state<"main" | "devices">("main");
  let folderSheetOpen = $state(false);
  let editingFolder = $state<Folder | null>(null);
  let folderInitialParent = $state("");
  let pendingVoiceResult = $state<{ id: string; result: VoiceResult; mode: "new" | "append" } | null>(null);
  let lastOpenedNoteId: string | null = null;
  let lastOpenedVaultNoteId: string | null = null;
  let hotkeyHoldActive = false;
  let hotkeyHoldDownAt = 0;

  type VoiceHudStatePayload = {
    status: "idle" | "recording" | "transcribing" | "done" | "error";
    elapsedMs?: number;
    vault?: boolean;
    mode?: "hold" | "tap";
    message?: string;
  };
  let bgHudActive = $state(false);
  let bgHudSessionId = 0;
  let bgHudOutcome: "pending" | "saving" | "done" | "error" = "pending";
  let bgHudHideTimer: ReturnType<typeof setTimeout> | undefined;
  let bgHudTickTimer: ReturnType<typeof setInterval> | undefined;
  let bgHudSettleTimer: ReturnType<typeof setTimeout> | undefined;
  let bgHoldActive = false;
  let bgHoldDownAt = 0;
  let bgHoldReleasedBeforeReady = false;
  let lastBgFeedback = "";
  let lastHudState: VoiceHudStatePayload = { status: "idle" };
  let prevVoiceStatus: typeof voiceState.status = "idle";

  function emitVoiceHudState(payload: VoiceHudStatePayload) {
    lastHudState = payload;
    void emit("voice-hud-state", payload).catch(() => {});
  }

  function clearBgHudTimers() {
    clearTimeout(bgHudHideTimer);
    clearInterval(bgHudTickTimer);
    clearTimeout(bgHudSettleTimer);
    bgHudHideTimer = undefined;
    bgHudTickTimer = undefined;
    bgHudSettleTimer = undefined;
  }

  function finishBgHudImmediate() {
    bgHudSessionId++;
    bgHudActive = false;
    bgHoldActive = false;
    bgHoldReleasedBeforeReady = false;
    bgHudOutcome = "pending";
    clearBgHudTimers();
    emitVoiceHudState({ status: "idle" });
    void api.hideVoiceHud().catch(() => {});
  }

  function scheduleBgHudHide(delayMs: number, sid: number) {
    clearTimeout(bgHudHideTimer);
    bgHudHideTimer = setTimeout(() => {
      if (sid !== bgHudSessionId) return;
      bgHudActive = false;
      bgHoldActive = false;
      bgHoldReleasedBeforeReady = false;
      bgHudOutcome = "pending";
      clearBgHudTimers();
      clearTimeout(drawerCloseTimer);
      emitVoiceHudState({ status: "idle" });
      void api.hideVoiceHud().catch(() => {});
    }, delayMs);
  }

  function finishBgHudError(message: string, delayMs = 1800) {
    const sid = bgHudSessionId;
    bgHudOutcome = "error";
    clearInterval(bgHudTickTimer);
    bgHudTickTimer = undefined;
    emitVoiceHudState({ status: "error", message });
    scheduleBgHudHide(delayMs, sid);
  }

  $effect(() => {
    const cur = voiceState.status;
    if (bgHudActive) {
      if (cur === "recording" && prevVoiceStatus !== "recording") {
        clearInterval(bgHudTickTimer);
        bgHudTickTimer = setInterval(() => {
          if (bgHudActive && voiceState.status === "recording") {
            emitVoiceHudState({
              status: "recording",
              elapsedMs: voiceState.elapsedMs,
              vault: voiceState.vault,
              mode: prefs.voiceMode,
            });
          }
        }, 200);
      } else if (cur === "transcribing" && prevVoiceStatus !== "transcribing") {
        clearInterval(bgHudTickTimer);
        bgHudTickTimer = undefined;
        emitVoiceHudState({
          status: "transcribing",
          vault: voiceState.vault,
          mode: prefs.voiceMode,
        });
      } else if (prevVoiceStatus === "transcribing" && cur === "idle") {
        clearInterval(bgHudTickTimer);
        bgHudTickTimer = undefined;
        const sid = bgHudSessionId;
        clearTimeout(bgHudSettleTimer);
        bgHudSettleTimer = setTimeout(() => {
          if (bgHudActive && sid === bgHudSessionId && bgHudOutcome === "pending") {
            finishBgHudError(lastBgFeedback || t("voice.noSpeechDetected"), 1800);
          }
        }, 60);
      }
    }
    prevVoiceStatus = cur;
  });

  // vault
  let vault = $state<VaultStatus | null>(null);
  let vaultTrash = $state(false);
  let vaultSettings = $state(false);
  let gateHold = $state(false);
  const inVault = $derived(view.kind === "vault");
  const gateShown = $derived(inVault && (!vault?.unlocked || gateHold));
  const showBottomNav = $derived(
    narrow && !settingsOpen && !vaultSettings && !(pane === "editor" && selected !== null),
  );
  const canGoBack = $derived(
    narrow &&
      Boolean(
        voiceState.status !== "idle" ||
          voiceState.modelDialogOpen ||
          confirmState.current ||
          folderSheetOpen ||
          settingsOpen ||
          drawerOpen ||
          (pane === "editor" && selected !== null) ||
          (inVault && vaultSettings) ||
          activeTag !== null ||
          (inVault && vaultTrash) ||
          query.trim() !== "" ||
          view.kind !== "all",
      ),
  );
  let toastText = $state<string | null>(null);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  let manualVaultLock = false;
  let startupRetryCount = 0;
  let startupRetryTimer: ReturnType<typeof setTimeout> | undefined;

  const showError = (e: unknown) => {
    error = errorText(e);
    clearTimeout(errorTimer);
    errorTimer = setTimeout(() => (error = null), 6000);
  };

  function dismissError() {
    clearTimeout(errorTimer);
    error = null;
  }

  function refreshAllStartup() {
    refreshNotes();
    refreshFolders();
    refreshTags();
    refreshVault();
    refreshTasksCount();
    refreshTrashCount();
    refreshDevicesCount();
    refreshVoiceModels();
    api.info().then(
      (i) => (info = i),
      () => {},
    );
  }

  function closeSettings() {
    settingsOpen = false;
    settingsSubView = "main";
  }

  function openCreateFolder(parentId = "") {
    editingFolder = null;
    folderInitialParent = parentId;
    folderSheetOpen = true;
  }

  function openEditFolder(folder: Folder) {
    editingFolder = folder;
    folderInitialParent = folder.parent_id ?? "";
    folderSheetOpen = true;
  }

  async function refreshNotes() {
    const seq = ++refreshNotesSeq;
    const targetView = view;
    try {
      const folder = targetView.kind === "folder" ? targetView.id : null;
      const q = query.trim() || null;
      if (targetView.kind === "vault") {
        const list = vault?.unlocked ? await api.vaultList(q, vaultTrash) : [];
        if (seq !== refreshNotesSeq) return;
        notes = list;
      } else if (targetView.kind === "devices" || targetView.kind === "tasks") {
        notes = [];
      } else {
        const list = await api.listNotes(folder, q, targetView.kind === "trash", true, activeTag);
        if (seq !== refreshNotesSeq) return;
        notes = list;
        if (!narrow && (targetView.kind === "all" || targetView.kind === "folder") && notes.length > 0) {
          const curInList = selected !== null && notes.some((n) => n.id === selected);
          if (!curInList) {
            const lastMatch =
              lastOpenedNoteId && notes.some((n) => n.id === lastOpenedNoteId)
                ? lastOpenedNoteId
                : null;
            selected = lastMatch ?? notes[0].id;
          }
        }
      }
      startupRetryCount = 0;
    } catch (e) {
      if (errorText(e).includes("state not managed") && startupRetryCount < 5) {
        startupRetryCount++;
        clearTimeout(startupRetryTimer);
        startupRetryTimer = setTimeout(() => {
          refreshAllStartup();
        }, 250);
        return;
      }
      showError(e);
    }
  }

  async function refreshFolders() {
    try {
      folders = await api.listFolders();
    } catch (e) {
      if (!errorText(e).includes("state not managed") || startupRetryCount >= 5) {
        showError(e);
      }
    }
  }

  async function refreshTags() {
    try {
      tags = await api.listTags();
    } catch {
      // ignore
    }
  }

  async function refreshTasksCount() {
    try {
      const [qt, nc] = await Promise.all([api.listQuickTasks(), api.listNoteChecklists()]);
      const openQuick = qt.filter((x) => !x.done).length;
      const openNote = nc.reduce((acc, l) => acc + l.items.filter((i) => !i.checked).length, 0);
      openTasksCount = openQuick + openNote;
    } catch {
      // ignore
    }
  }

  async function refreshTrashCount() {
    try {
      const list = await api.listNotes(null, null, true, false, null);
      trashCount = list.length;
    } catch {
      // ignore
    }
  }

  async function refreshDevicesCount() {
    try {
      const list = await api.devices();
      const peers = list.filter((d) => !d.is_self);
      pairedDevicesCount = peers.length;
      onlineDevicesCount = peers.filter((d) => d.online).length;
    } catch {
      // ignore
    }
  }

  let refreshTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingBackgroundRefresh = false;
  function scheduleRefresh() {
    if (narrow && pane === "editor") {
      clearTimeout(refreshTimer);
      pendingBackgroundRefresh = true;
      return;
    }
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => {
      refreshNotes();
      refreshFolders();
      refreshTags();
      refreshTasksCount();
      refreshTrashCount();
    }, 300);
  }

  $effect(() => {
    const isNarrow = narrow;
    const curPane = pane;
    if (!(isNarrow && curPane === "editor") && pendingBackgroundRefresh) {
      pendingBackgroundRefresh = false;
      clearTimeout(refreshTimer);
      refreshNotes();
      refreshFolders();
      refreshTags();
      refreshTasksCount();
      refreshTrashCount();
    }
  });

  $effect(() => {
    // re-query when the view, tag filter, or search changes
    view;
    activeTag;
    query;
    vaultTrash;
    vault?.unlocked;
    refreshNotes();
  });

  $effect(() => {
    const protect =
      view.kind === "vault" &&
      !drawerOpen &&
      Boolean(vault?.unlocked || gateHold);
    api.setScreenProtected(protect).catch(() => {});
  });

  $effect(() => {
    if (canGoBack) {
      if (!hasHistoryTrap && !programmaticBack) {
        history.pushState({ npNav: true }, "");
        hasHistoryTrap = true;
      }
    } else if (hasHistoryTrap && !programmaticBack) {
      hasHistoryTrap = false;
      programmaticBack = true;
      history.back();
    }
  });

  async function refreshVault() {
    try {
      vault = await api.vaultStatus();
    } catch (e) {
      if (!errorText(e).includes("state not managed") || startupRetryCount >= 5) {
        showError(e);
      }
    }
  }

  function vaultLocked() {
    if (voiceState.status !== "idle" && voiceState.vault) {
      void cancelRecording();
    }
    const wasManual = manualVaultLock;
    manualVaultLock = false;
    if (wasManual || (view.kind === "vault" && !gateHold)) {
      view = { kind: "all" };
      selected = null;
      vaultSettings = false;
      vaultTrash = false;
      gateHold = false;
      pane = "list";
      if (wasManual) {
        window.dispatchEvent(new CustomEvent("notes-toast", { detail: t("vault.lockedToast") }));
      }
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

  async function waitForCoreReady() {
    for (let i = 0; i < 12; i++) {
      try {
        await api.info();
        return;
      } catch (e) {
        if (!errorText(e).includes("state not managed")) return;
        if (i < 11) await new Promise((r) => setTimeout(r, 250));
      }
    }
  }

  async function runQuickAction(action: string) {
    if (action !== "new_note" && action !== "voice_note") return;
    settingsOpen = false;
    settingsSubView = "main";
    closeDrawer();
    folderSheetOpen = false;
    vaultSettings = false;
    vaultTrash = false;
    closeVoiceModelDialog();
    if (confirmState.current) settleConfirm(false);
    if (
      view.kind === "vault" ||
      view.kind === "trash" ||
      view.kind === "devices" ||
      view.kind === "tasks"
    ) {
      view = { kind: "all" };
      activeTag = null;
      query = "";
      selected = null;
    }
    await waitForCoreReady();
    if (action === "new_note") {
      if (voiceState.status === "recording") await cancelRecording();
      await newNote();
    } else if (action === "voice_note") {
      if (voiceState.status !== "idle") return;
      if (narrow && pane === "editor") {
        if (selected) leaveNote(selected);
        selected = null;
        pane = "list";
      }
      void startRecording(
        "list",
        false,
        async (res) => {
          await createVoiceNote(res, false);
        },
        { from: "dialog" },
      );
    }
  }

  function drainPendingQuickAction() {
    const action = (
      window as unknown as { NotesNative?: { consumePendingAction?: () => string } }
    ).NotesNative?.consumePendingAction?.();
    if (action === "new_note" || action === "voice_note") {
      void runQuickAction(action);
    }
  }

  onMount(() => {
    const stopUpdater = initUpdater();
    const stopVoice = initVoice();
    narrow = narrowQuery.matches;
    medium = mediumQuery.matches;
    const onNarrowChange = (e: MediaQueryListEvent) => {
      narrow = e.matches;
      if (!e.matches && !medium) resetDrawerImmediate();
    };
    const onMediumChange = (e: MediaQueryListEvent) => {
      medium = e.matches;
      if (!e.matches && !narrow) resetDrawerImmediate();
    };
    narrowQuery.addEventListener("change", onNarrowChange);
    mediumQuery.addEventListener("change", onMediumChange);
    const onPop = () => {
      if (programmaticBack) {
        programmaticBack = false;
        return;
      }
      if (!hasHistoryTrap) return;
      hasHistoryTrap = false;
      handleMobileBack();
    };
    window.addEventListener("popstate", onPop);
    document.addEventListener("visibilitychange", onVisibility);
    let lastNetPoke = 0;
    const pokeNetwork = () => {
      const now = Date.now();
      if (now - lastNetPoke < 3_000) return;
      lastNetPoke = now;
      void api.syncNetworkChanged().catch(() => {});
      refreshDevicesCount();
    };
    const onNetVisibility = () => {
      if (document.visibilityState === "visible") pokeNetwork();
    };
    window.addEventListener("online", pokeNetwork);
    window.addEventListener("notes-native-network-change", pokeNetwork);
    document.addEventListener("visibilitychange", onNetVisibility);
    api.bgSyncStatus().then((s) => {
      if (s.supported && s.enabled) void api.setBgSync(true, t("app.name"), t("settings.bgSyncNotifText")).catch(() => {});
    }).catch(() => {});
    const onToast = (e: Event) => {
      const msg = (e as CustomEvent<string>).detail;
      if (bgHudActive) lastBgFeedback = msg;
      toastText = msg;
      clearTimeout(toastTimer);
      toastTimer = setTimeout(() => (toastText = null), 3500);
    };
    window.addEventListener("notes-toast", onToast);
    const onErrorEvent = (e: Event) => {
      const detail = (e as CustomEvent<unknown>).detail;
      if (bgHudActive) lastBgFeedback = errorText(detail);
      showError(detail);
    };
    window.addEventListener("notes-error", onErrorEvent);
    window.addEventListener("notes-quick-action", drainPendingQuickAction);
    drainPendingQuickAction();

    if (!narrow && prefs.voiceHotkeyGlobal) {
      void api.setGlobalVoiceHotkey(true, prefs.voiceHotkey).catch((e) => {
        setVoiceHotkeyGlobal(false);
        const detail = errorText(e);
        toast(detail ? `${t("settings.voiceHotkeyConflict")}: ${detail}` : t("settings.voiceHotkeyConflict"));
      });
    }

    let cleanedGlobal = false;
    const globalUnlisteners: UnlistenFn[] = [];
    const registerGlobalListeners = async () => {
      try {
        const unHotkey = await listen<{ state: "pressed" | "released"; appFocused: boolean }>(
          "global-voice-hotkey",
          (e) => {
            const p = e.payload;
            if (!p) return;
            if (p.appFocused) {
              if (p.state === "pressed") handleFocusedVoiceHotkeyPress();
              else handleFocusedVoiceHotkeyRelease();
              return;
            }
            if (p.state === "pressed") {
              handleBackgroundVoiceHotkeyPress();
            } else {
              handleBackgroundVoiceHotkeyRelease();
            }
          },
        );
        if (cleanedGlobal) unHotkey();
        else globalUnlisteners.push(unHotkey);

        const unAction = await listen<{ action: "stop" | "cancel" }>("voice-hud-action", (e) => {
          const action = e.payload?.action;
          if (action === "stop") {
            if (voiceState.status === "recording") void stopRecording();
          } else if (action === "cancel") {
            void cancelRecording();
            if (bgHudActive) finishBgHudImmediate();
          }
        });
        if (cleanedGlobal) unAction();
        else globalUnlisteners.push(unAction);

        const unReady = await listen("voice-hud-ready", () => {
          if (bgHudActive) {
            emitVoiceHudState(lastHudState);
          }
        });
        if (cleanedGlobal) unReady();
        else globalUnlisteners.push(unReady);
      } catch {
        // plain-browser preview without Tauri event bridge
      }
    };
    void registerGlobalListeners();
    api.info().then(
      (i) => (info = i),
      (e) => {
        if (!errorText(e).includes("state not managed") || startupRetryCount >= 5) {
          showError(e);
        }
      },
    );
    refreshVault();
    refreshFolders();
    refreshTags();
    refreshTasksCount();
    refreshTrashCount();
    refreshDevicesCount();
    const devicesTimer = setInterval(refreshDevicesCount, 15_000);
    const un = onCoreEvent((e) => {
      switch (e.type) {
        case "notes_changed":
          scheduleRefresh();
          tasksTick++;
          break;
        case "tasks_changed":
          tasksTick++;
          refreshTasksCount();
          break;
        case "note_updated":
          if (e.id === selected) remote = { id: e.id, data: e.data, n: ++remoteCounter };
          scheduleRefresh();
          break;
        case "devices_changed":
          devicesTick++;
          refreshDevicesCount();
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
      cleanedGlobal = true;
      for (const f of globalUnlisteners) f();
      clearBgHudTimers();
      clearTimeout(drawerCloseTimer);
      stopUpdater();
      stopVoice();
      clearTimeout(startupRetryTimer);
      clearInterval(devicesTimer);
      narrowQuery.removeEventListener("change", onNarrowChange);
      mediumQuery.removeEventListener("change", onMediumChange);
      window.removeEventListener("popstate", onPop);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("online", pokeNetwork);
      window.removeEventListener("notes-native-network-change", pokeNetwork);
      document.removeEventListener("visibilitychange", onNetVisibility);
      window.removeEventListener("notes-toast", onToast);
      window.removeEventListener("notes-error", onErrorEvent);
      window.removeEventListener("notes-quick-action", drainPendingQuickAction);
      un.then((f) => f());
    };
  });

  function selectView(v: View) {
    const prev = selected;
    const wasVault = view.kind === "vault";
    const wasTrash = view.kind === "trash";
    if (prev && view.kind !== v.kind) leaveNote(prev, wasVault);
    editorReturnView = null;
    view = v;
    query = "";
    vaultTrash = false;
    vaultSettings = false;
    if (v.kind === "tasks" || v.kind === "devices" || v.kind === "vault" || v.kind === "trash") {
      activeTag = null;
    }
    if (
      v.kind === "devices" ||
      v.kind === "tasks" ||
      v.kind === "vault" ||
      v.kind === "trash" ||
      wasVault ||
      wasTrash
    ) {
      selected = null;
    }
    pane = "list";
  }

  function selectTag(tag: string | null) {
    editorReturnView = null;
    activeTag = tag;
    if (tag && (view.kind === "tasks" || view.kind === "devices" || view.kind === "vault" || view.kind === "trash")) {
      view = { kind: "all" };
      selected = null;
    }
    if (narrow) pane = "list";
  }

  function openNote(id: string) {
    if (view.kind === "vault") lastOpenedVaultNoteId = id;
    else if (view.kind !== "trash") lastOpenedNoteId = id;
    selected = id;
    pane = "editor";
  }

  function handleMobileBack() {
    if (voiceState.status === "recording") {
      void cancelRecording();
      return;
    }
    if (voiceState.status === "transcribing") {
      return;
    }
    if (voiceState.modelDialogOpen) {
      closeVoiceModelDialog();
      return;
    }
    const openPopover = document.querySelector("[popover]:popover-open");
    if (openPopover instanceof HTMLElement) {
      openPopover.hidePopover();
      return;
    }
    if (confirmState.current) {
      settleConfirm(false);
      return;
    }
    if (folderSheetOpen) {
      folderSheetOpen = false;
      return;
    }
    if (settingsOpen) {
      if (settingsSubView === "devices") {
        settingsSubView = "main";
        return;
      }
      closeSettings();
      return;
    }
    const openDialog = document.querySelector("dialog[open]");
    if (openDialog instanceof HTMLDialogElement) {
      openDialog.close();
      return;
    }
    if (drawerOpen) {
      closeDrawer();
      return;
    }
    if (pane === "editor" && selected !== null) {
      closeEditor();
      return;
    }
    if (inVault && vaultSettings) {
      vaultSettings = false;
      pane = "list";
      return;
    }
    if (view.kind === "tasks" && pane === "editor") {
      pane = "list";
      return;
    }
    if (query.trim() !== "") {
      query = "";
      return;
    }
    if (activeTag !== null) {
      activeTag = null;
      return;
    }
    if (inVault && vaultTrash) {
      vaultTrash = false;
      selected = null;
      return;
    }
    if (view.kind !== "all") {
      view = { kind: "all" };
      selected = null;
      pane = "list";
    }
  }

  function back() {
    if (narrow) {
      handleMobileBack();
      return;
    }
    if (view.kind === "tasks") pane = "list";
    else if (vaultSettings) {
      vaultSettings = false;
      pane = "list";
    } else closeEditor();
  }

  async function newNote() {
    try {
      editorReturnView = null;
      if (view.kind === "vault") {
        vaultTrash = false;
        vaultSettings = false;
        const id = await api.vaultCreateNote();
        freshlyCreatedNoteIds.add(id);
        await refreshNotes();
        select(id);
        return;
      }
      const folder = view.kind === "folder" ? view.id : "";
      if (view.kind === "trash" || view.kind === "devices" || view.kind === "tasks") view = { kind: "all" };
      const id = await api.createNote(folder);
      freshlyCreatedNoteIds.add(id);
      await refreshNotes();
      openNote(id);
    } catch (e) {
      showError(e);
    }
  }

  async function findAppendTarget(
    result: VoiceResult,
    targetVault: boolean,
  ): Promise<{ id: string; title: string } | null> {
    const st = result.structured;
    if (!st || !st.rule_id || st.append_mode === "always_new") return null;

    if (targetVault) {
      const vRows = (await api.vaultList(null, false).catch(() => [] as NoteRow[])).filter(
        (n) => n.deleted_at == null,
      );
      if (st.append_mode === "append_last") {
        const activeCur = selected && view.kind === "vault" ? vRows.find((n) => n.id === selected) : undefined;
        const prev = lastOpenedVaultNoteId ? vRows.find((n) => n.id === lastOpenedVaultNoteId) : undefined;
        const picked = activeCur ?? prev ?? vRows[0] ?? null;
        return picked ? { id: picked.id, title: picked.title } : null;
      }
      if (st.append_mode === "append_matching") {
        const titleLower = st.title?.trim().toLowerCase() || "";
        const candidates = vRows
          .filter((n) =>
            titleLower
              ? n.title.trim().toLowerCase() === titleLower
              : st.tags.length > 0 && st.tags.every((tg) => (n.tags ?? []).includes(tg)),
          )
          .sort((a, b) => b.updated_at - a.updated_at);
        const match = candidates[0] ?? null;
        return match ? { id: match.id, title: match.title } : null;
      }
      return null;
    }

    const [allRows, checklists] = await Promise.all([
      api.listNotes(null, null, false, true, null).catch(() => [] as NoteRow[]),
      api.listNoteChecklists().catch(() => [] as NoteChecklist[]),
    ]);
    const activeRows = allRows.filter((n) => n.deleted_at == null);
    const activeById = new Map<string, NoteRow>(activeRows.map((n) => [n.id, n]));
    const checklistByNote = new Map<string, NoteChecklist>(checklists.map((c) => [c.note_id, c]));
    const isUnfinishedChecklist = (noteId: string) => {
      const cl = checklistByNote.get(noteId);
      return Boolean(cl && (cl.items.length === 0 || cl.items.some((i) => !i.checked)));
    };

    if (st.append_mode === "append_last") {
      const openCur = selected && view.kind !== "vault" ? activeById.get(selected) : undefined;
      const prevOpen = lastOpenedNoteId ? activeById.get(lastOpenedNoteId) : undefined;
      if (st.action === "checklist" || st.action === "tasks") {
        if (openCur && checklistByNote.has(openCur.id)) {
          return { id: openCur.id, title: openCur.title };
        }
        if (prevOpen && isUnfinishedChecklist(prevOpen.id)) {
          return { id: prevOpen.id, title: prevOpen.title };
        }
        const sortedChecklists = [...checklists].sort((a, b) => b.updated_at - a.updated_at);
        const unfinished = sortedChecklists.find(
          (c) => activeById.has(c.note_id) && isUnfinishedChecklist(c.note_id),
        );
        if (unfinished) {
          return { id: unfinished.note_id, title: unfinished.note_title || activeById.get(unfinished.note_id)!.title };
        }
        const recentChecklist = sortedChecklists.find((c) => activeById.has(c.note_id));
        if (recentChecklist) {
          return {
            id: recentChecklist.note_id,
            title: recentChecklist.note_title || activeById.get(recentChecklist.note_id)!.title,
          };
        }
        const fallback = openCur ?? prevOpen ?? activeRows[0] ?? null;
        return fallback ? { id: fallback.id, title: fallback.title } : null;
      }
      const fallback = openCur ?? prevOpen ?? activeRows[0] ?? null;
      return fallback ? { id: fallback.id, title: fallback.title } : null;
    }

    if (st.append_mode === "append_matching") {
      const titleLower = st.title?.trim().toLowerCase() || "";
      const candidates = activeRows
        .filter((n) =>
          titleLower
            ? n.title.trim().toLowerCase() === titleLower
            : st.tags.length > 0 && st.tags.every((tg) => (n.tags ?? []).includes(tg)),
        )
        .sort((a, b) => b.updated_at - a.updated_at);
      if (st.action === "checklist" || st.action === "tasks") {
        const match = candidates.find((n) => {
          const cl = checklistByNote.get(n.id);
          return !cl || cl.items.length === 0 || cl.items.some((i) => !i.checked);
        });
        return match ? { id: match.id, title: match.title } : null;
      }
      const match = candidates[0] ?? null;
      return match ? { id: match.id, title: match.title } : null;
    }

    return null;
  }

  async function createVoiceTask(result: VoiceResult) {
    try {
      const targetNoteId = activeTasksNoteId;
      const items = result.structured?.items ?? [];
      if (items.length > 0) {
        for (const it of items) {
          const text = it.text.trim();
          if (!text) continue;
          if (targetNoteId) await api.addNoteCheckItem(targetNoteId, text, it.due ?? null);
          else await api.createQuickTask(text, it.due ?? null);
        }
        tasksTick++;
        await refreshTasksCount();
        toast(t("tasks.voiceTasksAdded", { n: items.length }));
        return;
      }
      const text = (result.structured?.cleaned_text || result.text || "").trim();
      if (!text) return;
      if (targetNoteId) await api.addNoteCheckItem(targetNoteId, text, null);
      else await api.createQuickTask(text, null);
      tasksTick++;
      await refreshTasksCount();
      toast(t("tasks.voiceTaskAdded"));
    } catch (e) {
      showError(e);
    }
  }

  async function emptyTrash() {
    try {
      const items = inVault
        ? await api.vaultList(null, true)
        : await api.listNotes(null, null, true, true, null);
      if (items.length === 0) return;
      const ok = await confirmAction({
        title: t("list.emptyTrashTitle"),
        message: t("list.emptyTrashConfirm", { n: items.length }),
        confirmLabel: t("list.emptyTrashBtn"),
        danger: true,
      });
      if (!ok) return;
      const purgedIds = new Set(items.map((n) => n.id));
      await Promise.all(
        items.map((n) => (inVault ? api.vaultPurge(n.id) : api.purgeNote(n.id))),
      );
      if (selected && purgedIds.has(selected)) {
        selected = null;
        if (narrow) pane = "list";
      }
      await refreshNotes();
      refreshTags();
      refreshTasksCount();
      refreshTrashCount();
      toast(t("list.trashEmptied"));
    } catch (e) {
      showError(e);
    }
  }

  async function swipePinNote(id: string, pinned: boolean) {
    try {
      await (inVault ? api.vaultPin(id, pinned) : api.pinNote(id, pinned));
      await refreshNotes();
    } catch (e) {
      showError(e);
    }
  }

  async function swipeDeleteNote(id: string) {
    try {
      await (inVault ? api.vaultDelete(id) : api.deleteNote(id));
      if (selected === id) {
        selected = null;
        if (narrow) pane = "list";
      }
      await refreshNotes();
      refreshTags();
      refreshTasksCount();
      refreshTrashCount();
    } catch (e) {
      showError(e);
    }
  }

  async function swipeRestoreNote(id: string) {
    try {
      await (inVault ? api.vaultRestore(id) : api.restoreNote(id));
      if (selected === id) {
        selected = null;
        if (narrow) pane = "list";
      }
      await refreshNotes();
      refreshTags();
      refreshTasksCount();
      refreshTrashCount();
    } catch (e) {
      showError(e);
    }
  }

  async function swipePurgeNote(id: string) {
    const ok = await confirmAction({
      message: t("editor.purgeConfirm"),
      confirmLabel: t("editor.purge"),
      danger: true,
    });
    if (!ok) return;
    try {
      await (inVault ? api.vaultPurge(id) : api.purgeNote(id));
      if (selected === id) {
        selected = null;
        if (narrow) pane = "list";
      }
      await refreshNotes();
      refreshTags();
      refreshTasksCount();
      refreshTrashCount();
    } catch (e) {
      showError(e);
    }
  }

  async function createVoiceNote(
    result: VoiceResult,
    targetVault: boolean,
    opts?: { silentBackground?: boolean },
  ): Promise<string | null> {
    const silent = Boolean(opts?.silentBackground);
    try {
      editorReturnView = null;
      if (targetVault && !vault?.unlocked) return null;

      const appendTarget = await findAppendTarget(result, targetVault);
      if (appendTarget) {
        if (result.structured?.tags?.length) {
          for (const tag of result.structured.tags) {
            await api.addNoteTag(appendTarget.id, tag, targetVault).catch(() => {});
          }
          refreshTags();
        }
        const editorMounted =
          (!narrow || pane === "editor") &&
          view.kind !== "devices" &&
          !gateShown &&
          !(inVault && vaultSettings);
        if (editorMounted && selected === appendTarget.id && targetVault === (view.kind === "vault")) {
          window.dispatchEvent(
            new CustomEvent("notes-voice-insert", {
              detail: { noteId: appendTarget.id, result, mode: "append" },
            }),
          );
          if (!silent) pane = "editor";
        } else {
          pendingVoiceResult = { id: appendTarget.id, result, mode: "append" };
          if (targetVault) {
            vaultTrash = false;
            vaultSettings = false;
          } else if (
            view.kind === "trash" ||
            view.kind === "devices" ||
            view.kind === "tasks" ||
            view.kind === "vault"
          ) {
            view = { kind: "all" };
            vaultTrash = false;
            vaultSettings = false;
          }
          select(appendTarget.id);
        }
        await refreshNotes();
        refreshTasksCount();
        const noteTitle = appendTarget.title || t("common.untitled");
        const summary =
          (result.structured?.items?.length ?? 0) > 0
            ? t("voice.ruleAppendedItems", { n: result.structured!.items.length, title: noteTitle })
            : t("voice.ruleAppendedNote", { title: noteTitle });
        if (!silent) toast(summary);
        return summary;
      }

      let id: string;
      if (targetVault) {
        vaultTrash = false;
        vaultSettings = false;
        id = await api.vaultCreateNote();
        freshlyCreatedNoteIds.add(id);
      } else {
        let folder = view.kind === "folder" ? view.id : "";
        if (result.structured?.target_folder) {
          const target = result.structured.target_folder.trim();
          const targetLower = target.toLowerCase();
          const matched = folders.find(
            (f) => f.id === target || f.name.trim().toLowerCase() === targetLower,
          );
          if (matched) folder = matched.id;
        }
        if (
          view.kind === "trash" ||
          view.kind === "devices" ||
          view.kind === "tasks" ||
          view.kind === "vault"
        ) {
          view = { kind: "all" };
          vaultTrash = false;
          vaultSettings = false;
        } else if (view.kind === "folder" && folder && folder !== view.id) {
          view = { kind: "folder", id: folder };
        }
        id = await api.createNote(folder);
        freshlyCreatedNoteIds.add(id);
      }

      await api.setNoteSource(id, "voice", targetVault);
      if (result.structured?.tags?.length) {
        for (const tag of result.structured.tags) {
          await api.addNoteTag(id, tag, targetVault).catch(() => {});
        }
        refreshTags();
      }
      pendingVoiceResult = { id, result, mode: "new" };
      await refreshNotes();
      refreshTasksCount();
      select(id);
      const summary = result.structured?.rule_name
        ? result.structured.items.length > 0
          ? t("voice.ruleAppliedItems", {
              name: result.structured.rule_name,
              n: result.structured.items.length,
            })
          : t("voice.ruleApplied", { name: result.structured.rule_name })
        : result.structured?.title?.trim()
          ? t("voice.hudSavedTitle", { title: result.structured.title.trim() })
          : t("voice.hudSaved");
      if (!silent && result.structured?.rule_name) {
        toast(summary);
      }
      return summary;
    } catch (e) {
      if (silent) lastBgFeedback = errorText(e);
      showError(e);
      return null;
    }
  }

  const freshlyCreatedNoteIds = new Set<string>();

  /** Leaving a note that is still empty throws it away instead of cluttering the list. */
  async function leaveNote(id: string, isVault = view.kind === "vault") {
    if (!freshlyCreatedNoteIds.has(id)) return;
    // let in-flight edits reach the core before judging the note empty
    await new Promise((r) => setTimeout(r, 400));
    if (selected === id) return;
    freshlyCreatedNoteIds.delete(id);
    const rows = isVault ? api.vaultList(null, false) : api.listNotes(null, null, false, true, null);
    const row = (await rows.catch(() => [] as NoteRow[])).find((n) => n.id === id);
    if (row && !row.title && !row.snippet && !row.has_attachments && row.deleted_at == null) {
      try {
        await (isVault ? api.vaultPurge(id) : api.purgeNote(id));
        refreshNotes();
        refreshTags();
      } catch {}
    }
  }

  function closeEditor() {
    const prev = selected;
    if (editorReturnView) {
      view = editorReturnView;
      editorReturnView = null;
    }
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
    if (narrow) {
      vaultSettings = true;
      return;
    }
    const prev = selected;
    selected = null;
    if (prev) leaveNote(prev);
    vaultSettings = true;
    pane = "editor";
  }

  function handleFocusedVoiceHotkeyPress() {
    const activeEl = document.activeElement as HTMLElement | null;
    if (
      voiceState.capturingHotkey ||
      (activeEl instanceof HTMLInputElement && activeEl.type === "password") ||
      settingsOpen ||
      confirmState.current ||
      gateShown ||
      voiceState.modelDialogOpen ||
      document.querySelector("dialog[open]")
    ) {
      return;
    }

    if (voiceState.status === "recording") {
      if (prefs.voiceMode === "tap") {
        void stopRecording();
      }
      return;
    }
    if (voiceState.status !== "idle") return;

    const isEditableEditor =
      selected !== null &&
      selectedRow?.deleted_at == null &&
      !vaultTrash &&
      !vaultSettings &&
      (!narrow || pane === "editor") &&
      view.kind !== "devices" &&
      view.kind !== "tasks";

    if (isEditableEditor) {
      const targetNoteId = selected!;
      const targetVault = inVault;
      const onDone = (res: VoiceResult) => {
        window.dispatchEvent(new CustomEvent("notes-voice-insert", { detail: { noteId: targetNoteId, result: res } }));
      };
      if (prefs.voiceMode === "hold") {
        hotkeyHoldActive = true;
        hotkeyHoldDownAt = Date.now();
      }
      void startRecording("editor", targetVault, onDone, { from: "hotkey" }).then((started) => {
        if (!started) hotkeyHoldActive = false;
      });
    } else if (view.kind !== "trash" && !(inVault && vaultTrash)) {
      const targetVault = inVault;
      const onDone = async (res: VoiceResult) => {
        await createVoiceNote(res, targetVault);
      };
      if (prefs.voiceMode === "hold") {
        hotkeyHoldActive = true;
        hotkeyHoldDownAt = Date.now();
      }
      void startRecording("list", targetVault, onDone, { from: "hotkey" }).then((started) => {
        if (!started) hotkeyHoldActive = false;
      });
    }
  }

  function handleFocusedVoiceHotkeyRelease() {
    if (!hotkeyHoldActive || prefs.voiceMode !== "hold") return;
    hotkeyHoldActive = false;
    const heldMs = Date.now() - hotkeyHoldDownAt;
    if (voiceState.status !== "recording") {
      if (heldMs < 250) void cancelRecording();
      return;
    }
    if (heldMs < 250) {
      void cancelRecording();
      toast(t("voice.holdTooShort"));
    } else {
      void stopRecording();
    }
  }

  function handleBackgroundVoiceHotkeyPress() {
    if (voiceState.status === "recording") {
      if (prefs.voiceMode === "tap") {
        void stopRecording();
      }
      return;
    }
    if (voiceState.status !== "idle") return;

    const sid = ++bgHudSessionId;
    clearBgHudTimers();
    bgHudActive = true;
    bgHudOutcome = "pending";
    lastBgFeedback = "";
    bgHoldActive = prefs.voiceMode === "hold";
    bgHoldDownAt = Date.now();
    bgHoldReleasedBeforeReady = false;

    void api.showVoiceHud().catch(() => {});
    emitVoiceHudState({
      status: "recording",
      elapsedMs: 0,
      vault: false,
      mode: prefs.voiceMode,
    });

    const onDone = async (res: VoiceResult) => {
      if (sid === bgHudSessionId) bgHudOutcome = "saving";
      const summary = await createVoiceNote(res, false, { silentBackground: true });
      if (sid !== bgHudSessionId) return;
      if (summary !== null) {
        bgHudOutcome = "done";
        clearInterval(bgHudTickTimer);
        bgHudTickTimer = undefined;
        emitVoiceHudState({ status: "done", message: summary || t("voice.hudSaved") });
        scheduleBgHudHide(1800, sid);
      } else {
        finishBgHudError(lastBgFeedback || t("voice.noSpeechDetected"), 1800);
      }
    };

    void startRecording("list", false, onDone, { from: "hotkey" }).then((started) => {
      if (sid !== bgHudSessionId) return;
      if (!started) {
        bgHoldActive = false;
        if (bgHoldReleasedBeforeReady) {
          finishBgHudImmediate();
        } else {
          finishBgHudError(lastBgFeedback || t("voice.noModelError"), 1800);
        }
        return;
      }
      if (bgHoldReleasedBeforeReady) {
        bgHoldReleasedBeforeReady = false;
        bgHoldActive = false;
        if (Date.now() - bgHoldDownAt < 250) {
          void cancelRecording();
          finishBgHudError(t("voice.holdTooShort"), 1200);
        } else {
          void stopRecording();
        }
      }
    });
  }

  function handleBackgroundVoiceHotkeyRelease() {
    if (!bgHoldActive || prefs.voiceMode !== "hold") return;
    bgHoldActive = false;
    const heldMs = Date.now() - bgHoldDownAt;
    if (voiceState.status !== "recording") {
      bgHoldReleasedBeforeReady = true;
      if (heldMs < 250) void cancelRecording();
      return;
    }
    if (heldMs < 250) {
      void cancelRecording();
      finishBgHudError(t("voice.holdTooShort"), 1200);
    } else {
      void stopRecording();
    }
  }

  function handleGlobalKeydown(e: KeyboardEvent) {
    onActivity();
    if (e.key === "Escape" && voiceState.status === "recording") {
      e.preventDefault();
      void cancelRecording();
      if (bgHudActive) finishBgHudImmediate();
      return;
    }
    if (e.key === "Escape" && (narrow || medium) && drawerOpen && !document.querySelector("dialog[open]")) {
      e.preventDefault();
      closeDrawer();
      return;
    }

    const activeEl = document.activeElement as HTMLElement | null;
    const inPasswordOrDialog =
      (activeEl instanceof HTMLInputElement && activeEl.type === "password") ||
      Boolean(activeEl?.closest("dialog[open]"));

    if (
      !prefs.voiceHotkeyGlobal &&
      !voiceState.capturingHotkey &&
      !inPasswordOrDialog &&
      !settingsOpen &&
      !confirmState.current &&
      !gateShown &&
      !voiceState.modelDialogOpen &&
      !document.querySelector("dialog[open]") &&
      matchesHotkey(e, prefs.voiceHotkey)
    ) {
      e.preventDefault();
      if (e.repeat) return;
      handleFocusedVoiceHotkeyPress();
      return;
    }

    if (
      (e.metaKey || e.ctrlKey) &&
      !e.altKey &&
      e.key.toLowerCase() === "n" &&
      !settingsOpen &&
      !confirmState.current &&
      !gateShown &&
      !document.querySelector("dialog[open]")
    ) {
      e.preventDefault();
      newNote();
    }
  }

  function handleGlobalKeyup(e: KeyboardEvent) {
    if (prefs.voiceHotkeyGlobal) return;
    if (!hotkeyHoldActive || prefs.voiceMode !== "hold") return;
    if (!isHotkeyReleased(e, prefs.voiceHotkey)) return;
    handleFocusedVoiceHotkeyRelease();
  }

  const selectedRow = $derived(notes.find((n) => n.id === selected) ?? null);
  const editorTags = $derived.by<TagCount[]>(() => {
    if (!inVault) return tags;
    const counts = new Map<string, number>();
    for (const n of notes) {
      if (n.deleted_at != null) continue;
      for (const tg of n.tags ?? []) {
        counts.set(tg, (counts.get(tg) ?? 0) + 1);
      }
    }
    return [...counts.entries()]
      .map(([tag, count]) => ({ tag, count }))
      .sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag));
  });
  const title = $derived(
    view.kind === "all"
      ? t("sidebar.allNotes")
      : view.kind === "trash"
        ? t("sidebar.trash")
        : view.kind === "devices"
          ? t("sidebar.devices")
          : view.kind === "tasks"
            ? t("sidebar.tasks")
            : view.kind === "vault"
              ? vaultTrash
                ? t("list.vaultTrash")
                : t("list.vault")
              : (folders.find((f) => view.kind === "folder" && f.id === view.id)?.name ?? t("list.folder")),
  );
</script>

<div class="flex h-full w-full flex-col overflow-hidden">
  <div class="flex min-h-0 flex-1 overflow-hidden">
    {#if !narrow && !medium}
      <Sidebar
        {folders}
        {tags}
        {openTasksCount}
        {trashCount}
        {pairedDevicesCount}
        {onlineDevicesCount}
        {view}
        {activeTag}
        {narrow}
        vaultOpen={vault?.unlocked ?? false}
        hasUpdate={Boolean(updater.available)}
        onselect={selectView}
        onselectTag={selectTag}
        onopenSettings={() => (settingsOpen = true)}
        oncreateFolder={openCreateFolder}
        oneditFolder={openEditFolder}
        onerror={showError}
        onchanged={() => {
          refreshFolders();
          refreshNotes();
          refreshTags();
          refreshTrashCount();
        }}
      />
    {/if}

    {#if view.kind === "tasks"}
      {#if !narrow || pane === "list" || pane === "editor"}
        <TasksView
          {narrow}
          showDrawerToggle={narrow || medium}
          pane={pane === "editor" ? "editor" : "list"}
          tick={tasksTick}
          addTrigger={tasksAddTrigger}
          onactiveNoteChange={(nid) => (activeTasksNoteId = nid)}
          hasUpdate={Boolean(updater.available)}
          onopenSettings={() => (settingsOpen = true)}
          onbackToSidebar={openDrawer}
          onopenDetail={() => {
            pane = "editor";
          }}
          onbackToList={back}
          onopenNote={(noteId, folderId) => {
            editorReturnView = { kind: "tasks" };
            activeTag = null;
            view = folderId ? { kind: "folder", id: folderId } : { kind: "all" };
            select(noteId);
          }}
          onerror={showError}
          oncountsChanged={(c) => (openTasksCount = c)}
        />
      {/if}
    {:else}
      {#if view.kind !== "devices" && !gateShown && (!narrow || pane === "list")}
        <NoteList
          {notes}
          {folders}
          {tags}
          {view}
          {activeTag}
          {title}
          {narrow}
          showDrawerToggle={narrow || medium}
          trash={view.kind === "trash" || (inVault && vaultTrash)}
          hasUpdate={Boolean(updater.available)}
          vault={inVault
            ? {
                onlock: async () => {
                  manualVaultLock = true;
                  try {
                    await api.vaultLock();
                    if (manualVaultLock) vaultLocked();
                  } catch (e) {
                    manualVaultLock = false;
                    showError(e);
                  }
                },
                onsettings: openVaultSettings,
                ontrash: () => {
                  vaultTrash = !vaultTrash;
                  selected = null;
                },
              }
            : undefined}
          bind:query
          {selected}
          onopen={(id) => {
            editorReturnView = null;
            select(id);
          }}
          onnew={newNote}
          onvoice={async (res) => {
            await createVoiceNote(res, inVault);
          }}
          onback={openDrawer}
          onopenDrawer={openDrawer}
          onopenSettings={() => (settingsOpen = true)}
          onselectTag={selectTag}
          onselectFolder={(folderId) => selectView(folderId ? { kind: "folder", id: folderId } : { kind: "all" })}
          onclearTag={() => (activeTag = null)}
          onemptyTrash={emptyTrash}
          onpin={swipePinNote}
          ondelete={swipeDeleteNote}
          onrestore={swipeRestoreNote}
          onpurge={swipePurgeNote}
        />
      {/if}

      {#if !narrow || pane === "editor" || view.kind === "devices" || gateShown}
        <main class="relative flex min-w-0 flex-1 flex-col" style="background: var(--bg)">
          {#if view.kind === "devices"}
            <Devices
              {info}
              {narrow}
              showDrawerToggle={medium}
              onopenDrawer={openDrawer}
              tick={devicesTick}
              onback={back}
              onerror={showError}
            />
          {:else if gateShown && vault}
            <VaultGate
              status={vault}
              {narrow}
              showDrawerToggle={medium}
              hasUpdate={Boolean(updater.available)}
              onopenDrawer={openDrawer}
              onopenSettings={() => (settingsOpen = true)}
              onback={back}
              hold={(on) => (gateHold = on)}
              onopened={async () => {
                await refreshVault();
                if (narrow) {
                  pane = "list";
                }
              }}
            />
          {:else if !narrow && inVault && vaultSettings && vault}
            <VaultSettings status={vault} {narrow} onback={back} onchanged={() => (refreshVault(), refreshNotes())} />
          {:else if selected}
            {#key selected}
              <NoteEditor
                id={selected}
                row={selectedRow}
                {folders}
                allTags={editorTags}
                {narrow}
                {remote}
                vault={inVault}
                vaultStatus={vault}
                pendingVoice={pendingVoiceResult?.id === selected ? pendingVoiceResult.result : null}
                pendingVoiceMode={pendingVoiceResult?.id === selected ? pendingVoiceResult.mode : "new"}
                onconsumePendingVoice={() => (pendingVoiceResult = null)}
                onback={back}
                onerror={showError}
                onchanged={() => {
                  refreshNotes();
                  refreshTags();
                  refreshTasksCount();
                  refreshTrashCount();
                }}
                onopenSettings={() => (settingsOpen = true)}
                oncreateFolder={() => openCreateFolder("")}
                onopenVault={() => selectView({ kind: "vault" })}
                onremoved={() => {
                  if (editorReturnView) {
                    view = editorReturnView;
                    editorReturnView = null;
                  }
                  selected = null;
                  pane = "list";
                  refreshNotes();
                  refreshTags();
                  refreshTasksCount();
                  refreshTrashCount();
                }}
              />
            {/key}
          {:else if !narrow}
            <div class="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
              <FileText size={32} style="color: var(--fg-dim); opacity: 0.6" />
              <div class="flex flex-col gap-1">
                <p class="text-sm font-medium" style="color: var(--fg)">{t("app.emptyPrompt")}</p>
                <p class="text-xs" style="color: var(--fg-dim)">{t("app.emptyHint")}</p>
              </div>
              <button
                type="button"
                class="mt-1 inline-flex items-center gap-1.5 rounded-lg px-3.5 py-2 text-xs font-semibold"
                style="background: var(--accent); color: var(--accent-fg)"
                onclick={newNote}
              >
                + {t("nav.newNote")}
              </button>
            </div>
          {:else}
            <div class="flex flex-1 items-center justify-center text-sm" style="color: var(--fg-dim)">
              {t("app.emptyPrompt")}
            </div>
          {/if}

          {#if !narrow && voiceState.target === "list" && voiceState.status !== "idle"}
            <div class="pointer-events-auto absolute bottom-5 left-1/2 z-30 -translate-x-1/2">
              <VoiceHud narrow={false} />
            </div>
          {/if}
        </main>
      {/if}
    {/if}
  </div>

  {#if showBottomNav}
    <MobileTabBar
      {view}
      {openTasksCount}
      vaultOpen={vault?.unlocked ?? false}
      showFab={!gateShown && view.kind !== "trash" && !(inVault && vaultTrash)}
      voiceActive={voiceState.target === "list" && voiceState.status !== "idle"}
      onselect={selectView}
      onnew={() => {
        if (view.kind === "tasks") tasksAddTrigger++;
        else newNote();
      }}
      onvoice={async (res) => {
        if (view.kind === "tasks") return createVoiceTask(res);
        await createVoiceNote(res, inVault);
      }}
    />
  {/if}
</div>

{#if (narrow || medium) && drawerOpen}
  <div
    class="np-drawer-backdrop"
    class:closing={drawerClosing}
    role="presentation"
    onclick={(e) => {
      if (e.target === e.currentTarget) closeDrawer();
    }}
  >
    <div
      class="np-drawer-panel"
      style={medium && !narrow ? "width: 15rem" : undefined}
      role="dialog"
      aria-modal="true"
      aria-label={narrow ? t("sidebar.folders") : t("app.name")}
    >
      <Sidebar
        {folders}
        {tags}
        {openTasksCount}
        {trashCount}
        {pairedDevicesCount}
        {onlineDevicesCount}
        {view}
        {activeTag}
        {narrow}
        drawer={narrow}
        vaultOpen={vault?.unlocked ?? false}
        hasUpdate={Boolean(updater.available)}
        onselect={(v) => {
          closeDrawer();
          selectView(v);
        }}
        onselectTag={(tg) => {
          closeDrawer();
          selectTag(tg);
        }}
        onopenSettings={() => {
          closeDrawer();
          settingsOpen = true;
        }}
        oncreateFolder={(parentId) => {
          closeDrawer();
          openCreateFolder(parentId);
        }}
        oneditFolder={(folder) => {
          closeDrawer();
          openEditFolder(folder);
        }}
        oncloseDrawer={closeDrawer}
        onerror={showError}
        onchanged={() => {
          refreshFolders();
          refreshNotes();
          refreshTags();
          refreshTrashCount();
        }}
      />
    </div>
  </div>
{/if}

{#if settingsOpen}
  <SettingsModal
    appVersion={info?.version}
    {narrow}
    {folders}
    {info}
    {devicesTick}
    {onlineDevicesCount}
    {pairedDevicesCount}
    subView={settingsSubView}
    onsubViewChange={(v) => (settingsSubView = v)}
    onerror={showError}
    onclose={closeSettings}
  />
{/if}

{#if narrow && inVault && vaultSettings && vault?.unlocked}
  <VaultSettings
    status={vault}
    narrow={true}
    onback={() => (vaultSettings = false)}
    onchanged={() => (refreshVault(), refreshNotes())}
  />
{/if}

<FolderSheet
  open={folderSheetOpen}
  {narrow}
  {folders}
  editing={editingFolder}
  initialParentId={folderInitialParent}
  onclose={() => (folderSheetOpen = false)}
  onsaved={() => {
    folderSheetOpen = false;
    refreshFolders();
    refreshNotes();
  }}
  onerror={showError}
/>

<ConfirmDialog />
<VoiceModelDialog {narrow} />

<svelte:window onkeydown={handleGlobalKeydown} onkeyup={handleGlobalKeyup} onpointerdown={onActivity} />

{#if (updater.available && !updater.dismissedBanner && !settingsOpen) || toastText || error}
  <div
    class="pointer-events-none fixed inset-x-0 z-50 flex flex-col items-center gap-2 px-3"
    style="bottom: calc(0.75rem + {showBottomNav ? '5rem' : '0px'} + var(--safe-bottom));"
  >
    {#if error}
      <div
        class="np-toast-anim pointer-events-auto flex max-w-[90vw] items-center gap-2 rounded-lg px-4 py-2 text-sm shadow-lg"
        style="background: var(--danger-solid); color: var(--danger-fg)"
        role="alert"
      >
        <span class="min-w-0 flex-1">{error}</span>
        <button
          type="button"
          class="shrink-0 rounded p-0.5 opacity-85 hover:opacity-100"
          aria-label={t("common.close")}
          onclick={dismissError}
        >
          <X size={15} />
        </button>
      </div>
    {/if}

    {#if toastText}
      <div
        class="np-toast-anim pointer-events-auto max-w-[90vw] rounded-lg border px-4 py-2 text-sm shadow-lg"
        style="background: var(--bg-elevated); color: var(--fg); border-color: var(--border)"
        role="status"
      >
        {toastText}
      </div>
    {/if}

    {#if updater.available && !updater.dismissedBanner && !settingsOpen}
      <div
        class="np-toast-anim pointer-events-auto flex items-center gap-2.5 rounded-xl border px-3.5 py-2.5 text-sm shadow-lg {narrow
          ? 'w-full'
          : 'self-end max-w-sm'}"
        style="background: var(--bg-elevated); border-color: var(--border); color: var(--fg)"
        role="status"
      >
        <span class="h-2 w-2 shrink-0 rounded-full" style="background: var(--accent)" aria-hidden="true"></span>
        <span class="min-w-0 flex-1 truncate font-medium">
          {t("update.available", { version: updater.available.version })}
        </span>
        <button
          type="button"
          class="shrink-0 rounded-lg px-2.5 py-1 text-xs font-semibold"
          style="background: var(--accent); color: var(--accent-fg)"
          onclick={() => (settingsOpen = true)}
        >
          {t("update.bannerAction")}
        </button>
        <button
          type="button"
          class="shrink-0 rounded-md p-1"
          style="color: var(--fg-dim)"
          title={t("common.close")}
          aria-label={t("common.close")}
          onclick={dismissUpdateBanner}
        >
          <X size={15} />
        </button>
      </div>
    {/if}
  </div>
{/if}
