<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { Selection } from "@tiptap/pm/state";
  import {
    Bold,
    Check,
    ChevronDown,
    ChevronLeft,
    CircleCheck,
    CirclePlus,
    Code,
    ExternalLink,
    Eye,
    EyeOff,
    FileText,
    FolderInput,
    Heading,
    Image as ImageIcon,
    Italic,
    KeyboardOff,
    KeyRound,
    Link as LinkIcon,
    List,
    ListChecks,
    ListOrdered,
    Lock,
    Mic,
    MoreVertical,
    Paperclip,
    Pencil,
    PencilOff,
    Pin,
    PinOff,
    Plus,
    Quote,
    Redo2,
    RotateCcw,
    SquareCode,
    Trash2,
    Undo2,
    Unlink,
    X,
  } from "@lucide/svelte";
  import {
    api,
    b64ToBytes,
    noteOps,
    vaultOps,
    type Folder,
    type NoteRow,
    type TagCount,
    type VaultStatus,
    type VoiceResult,
  } from "../lib/api";
  import {
    addFiles,
    editorCanRedo,
    editorCanUndo,
    editorRedo,
    editorUndo,
    getActiveLinkInfo,
    insertSecret,
    insertVoiceResult,
    openExternalUrl,
    openNote,
    toast,
    type LinkEditInfo,
    type NoteSession,
  } from "../lib/editor";
  import { confirmAction } from "../lib/confirm.svelte";
  import { getFolderColor, getFolderIcon } from "../lib/folderStyle";
  import { t } from "../lib/i18n";
  import { prefs } from "../lib/prefs";
  import { sheetSwipe } from "../lib/sheetSwipe";
  import { createHoldTapHandlers, formatHotkeyDisplay, startRecording, voiceState } from "../lib/voice.svelte";
  import ModalDialog from "./ModalDialog.svelte";
  import VoiceHud from "./VoiceHud.svelte";

  let {
    id,
    row,
    folders,
    allTags = [],
    narrow,
    remote,
    vault = false,
    vaultStatus = null,
    pendingVoice = null,
    pendingVoiceMode = "new",
    onconsumePendingVoice,
    onback,
    onerror,
    onremoved,
    onchanged,
    onopenSettings,
    oncreateFolder,
    onopenVault,
  }: {
    id: string;
    row: NoteRow | null;
    folders: Folder[];
    allTags?: TagCount[];
    narrow: boolean;
    remote: { id: string; data: string; n: number } | null;
    vault?: boolean;
    vaultStatus?: VaultStatus | null;
    pendingVoice?: VoiceResult | null;
    pendingVoiceMode?: "new" | "append";
    onconsumePendingVoice?: () => void;
    onback: () => void;
    onerror: (e: unknown) => void;
    onremoved: () => void;
    onchanged?: () => void;
    onopenSettings?: () => void;
    oncreateFolder?: () => void;
    onopenVault?: () => void;
  } = $props();

  let host: HTMLDivElement;
  let fileInput = $state<HTMLInputElement>()!;
  let photoInput = $state<HTMLInputElement>()!;
  let pdfInput = $state<HTMLInputElement>()!;
  let session = $state<NoteSession | null>(null);
  let loading = $state(true);

  // Mobile floating pill & keyboard tracking state
  let editorFocused = $state(false);
  let viewportKeyboardOpen = $state(false);
  let nativeImeHeight = $state(0);
  let activePillPopover = $state<null | "style" | "lists" | "blocks" | "insert">(null);
  const editorKeyboardOpen = $derived(nativeImeHeight > 40 || viewportKeyboardOpen || editorFocused);
  let focusOutTimer: ReturnType<typeof setTimeout> | undefined;
  let baselineViewportHeight = typeof window !== "undefined" ? window.innerHeight : 0;

  function hideKeyboard() {
    activePillPopover = null;
    editorFocused = false;
    viewportKeyboardOpen = false;
    clearTimeout(focusOutTimer);
    const active = document.activeElement as HTMLElement | null;
    active?.blur?.();
    session?.editor.commands.blur();
  }

  function togglePillPopover(kind: "style" | "lists" | "blocks" | "insert") {
    activePillPopover = activePillPopover === kind ? null : kind;
  }
  // bumps on transactions (coalesced per microtask) so doc-derived counts & active marks refresh cleanly
  let docTick = $state(0);
  let selTick = $state(0);
  let pendingDocTick = false;
  let pendingSelTick = false;
  let tickQueued = false;
  let lastRemote = 0;
  let hideCompleted = $state(prefs.hideCompletedByDefault);
  let checkOnly = $state(false);
  let allCompletedPromptOpen = $state(false);
  let prevAllCompleted: boolean | null = null;
  let allCompletedTimer: ReturnType<typeof setTimeout> | null = null;
  let allCompletedDialogEl: HTMLDialogElement | undefined = $state();
  let keepBtn: HTMLButtonElement | undefined = $state();
  let editorScrollEl: HTMLDivElement | undefined = $state();
  let stickyTitleEl: HTMLButtonElement | undefined = $state();
  let editorScrolled = $state(false);
  let stickyTitleVisible = $state(false);
  let canvasTapStart: { x: number; y: number } | null = null;

  function updateScrollProgress(scrollTop: number) {
    const h1 =
      host?.querySelector<HTMLElement>(".ProseMirror > h1:first-child") ??
      host?.querySelector<HTMLElement>(".ProseMirror > :first-child");
    const h1H = h1?.offsetHeight || 40;
    const outP = Math.max(0, Math.min(1, (scrollTop - 4) / Math.max(24, h1H * 0.65)));
    const inP = Math.max(0, Math.min(1, (scrollTop - h1H * 0.62) / 28));
    stickyTitleEl?.style.setProperty("--title-in", inP.toFixed(3));
    host?.style.setProperty("--title-out", outP.toFixed(3));
    const isScrolled = scrollTop > 24;
    if (isScrolled !== editorScrolled) editorScrolled = isScrolled;
    const isTitleVisible = inP > 0.15;
    if (isTitleVisible !== stickyTitleVisible) stickyTitleVisible = isTitleVisible;
  }

  $effect(() => {
    void id;
    untrack(() => updateScrollProgress(0));
  });

  const stickyTitle = $derived.by(() => {
    void docTick;
    const doc = session?.editor.state.doc;
    if (doc && doc.childCount > 0) {
      const firstText = doc.child(0).textContent.trim();
      if (firstText) return firstText;
    }
    return row?.title?.trim() || "";
  });

  // Link popover state
  let linkPopover = $state<LinkEditInfo | null>(null);
  let linkHref = $state("");
  let linkText = $state("");

  // Move to Vault confirmation modal state
  let vaultModalOpen = $state(false);
  let vaultStatusLive = $state<VaultStatus | null>(null);
  let movingToVault = $state(false);

  // Tag picker & Folder picker state
  let tagPickerOpen = $state(false);
  let tagInput = $state("");
  let tagInputEl = $state<HTMLInputElement | null>(null);
  let folderPickerOpen = $state(false);
  let tagDialogEl: HTMLDialogElement | undefined = $state();
  let folderDialogEl: HTMLDialogElement | undefined = $state();
  let sheetsDestroyed = false;

  const canUndoNow = $derived.by(() => {
    docTick;
    selTick;
    return session ? editorCanUndo(session.editor) : false;
  });
  const canRedoNow = $derived.by(() => {
    docTick;
    selTick;
    return session ? editorCanRedo(session.editor) : false;
  });

  function handleSheetBackdropClick(e: MouseEvent, el: HTMLDialogElement | undefined, closeFn: () => void) {
    if (!el?.open || e.target !== el) return;
    if (e.clientX === 0 && e.clientY === 0 && e.detail === 0) return;
    const rect = el.getBoundingClientRect();
    const inside =
      e.clientX >= rect.left &&
      e.clientX <= rect.right &&
      e.clientY >= rect.top &&
      e.clientY <= rect.bottom;
    if (!inside) closeFn();
  }

  $effect(() => {
    if (!narrow || !folderDialogEl) return;
    if (folderPickerOpen) {
      folderDialogEl.setAttribute("closedby", "any");
      if (!folderDialogEl.open) folderDialogEl.showModal();
    } else if (folderDialogEl.open) {
      folderDialogEl.close();
    }
  });

  $effect(() => {
    if (!narrow || !tagDialogEl) return;
    if (tagPickerOpen) {
      tagDialogEl.setAttribute("closedby", "any");
      if (!tagDialogEl.open) tagDialogEl.showModal();
      const raf = requestAnimationFrame(() => tagInputEl?.focus());
      return () => cancelAnimationFrame(raf);
    } else if (tagDialogEl.open) {
      tagDialogEl.close();
    }
  });

  // Mobile overflow menu state
  let noteMenuEl: HTMLElement | undefined = $state();
  let noteMenuBtn: HTMLButtonElement | undefined = $state();
  let noteMenuOpen = $state(false);
  let noteMenuPos = $state({ top: 52, right: 8 });
  let wasNoteMenuOpenOnPointerDown = false;

  function toggleNoteMenu() {
    if (wasNoteMenuOpenOnPointerDown) {
      wasNoteMenuOpenOnPointerDown = false;
      return;
    }
    if (!noteMenuEl) return;
    if (noteMenuBtn) {
      const rect = noteMenuBtn.getBoundingClientRect();
      noteMenuPos = {
        top: Math.round(rect.bottom + 6),
        right: Math.max(8, Math.round(window.innerWidth - rect.right)),
      };
    }
    noteMenuEl.togglePopover();
  }

  function closeNoteMenu() {
    if (noteMenuEl?.matches(":popover-open")) {
      noteMenuEl.hidePopover();
    }
  }

  const normQuery = $derived(tagInput.trim().replace(/^#+/, "").toLowerCase());

  const tagOptions = $derived.by(() => {
    const attachedSet = new Set(row?.tags ?? []);
    const merged = new Map<string, { tag: string; count: number; attached: boolean }>();
    for (const item of allTags) {
      merged.set(item.tag, {
        tag: item.tag,
        count: item.count,
        attached: attachedSet.has(item.tag),
      });
    }
    for (const tg of attachedSet) {
      if (!merged.has(tg)) {
        merged.set(tg, { tag: tg, count: 1, attached: true });
      }
    }
    return [...merged.values()].sort((a, b) => {
      if (a.attached !== b.attached) return a.attached ? -1 : 1;
      if (a.count !== b.count) return b.count - a.count;
      return a.tag.localeCompare(b.tag);
    });
  });

  const existingSet = $derived(new Set(tagOptions.map((o) => o.tag.toLowerCase())));
  const filteredTags = $derived(
    normQuery ? tagOptions.filter((o) => o.tag.toLowerCase().includes(normQuery)) : tagOptions,
  );
  const canCreateTag = $derived(Boolean(normQuery) && !existingSet.has(normQuery));

  const inTrash = $derived(row?.deleted_at != null);
  const ops = $derived(vault ? vaultOps : noteOps);
  const editorRecording = $derived(voiceState.status === "recording" && voiceState.target === "editor");
  const voiceBusy = $derived(voiceState.status === "transcribing");

  function handleEditorVoiceResult(res: VoiceResult) {
    if (!session || inTrash) return;
    insertVoiceResult(session.editor, res);
  }

  const editorVoiceHandlers = createHoldTapHandlers(
    () => "editor",
    () => vault,
    handleEditorVoiceResult,
  );

  // Build indented folder tree options
  const folderOptions = $derived.by(() => {
    const ids = new Set(folders.map((f) => f.id));
    const byParent = new Map<string, Folder[]>();
    for (const f of folders) {
      const pid = f.parent_id && ids.has(f.parent_id) && f.parent_id !== f.id ? f.parent_id : "";
      const list = byParent.get(pid);
      if (list) list.push(f);
      else byParent.set(pid, [f]);
    }
    const out: { id: string; label: string; folder: Folder; depth: number }[] = [];
    const walk = (pid: string, depth: number, seen: Set<string>) => {
      for (const f of byParent.get(pid) ?? []) {
        if (seen.has(f.id)) continue;
        seen.add(f.id);
        const prefix = depth > 0 ? `${"— ".repeat(depth)}` : "";
        out.push({ id: f.id, label: `${prefix}${f.name}`, folder: f, depth });
        walk(f.id, depth + 1, seen);
      }
    };
    walk("", 0, new Set());
    return out;
  });

  const currentFolder = $derived(
    row?.folder_id ? folders.find((f) => f.id === row.folder_id) ?? null : null,
  );
  const CurrentFolderIcon = $derived(getFolderIcon(currentFolder?.icon));
  const currentFolderColor = $derived(getFolderColor(currentFolder?.color));
  const currentFolderName = $derived(
    currentFolder?.name ?? t("editor.noFolder"),
  );

  // Count total & checked taskItems in live doc in a single pass
  const taskCounts = $derived.by(() => {
    docTick;
    if (!session) return { total: 0, completed: 0 };
    let total = 0;
    let completed = 0;
    session.editor.state.doc.descendants((node) => {
      if (node.type.name === "taskItem") {
        total++;
        if (node.attrs.checked) completed++;
      }
    });
    return { total, completed };
  });
  const totalTasksCount = $derived(taskCounts.total);
  const completedCount = $derived(taskCounts.completed);

  $effect(() => {
    session;
    const el = host?.querySelector(".note-editor");
    if (el) el.classList.toggle("hide-completed-tasks", hideCompleted);
  });

  function openLinkEditor(info: LinkEditInfo) {
    if (inTrash) {
      if (info.href) openExternalUrl(info.href);
      return;
    }
    linkPopover = info;
    linkHref = info.href;
    linkText = info.text;
  }

  const onVoiceInsert = (e: Event) => {
    const detail = (e as CustomEvent<{ noteId: string; result: VoiceResult; mode?: "inline" | "append" }>).detail;
    if (!detail || detail.noteId !== id || !session || inTrash) return;
    insertVoiceResult(session.editor, detail.result, { mode: detail.mode ?? "inline" });
  };

  let mounted = true;

  onMount(() => {
    mounted = true;
    window.addEventListener("notes-voice-insert", onVoiceInsert);

    const onFocusIn = (e: FocusEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest(".note-editor")) {
        clearTimeout(focusOutTimer);
        editorFocused = true;
      }
    };
    const onFocusOut = (e: FocusEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target?.closest(".note-editor")) return;
      clearTimeout(focusOutTimer);
      focusOutTimer = setTimeout(() => {
        const active = document.activeElement as HTMLElement | null;
        if (!active?.closest(".note-editor")) {
          editorFocused = false;
        }
      }, 120);
    };
    const onViewportResize = () => {
      const vv = window.visualViewport;
      if (!vv) return;
      if (vv.height > baselineViewportHeight) baselineViewportHeight = vv.height;
      const delta = Math.max(baselineViewportHeight, window.innerHeight) - vv.height;
      viewportKeyboardOpen = delta > 120;
    };
    const onNativeImeChange = (e: Event) => {
      const next = Number((e as CustomEvent<{ height?: number }>).detail?.height ?? 0) || 0;
      const wasOpen = nativeImeHeight > 0;
      nativeImeHeight = next;
      if (wasOpen && next === 0) {
        editorFocused = false;
        activePillPopover = null;
      } else if (!wasOpen && next > 40) {
        requestAnimationFrame(() => session?.editor.commands.scrollIntoView());
      }
    };
    nativeImeHeight = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--native-ime-bottom")) || 0;
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    window.addEventListener("notes-ime-change", onNativeImeChange);
    window.visualViewport?.addEventListener("resize", onViewportResize);
    window.addEventListener("resize", onViewportResize);
    onViewportResize();

    (async () => {
      try {
        const snap = await ops.snapshot(id);
        if (!mounted) return;
        const nextSession = openNote(host, id, snap, onerror, {
          push: ops.push,
          isVault: vault,
          onLinkClick: openLinkEditor,
        });
        await nextSession.whenReady;
        if (!mounted) {
          nextSession.destroy();
          return;
        }
        session = nextSession;
        session.editor.on("transaction", ({ transaction }) => {
          if (transaction.docChanged) {
            pendingDocTick = true;
            pendingSelTick = true;
          } else if (transaction.selectionSet || transaction.storedMarksSet) {
            pendingSelTick = true;
          } else {
            return;
          }
          if (!tickQueued) {
            tickQueued = true;
            queueMicrotask(() => {
              tickQueued = false;
              if (pendingDocTick) {
                pendingDocTick = false;
                docTick++;
              }
              if (pendingSelTick) {
                pendingSelTick = false;
                selTick++;
              }
            });
          }
        });
        const locked = checkOnly && !inTrash;
        nextSession.setCheckOnly(locked);
        if (nextSession.editor.isEditable !== (!inTrash && !locked)) {
          nextSession.editor.setEditable(!inTrash && !locked);
        }
        if (!row?.title && !inTrash && !locked && !pendingVoice) nextSession.editor.commands.focus("end");
      } catch (e) {
        onerror(e);
      } finally {
        if (mounted) loading = false;
      }
    })();

    return () => {
      mounted = false;
      clearTimeout(focusOutTimer);
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
      window.removeEventListener("notes-ime-change", onNativeImeChange);
      window.visualViewport?.removeEventListener("resize", onViewportResize);
      window.removeEventListener("resize", onViewportResize);
    };
  });
  onDestroy(() => {
    mounted = false;
    sheetsDestroyed = true;
    if (allCompletedTimer) {
      clearTimeout(allCompletedTimer);
      allCompletedTimer = null;
    }
    if (folderDialogEl?.open) folderDialogEl.close();
    if (tagDialogEl?.open) tagDialogEl.close();
    if (allCompletedDialogEl?.open) allCompletedDialogEl.close();
    clearTimeout(focusOutTimer);
    window.removeEventListener("notes-voice-insert", onVoiceInsert);
    session?.destroy();
  });

  $effect(() => {
    if (session && pendingVoice && !inTrash) {
      const res = pendingVoice;
      const mode = pendingVoiceMode;
      onconsumePendingVoice?.();
      insertVoiceResult(session.editor, res, { mode });
    }
  });

  $effect(() => {
    if (remote && remote.id === id && remote.n !== lastRemote && session) {
      lastRemote = remote.n;
      session.importRemote(b64ToBytes(remote.data));
    }
  });
  $effect(() => {
    void id;
    tagPickerOpen = false;
    tagInput = "";
    folderPickerOpen = false;
    activePillPopover = null;
    checkOnly = false;
    hideCompleted = prefs.hideCompletedByDefault;
    allCompletedPromptOpen = false;
    prevAllCompleted = null;
    if (allCompletedTimer) {
      clearTimeout(allCompletedTimer);
      allCompletedTimer = null;
    }
    closeNoteMenu();
  });
  $effect(() => {
    if (!session) return;
    if (inTrash && checkOnly) {
      checkOnly = false;
    }
    const locked = checkOnly && !inTrash;
    session.setCheckOnly(locked);
    const editable = !inTrash && !locked;
    if (session.editor.isEditable !== editable) {
      session.editor.setEditable(editable);
    }
    if (locked) {
      const active = document.activeElement as HTMLElement | null;
      if (active?.closest(".note-editor")) {
        active.blur();
      }
      activePillPopover = null;
    }
  });
  $effect(() => {
    if (loading || !session || inTrash) {
      if (allCompletedTimer) {
        clearTimeout(allCompletedTimer);
        allCompletedTimer = null;
      }
      if (inTrash) allCompletedPromptOpen = false;
      return;
    }
    const allDone = totalTasksCount > 0 && completedCount === totalTasksCount;
    if (prevAllCompleted === null) {
      prevAllCompleted = allDone;
      return;
    }
    if (!prevAllCompleted && allDone && prefs.suggestTrashCompletedList) {
      if (allCompletedTimer) clearTimeout(allCompletedTimer);
      allCompletedTimer = setTimeout(() => {
        allCompletedTimer = null;
        if (!sheetsDestroyed && !inTrash && totalTasksCount > 0 && completedCount === totalTasksCount) {
          allCompletedPromptOpen = true;
        }
      }, 350);
    } else if (!allDone) {
      if (allCompletedTimer) {
        clearTimeout(allCompletedTimer);
        allCompletedTimer = null;
      }
      allCompletedPromptOpen = false;
    }
    prevAllCompleted = allDone;
  });
  $effect(() => {
    if (!allCompletedDialogEl) return;
    if (allCompletedPromptOpen) {
      allCompletedDialogEl.setAttribute("closedby", "closerequest");
      if (!allCompletedDialogEl.open) allCompletedDialogEl.showModal();
      queueMicrotask(() => {
        if (allCompletedPromptOpen && keepBtn?.isConnected) keepBtn.focus();
      });
    } else if (allCompletedDialogEl.open) {
      allCompletedDialogEl.close();
    }
  });

  const is = (name: string, attrs?: Record<string, unknown>) => {
    selTick;
    return session?.editor.isActive(name, attrs) ?? false;
  };

  function handleCanvasPointerDown(e: PointerEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest(".note-editor, button, a, input, select, textarea, dialog, .editor-status-bar")) {
      canvasTapStart = null;
      return;
    }
    canvasTapStart = { x: e.clientX, y: e.clientY };
  }

  function handleCanvasClick(e: MouseEvent) {
    const start = canvasTapStart;
    canvasTapStart = null;
    if (!start || !session || inTrash || checkOnly) return;
    if (Math.hypot(e.clientX - start.x, e.clientY - start.y) > 8) return;

    const editorEl = host?.querySelector(".note-editor") as HTMLElement | null;
    if (!editorEl) return;
    const rect = editorEl.getBoundingClientRect();
    const view = session.editor.view;
    const clampedX = Math.max(rect.left + 4, Math.min(e.clientX, Math.max(rect.left + 4, rect.right - 4)));
    const hit = e.clientY >= rect.bottom - 4 ? null : view.posAtCoords({ left: clampedX, top: e.clientY });
    const sel = hit
      ? Selection.near(view.state.doc.resolve(hit.pos))
      : Selection.atEnd(view.state.doc);
    const domSel = window.getSelection();
    if (domSel && !domSel.isCollapsed) {
      domSel.removeAllRanges();
    }
    view.dispatch(view.state.tr.setSelection(sel));
    view.focus();
  }
  const chain = () => session!.editor.chain().focus();

  async function pickFiles(e: Event) {
    const input = e.target as HTMLInputElement;
    const files = input.files;
    if (files?.length && session) await addFiles(session.editor, files).catch(onerror);
    if (input) input.value = "";
  }

  async function run(f: () => Promise<unknown>, removed = false) {
    try {
      await f();
      if (removed) onremoved();
      else onchanged?.();
    } catch (e) {
      onerror(e);
    }
  }

  function applyLink() {
    if (!session || !linkPopover) return;
    let url = linkHref.trim();
    if (!url) {
      removeLink();
      return;
    }
    if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(url) && !url.startsWith("/") && !url.startsWith("#")) {
      url = `https://${url}`;
    }
    const text = linkText.trim() || url;
    const { from, to, hasMark } = linkPopover;
    const ed = session.editor;

    if (from === to && !hasMark) {
      ed.chain()
        .focus()
        .insertContentAt(from, {
          type: "text",
          text,
          marks: [{ type: "link", attrs: { href: url } }],
        })
        .run();
    } else if (text !== linkPopover.text) {
      ed.chain()
        .focus()
        .setTextSelection({ from, to })
        .insertContent({
          type: "text",
          text,
          marks: [{ type: "link", attrs: { href: url } }],
        })
        .run();
    } else {
      ed.chain().focus().setTextSelection({ from, to }).setLink({ href: url }).run();
    }
    linkPopover = null;
  }

  function removeLink() {
    if (!session || !linkPopover) return;
    const { from, to } = linkPopover;
    session.editor.chain().focus().setTextSelection({ from, to }).unsetLink().run();
    linkPopover = null;
  }

  async function openMoveToVaultModal() {
    vaultStatusLive = vaultStatus ?? (await api.vaultStatus().catch(() => null));
    vaultModalOpen = true;
  }

  async function confirmMoveToVault() {
    movingToVault = true;
    try {
      await api.moveNoteToVault(id);
      vaultModalOpen = false;
      toast(t("editor.movedToVault"));
      onremoved();
    } catch (e) {
      onerror(e);
    } finally {
      movingToVault = false;
    }
  }

  async function addTag(raw: string) {
    const clean = raw.trim().replace(/^#+/, "");
    if (!clean) return;
    try {
      await api.addNoteTag(id, clean, vault);
      onchanged?.();
    } catch (e) {
      onerror(e);
    }
  }

  async function removeTag(tag: string) {
    try {
      await api.removeNoteTag(id, tag, vault);
      onchanged?.();
    } catch (e) {
      onerror(e);
    }
  }

  async function createTagFromQuery() {
    if (!normQuery) return;
    const next = normQuery;
    tagInput = "";
    await addTag(next);
    tagInputEl?.focus();
  }

  async function handleTagInputEnter() {
    if (!normQuery) return;
    if (canCreateTag) {
      await createTagFromQuery();
      return;
    }
    const exact = tagOptions.find((o) => o.tag.toLowerCase() === normQuery);
    if (exact) {
      tagInput = "";
      if (!exact.attached) await addTag(exact.tag);
      tagInputEl?.focus();
    }
  }

  async function toggleTagOption(item: { tag: string; attached: boolean }) {
    if (item.attached) await removeTag(item.tag);
    else await addTag(item.tag);
  }

  function closeTagPicker() {
    tagPickerOpen = false;
    tagInput = "";
  }

  function clampPopover(el: HTMLElement) {
    const adjust = () => {
      const anchor = el.parentElement;
      if (!anchor) return;
      const vv = window.visualViewport;
      const vvLeft = vv?.offsetLeft ?? 0;
      const vvTop = vv?.offsetTop ?? 0;
      const vvW = vv?.width ?? window.innerWidth;
      const vvH = vv?.height ?? window.innerHeight;
      const pad = 8;

      el.style.left = "0px";
      el.style.right = "auto";
      el.style.top = "auto";
      el.style.bottom = "calc(100% + 6px)";
      el.style.maxHeight = "";

      const aRect = anchor.getBoundingClientRect();
      const popW = el.offsetWidth;
      const popH = el.offsetHeight;

      const minLeft = vvLeft + pad;
      const maxLeft = Math.max(minLeft, vvLeft + vvW - popW - pad);
      const targetLeft = Math.max(minLeft, Math.min(aRect.left, maxLeft));
      el.style.left = `${Math.round(targetLeft - aRect.left)}px`;

      const spaceAbove = aRect.top - (vvTop + pad) - 6;
      const spaceBelow = vvTop + vvH - pad - aRect.bottom - 6;
      if (popH > spaceAbove && spaceBelow > spaceAbove) {
        el.style.bottom = "auto";
        el.style.top = "calc(100% + 6px)";
        if (spaceBelow < popH) {
          el.style.maxHeight = `${Math.max(120, Math.floor(spaceBelow))}px`;
        }
      } else if (popH > spaceAbove) {
        el.style.maxHeight = `${Math.max(120, Math.floor(spaceAbove))}px`;
      }

      const rectAfter = el.getBoundingClientRect();
      if (rectAfter.top < vvTop + pad) {
        el.style.bottom = "auto";
        el.style.top = `${Math.round(vvTop + pad - aRect.top)}px`;
      }
      const rectAfter2 = el.getBoundingClientRect();
      const bottomOverflow = rectAfter2.bottom - (vvTop + vvH - pad);
      if (bottomOverflow > 0) {
        el.style.bottom = "auto";
        el.style.top = `${Math.round(rectAfter2.top - bottomOverflow - aRect.top)}px`;
      }
    };

    adjust();
    window.addEventListener("resize", adjust);
    window.visualViewport?.addEventListener("resize", adjust);
    window.visualViewport?.addEventListener("scroll", adjust);
    return {
      destroy() {
        window.removeEventListener("resize", adjust);
        window.visualViewport?.removeEventListener("resize", adjust);
        window.visualViewport?.removeEventListener("scroll", adjust);
      },
    };
  }

  const focusEl = (el: HTMLInputElement) => el.focus();
</script>

<svelte:window
  onpointerdown={(e) => {
    const target = e.target as HTMLElement | null;
    if (!narrow && tagPickerOpen && !target?.closest(".tag-picker-anchor")) closeTagPicker();
    if (activePillPopover && !target?.closest(".mobile-pill-anchor")) activePillPopover = null;
  }}
  onkeydown={(e) => {
    if (tagPickerOpen && e.key === "Escape") {
      e.preventDefault();
      closeTagPicker();
    } else if (activePillPopover && e.key === "Escape") {
      e.preventDefault();
      activePillPopover = null;
    }
  }}
/>

{#snippet formattingButtons(btnClass: string)}
  <button
    type="button"
    class={btnClass}
    class:on={is("heading")}
    aria-pressed={is("heading")}
    aria-label={t("editor.heading")}
    title={t("editor.heading")}
    onclick={() => chain().toggleHeading({ level: 2 }).run()}><Heading size={17} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("bold")}
    aria-pressed={is("bold")}
    aria-label={t("editor.bold")}
    title={t("editor.bold")}
    onclick={() => chain().toggleBold().run()}><Bold size={16} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("italic")}
    aria-pressed={is("italic")}
    aria-label={t("editor.italic")}
    title={t("editor.italic")}
    onclick={() => chain().toggleItalic().run()}><Italic size={16} /></button
  >
  <span class="sep shrink-0"></span>
  <button
    type="button"
    class={btnClass}
    class:on={is("bulletList")}
    aria-pressed={is("bulletList")}
    aria-label={t("editor.bulletList")}
    title={t("editor.bulletList")}
    onclick={() => chain().toggleBulletList().run()}><List size={17} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("orderedList")}
    aria-pressed={is("orderedList")}
    aria-label={t("editor.orderedList")}
    title={t("editor.orderedList")}
    onclick={() => chain().toggleOrderedList().run()}><ListOrdered size={17} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("taskList")}
    aria-pressed={is("taskList")}
    aria-label={t("editor.taskList")}
    title={t("editor.taskList")}
    onclick={() => chain().toggleTaskList().run()}><ListChecks size={17} /></button
  >
  <span class="sep shrink-0"></span>
  <button
    type="button"
    class={btnClass}
    class:on={is("link")}
    aria-pressed={is("link")}
    aria-label={t("editor.link")}
    title={t("editor.link")}
    onclick={() => session && openLinkEditor(getActiveLinkInfo(session.editor))}><LinkIcon size={16} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("blockquote")}
    aria-pressed={is("blockquote")}
    aria-label={t("editor.quote")}
    title={t("editor.quote")}
    onclick={() => chain().toggleBlockquote().run()}><Quote size={16} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("code")}
    aria-pressed={is("code")}
    aria-label={t("editor.inlineCode")}
    title={t("editor.inlineCode")}
    onclick={() => chain().toggleCode().run()}><Code size={16} /></button
  >
  <button
    type="button"
    class={btnClass}
    class:on={is("codeBlock")}
    aria-pressed={is("codeBlock")}
    aria-label={t("editor.codeBlock")}
    title={t("editor.codeBlock")}
    onclick={() => chain().toggleCodeBlock().run()}><SquareCode size={16} /></button
  >
  <span class="sep shrink-0"></span>
  {#if vault}
    <button
      type="button"
      class={btnClass}
      aria-label={t("editor.secret")}
      title={t("editor.secret")}
      onclick={() => session && insertSecret(session.editor)}><KeyRound size={17} /></button
    >
  {/if}
  <button
    type="button"
    class={btnClass}
    aria-label={t("editor.attach")}
    title={t("editor.attach")}
    onclick={() => fileInput?.click()}><Paperclip size={17} /></button
  >
{/snippet}

<div class="safe-top relative flex h-full min-h-0 flex-col">
  <input bind:this={fileInput} type="file" multiple hidden onchange={pickFiles} />
  <input bind:this={photoInput} type="file" accept="image/*" multiple hidden onchange={pickFiles} />
  <input bind:this={pdfInput} type="file" accept="application/pdf,.pdf" multiple hidden onchange={pickFiles} />

  {#if narrow}
    <div
      class="flex shrink-0 items-center justify-between gap-2 px-3 pt-2 pb-2"
      class:np-sticky-blur={editorScrolled}
      style="background: var(--np-blur-grad-editor);"
    >
      <button
        type="button"
        class="np-circle-btn"
        aria-label={t("common.back")}
        title={t("common.back")}
        onclick={onback}
      >
        <ChevronLeft size={20} />
      </button>

      <button
        bind:this={stickyTitleEl}
        type="button"
        class="editor-sticky-title"
        class:visible={stickyTitleVisible && Boolean(stickyTitle)}
        tabindex={stickyTitleVisible && stickyTitle ? 0 : -1}
        aria-hidden={!(stickyTitleVisible && stickyTitle)}
        onclick={() => editorScrollEl?.scrollTo({ top: 0, behavior: "smooth" })}
      >
        {stickyTitle}
      </button>

      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div
        class="flex shrink-0 items-center gap-1.5"
        onmousedown={(e) => {
          if ((e.target as HTMLElement).closest("button")) e.preventDefault();
        }}
      >
        {#if !inTrash && !checkOnly && editorKeyboardOpen}
          <div class="editor-ur-capsule" role="group" aria-label={t("editor.toolbar")}>
            <button
              type="button"
              class="editor-ur-btn"
              disabled={!canUndoNow}
              aria-label={t("editor.undo")}
              title={t("editor.undo")}
              onclick={() => session && editorUndo(session.editor)}
            >
              <Undo2 size={16} />
            </button>
            <button
              type="button"
              class="editor-ur-btn"
              disabled={!canRedoNow}
              aria-label={t("editor.redo")}
              title={t("editor.redo")}
              onclick={() => session && editorRedo(session.editor)}
            >
              <Redo2 size={16} />
            </button>
          </div>
        {/if}

        {#if totalTasksCount > 0 && !inTrash}
          <button
            type="button"
            class="np-circle-btn"
            class:check-only-active={checkOnly}
            aria-pressed={checkOnly}
            aria-label={checkOnly ? t("editor.editMode") : t("editor.checkOnlyMode")}
            title={checkOnly ? t("editor.editMode") : t("editor.checkOnlyMode")}
            onclick={() => (checkOnly = !checkOnly)}
          >
            {#if checkOnly}
              <PencilOff size={18} />
            {:else}
              <Pencil size={18} />
            {/if}
          </button>
        {/if}

        {#if inTrash || row}
          <button
            bind:this={noteMenuBtn}
            type="button"
            class="np-circle-btn"
            aria-label={t("nav.moreActions")}
            title={t("nav.moreActions")}
            aria-haspopup="menu"
            aria-expanded={noteMenuOpen}
            aria-controls="note-more-menu"
            onpointerdown={() => {
              wasNoteMenuOpenOnPointerDown = noteMenuOpen;
            }}
            onclick={toggleNoteMenu}
          >
            <MoreVertical size={18} />
          </button>
        {:else}
          <span class="w-10 shrink-0" aria-hidden="true"></span>
        {/if}
      </div>

      {#if inTrash || row}
        <div
          bind:this={noteMenuEl}
          id="note-more-menu"
          popover="auto"
          role="menu"
          aria-label={t("nav.moreActions")}
          class="np-popover note-more-menu"
          style="top: {noteMenuPos.top}px; right: {noteMenuPos.right}px"
          ontoggle={(e) => (noteMenuOpen = (e as ToggleEvent).newState === "open")}
        >
          {#if inTrash}
            <button
              type="button"
              role="menuitem"
              class="note-menu-item"
              onclick={() => {
                closeNoteMenu();
                run(() => ops.restore(id));
              }}
            >
              <RotateCcw size={16} />
              <span>{t("editor.restore")}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              class="note-menu-item"
              style="color: var(--danger)"
              onclick={async () => {
                closeNoteMenu();
                if (
                  await confirmAction({
                    message: t("editor.purgeConfirm"),
                    confirmLabel: t("editor.purge"),
                    danger: true,
                  })
                ) {
                  run(() => ops.purge(id), true);
                }
              }}
            >
              <Trash2 size={16} />
              <span>{t("editor.purge")}</span>
            </button>
          {:else if row}
            {#if !vault}
              <button
                type="button"
                role="menuitem"
                class="note-menu-item"
                onclick={() => {
                  closeNoteMenu();
                  folderPickerOpen = true;
                }}
              >
                <FolderInput size={16} />
                <span>{t("editor.moveToFolder")}</span>
              </button>
              <button
                type="button"
                role="menuitem"
                class="note-menu-item"
                onclick={() => {
                  closeNoteMenu();
                  openMoveToVaultModal();
                }}
              >
                <Lock size={16} />
                <span>{t("editor.moveToVault")}</span>
              </button>
            {/if}
            <button
              type="button"
              role="menuitem"
              class="note-menu-item"
              onclick={() => {
                closeNoteMenu();
                run(() => ops.pin(id, !row!.pinned));
              }}
            >
              {#if row.pinned}<PinOff size={16} />{:else}<Pin size={16} />{/if}
              <span>{row.pinned ? t("editor.unpin") : t("editor.pin")}</span>
            </button>
            <button
              type="button"
              role="menuitem"
              class="note-menu-item"
              style="color: var(--danger)"
              onclick={() => {
                closeNoteMenu();
                run(() => ops.remove(id), true);
              }}
            >
              <Trash2 size={16} />
              <span>{t("editor.toTrash")}</span>
            </button>
          {/if}
        </div>
      {/if}
    </div>
  {:else}
    <!-- keep focus (and the caret) in the editor when a toolbar button is pressed -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="toolbar flex h-12 shrink-0 items-center gap-0.5 border-b px-2"
      style="border-color: var(--border)"
      role="toolbar"
      tabindex="-1"
      aria-label={t("editor.toolbar")}
      onmousedown={(e) => {
        if ((e.target as HTMLElement).closest("button")) e.preventDefault();
      }}
    >
      {#if !inTrash}
        {@render formattingButtons("tb shrink-0")}
        <span class="sep shrink-0"></span>
        <button
          type="button"
          class="mic-toolbar-btn shrink-0"
          class:recording={editorRecording}
          disabled={voiceBusy}
          aria-label={t("voice.dictateLabel")}
          title={t("voice.dictateTooltip", { hotkey: formatHotkeyDisplay(prefs.voiceHotkey) })}
          {...editorVoiceHandlers}
        >
          <Mic size={15} />
          <span class="hidden lg:inline">{t("voice.dictateLabel")}</span>
          <kbd class="voice-kbd hidden xl:inline-flex">{formatHotkeyDisplay(prefs.voiceHotkey)}</kbd>
        </button>
      {/if}
      <div class="flex-1"></div>
      {#if inTrash}
        <button
          type="button"
          class="tb shrink-0 text-sm"
          aria-label={t("editor.restore")}
          title={t("editor.restore")}
          onclick={() => run(() => ops.restore(id))}
        >
          <RotateCcw size={16} /> <span class="ml-1">{t("editor.restore")}</span>
        </button>
        <button
          type="button"
          class="tb shrink-0 text-sm"
          style="color: var(--danger)"
          aria-label={t("editor.purge")}
          title={t("editor.purge")}
          onclick={async () => {
            if (await confirmAction({ message: t("editor.purgeConfirm"), confirmLabel: t("editor.purge"), danger: true })) {
              run(() => ops.purge(id), true);
            }
          }}
        >
          <Trash2 size={16} />
        </button>
      {:else if row}
        {#if totalTasksCount > 0 && !inTrash}
          <button
            type="button"
            class="check-only-desk-btn mr-0.5 shrink-0"
            class:active={checkOnly}
            aria-pressed={checkOnly}
            aria-label={checkOnly ? t("editor.editMode") : t("editor.checkOnlyMode")}
            title={checkOnly ? t("editor.editMode") : t("editor.checkOnlyMode")}
            onclick={() => (checkOnly = !checkOnly)}
          >
            {#if checkOnly}
              <PencilOff size={16} />
            {:else}
              <Pencil size={16} />
            {/if}
          </button>
        {/if}
        {#if !vault}
          <label class="tb relative shrink-0" title={t("editor.moveToFolder")}>
            <FolderInput size={17} />
            <select
              class="absolute inset-0 cursor-pointer opacity-0"
              aria-label={t("editor.moveToFolder")}
              value={row.folder_id}
              onchange={(e) => run(() => api.moveNote(id, (e.target as HTMLSelectElement).value))}
            >
              <option value="">{t("editor.noFolder")}</option>
              {#each folderOptions as f (f.id)}<option value={f.id}>{f.label}</option>{/each}
            </select>
          </label>
          <button
            type="button"
            class="tb shrink-0"
            aria-label={t("editor.moveToVault")}
            title={t("editor.moveToVault")}
            onclick={openMoveToVaultModal}
          >
            <Lock size={16} />
          </button>
        {/if}
        <button
          type="button"
          class="tb shrink-0"
          class:on={row.pinned}
          aria-pressed={row.pinned}
          aria-label={row.pinned ? t("editor.unpin") : t("editor.pin")}
          title={row.pinned ? t("editor.unpin") : t("editor.pin")}
          onclick={() => run(() => ops.pin(id, !row!.pinned))}
        >
          {#if row.pinned}<PinOff size={17} />{:else}<Pin size={17} />{/if}
        </button>
        <button
          type="button"
          class="tb shrink-0"
          aria-label={t("editor.toTrash")}
          title={t("editor.toTrash")}
          onclick={() => run(() => ops.remove(id), true)}><Trash2 size={17} /></button
        >
      {/if}
    </div>
  {/if}

  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    bind:this={editorScrollEl}
    class="min-h-0 flex-1 overflow-y-auto"
    style={narrow && !inTrash && editorKeyboardOpen
      ? "margin-bottom: calc(max(var(--safe-bottom), var(--ime-bottom, 0px)) + 76px);"
      : undefined}
    onscroll={(e) => {
      updateScrollProgress(e.currentTarget.scrollTop);
    }}
    onpointerdown={handleCanvasPointerDown}
    onclick={handleCanvasClick}
  >
    <div
      class="mx-auto max-w-[72ch] px-6 pt-4 sm:px-10"
      style={narrow && !inTrash
        ? editorKeyboardOpen && !checkOnly
          ? "padding-bottom: 24px;"
          : checkOnly
            ? "padding-bottom: calc(var(--safe-bottom) + 32px);"
            : "padding-bottom: calc(var(--safe-bottom) + 96px);"
        : undefined}
    >
      {#if row && (inTrash || completedCount > 0)}
        <div class="editor-status-bar mb-2 flex items-center justify-center gap-3 text-xs" style="color: var(--fg-dim)">
          {#if inTrash}<span>{t("editor.inTrash")}</span>{/if}
          {#if completedCount > 0}
            <button
              type="button"
              class="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] transition"
              style="border-color: var(--border); background: var(--bg-list); color: var(--fg-dim)"
              onclick={() => (hideCompleted = !hideCompleted)}
            >
              {#if hideCompleted}<Eye size={11} />{:else}<EyeOff size={11} />{/if}
              <span>{t("editor.completedCount", { n: completedCount })}</span>
              <span class="font-medium" style="color: var(--accent-strong)"
                >· {hideCompleted ? t("editor.showCompleted") : t("editor.hideCompleted")}</span
              >
            </button>
          {/if}
        </div>
      {/if}
      <div class="relative">
        {#if loading}
          <div
            class="pointer-events-none absolute inset-x-0 top-0 text-sm"
            style="color: var(--fg-dim)"
            role="status"
          >
            {t("common.loading")}
          </div>
        {/if}
        <div bind:this={host} class:mobile-title-glide={narrow}></div>
      </div>
    </div>
  </div>

  <!-- Footer: Folder chip + Tags + Aa Settings button -->
  {#if (!narrow || !editorKeyboardOpen) && ((!vault && row) || (row && !inTrash) || (!narrow && onopenSettings))}
    <footer
      class="{narrow && !inTrash && !checkOnly ? 'pb-[calc(5.25rem+var(--safe-bottom))]' : 'safe-bottom'} flex flex-wrap items-center gap-2 border-t px-4 pt-2 text-xs"
      style="border-color: var(--border); background: var(--bg-list)"
    >
      {#if !vault && row}
        {#if narrow && !inTrash}
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 transition-transform active:scale-[0.97]"
            style="border-color: var(--border); background: var(--bg); color: var(--fg-dim)"
            aria-label={t("editor.moveToFolder")}
            onclick={() => (folderPickerOpen = true)}
          >
            <CurrentFolderIcon size={12} style="color: {currentFolderColor}" />
            <span class="max-w-[140px] truncate">{currentFolderName}</span>
            <ChevronDown size={11} class="opacity-70" />
          </button>
        {:else}
          <span
            class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5"
            style="border-color: var(--border); background: var(--bg); color: var(--fg-dim)"
          >
            <CurrentFolderIcon size={12} style="color: {currentFolderColor}" />
            <span class="max-w-[140px] truncate">{currentFolderName}</span>
          </span>
        {/if}
      {/if}

      {#if row && !inTrash}
        <div class="flex flex-1 flex-wrap items-center gap-1.5">
          {#each row.tags ?? [] as tg (tg)}
            <span
              class="inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 font-medium"
              style="background: var(--accent-soft); color: var(--accent-strong)"
            >
              <span>#{tg}</span>
              <button
                type="button"
                class="tag-remove-btn opacity-70 hover:opacity-100"
                aria-label={t("editor.removeTag", { tag: tg })}
                title={t("editor.removeTag", { tag: tg })}
                onclick={() => removeTag(tg)}
              >
                <X size={11} />
              </button>
            </span>
          {/each}
          <div class="tag-picker-anchor relative">
            <button
              type="button"
              class="inline-flex items-center gap-0.5 rounded-full border px-2 py-0.5 hover:opacity-90"
              style="border-color: var(--border); color: var(--fg-dim); background: var(--bg)"
              aria-expanded={tagPickerOpen}
              onclick={() => {
                if (tagPickerOpen) closeTagPicker();
                else {
                  tagInput = "";
                  tagPickerOpen = true;
                }
              }}
            >
              <Plus size={11} />
              <span>{t("editor.addTag").replace(/^\+\s*/, "")}</span>
            </button>

            {#if !narrow && tagPickerOpen}
              <div
                class="tag-picker-popover flex flex-col rounded-xl border p-1.5 shadow-xl"
                style="position: absolute; bottom: calc(100% + 6px); left: 0; z-index: 40; width: 236px; max-width: calc(100vw - 16px); background: var(--bg-elevated); border-color: var(--border)"
                role="dialog"
                use:clampPopover
              >
                <input
                  bind:this={tagInputEl}
                  class="mb-1.5 w-full shrink-0 rounded-lg border px-2.5 py-1 text-xs outline-none"
                  style="border-color: var(--border); background: var(--bg); color: var(--fg)"
                  placeholder={t("editor.tagSearchPlaceholder")}
                  bind:value={tagInput}
                  use:focusEl
                  onkeydown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      handleTagInputEnter();
                    }
                    if (e.key === "Escape") {
                      e.preventDefault();
                      e.stopPropagation();
                      closeTagPicker();
                    }
                  }}
                />

                <div class="flex min-h-0 max-h-52 flex-1 flex-col gap-0.5 overflow-y-auto">
                  {#if canCreateTag}
                    <button
                      type="button"
                      class="tag-opt flex w-full items-center gap-1.5 rounded-lg px-2 py-1.5 text-left text-xs font-medium"
                      style="color: var(--accent-strong)"
                      onclick={createTagFromQuery}
                    >
                      <Plus size={12} class="shrink-0" />
                      <span class="truncate">{t("editor.createTagPrompt", { tag: normQuery })}</span>
                    </button>
                  {/if}

                  {#each filteredTags as item (item.tag)}
                    <button
                      type="button"
                      class="tag-opt flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-xs"
                      class:attached={item.attached}
                      onclick={() => toggleTagOption(item)}
                    >
                      <span class="inline-flex w-3.5 shrink-0 items-center justify-center" style="color: var(--accent-strong)">
                        {#if item.attached}
                          <Check size={13} />
                        {/if}
                      </span>
                      <span class="min-w-0 flex-1 truncate">#{item.tag}</span>
                      <span class="shrink-0 text-[11px] tabular-nums" style="color: var(--fg-dim)">{item.count}</span>
                    </button>
                  {/each}

                  {#if !canCreateTag && filteredTags.length === 0}
                    <div class="px-2 py-2 text-center text-xs" style="color: var(--fg-dim)">
                      {normQuery ? t("editor.noMatchingTags") : t("editor.noTagsYet")}
                    </div>
                  {/if}
                </div>
              </div>
            {/if}
          </div>
        </div>
      {:else}
        <div class="flex-1"></div>
      {/if}

      {#if !narrow && onopenSettings}
        <button
          type="button"
          class="rounded-md border px-2 py-0.5 font-serif text-xs font-semibold hover:opacity-90"
          style="border-color: var(--border); background: var(--bg); color: var(--fg)"
          aria-label={t("sidebar.settings")}
          title={t("editor.appearance")}
          onclick={onopenSettings}
        >
          Aa
        </button>
      {/if}
    </footer>
  {/if}

  {#if !narrow && !inTrash && voiceState.target === "editor" && voiceState.status !== "idle"}
    <div class="desk-hud-anchor">
      <VoiceHud variant="floating" narrow={false} />
    </div>
  {/if}

  {#if narrow && !inTrash}
    {@const editorVoiceActive = voiceState.target === "editor" && voiceState.status !== "idle"}
    {@const pillHidden = checkOnly && !editorVoiceActive}
    <!-- Floating frosted pill + anchored popovers + in-place VoiceHud -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="mobile-pill-anchor pointer-events-none absolute inset-x-3 z-40 flex flex-col items-center"
      class:pill-hidden={pillHidden}
      inert={pillHidden ? true : undefined}
      aria-hidden={pillHidden ? true : undefined}
      style="bottom: calc(var(--safe-bottom) + 12px); transform: translate3d(0, {pillHidden ? '18px' : 'calc(-1 * max(0px, var(--ime-bottom, 0px) - var(--safe-bottom)))'}, 0); opacity: {pillHidden ? 0 : 1}; transition: transform 180ms var(--ease-out), opacity 160ms var(--ease-out);"
      onmousedown={(e) => {
        if ((e.target as HTMLElement).closest("button")) e.preventDefault();
      }}
    >
      {#if editorVoiceActive}
        <div class="pointer-events-auto flex w-full justify-center">
          <VoiceHud narrow={true} />
        </div>
      {:else}
        {#if activePillPopover === "style"}
          <div
            class="np-frost-pill np-pop-anim pointer-events-auto mb-2.5 w-full max-w-[348px] space-y-2.5 rounded-[22px] p-3.5"
            style="transform-origin: bottom center;"
          >
            <div class="flex items-center justify-between px-0.5">
              <span class="text-xs font-semibold tracking-wider uppercase" style="color: var(--fg-dim)">
                {t("editor.textStyle")}
              </span>
              <span class="text-xs" style="color: var(--fg-dim)">Aa</span>
            </div>
            <div class="grid grid-cols-3 gap-1.5 text-xs font-semibold">
              <button
                type="button"
                class="pill-opt-btn"
                class:active={is("heading", { level: 1 })}
                onclick={() => {
                  chain().toggleHeading({ level: 1 }).run();
                  activePillPopover = null;
                }}
              >H1</button>
              <button
                type="button"
                class="pill-opt-btn"
                class:active={is("heading", { level: 2 })}
                onclick={() => {
                  chain().toggleHeading({ level: 2 }).run();
                  activePillPopover = null;
                }}
              >H2</button>
              <button
                type="button"
                class="pill-opt-btn font-medium"
                class:active={!is("heading")}
                onclick={() => {
                  chain().setParagraph().run();
                  activePillPopover = null;
                }}
              >{t("editor.normalText")}</button>
            </div>
            <div class="grid grid-cols-4 gap-1.5 text-xs">
              <button
                type="button"
                class="pill-opt-btn font-bold"
                class:active={is("bold")}
                aria-label={t("editor.bold")}
                onclick={() => chain().toggleBold().run()}
              >B</button>
              <button
                type="button"
                class="pill-opt-btn font-semibold italic"
                class:active={is("italic")}
                aria-label={t("editor.italic")}
                onclick={() => chain().toggleItalic().run()}
              >I</button>
              <button
                type="button"
                class="pill-opt-btn font-semibold line-through"
                class:active={is("strike")}
                aria-label={t("editor.strike")}
                onclick={() => chain().toggleStrike().run()}
              >S</button>
              <button
                type="button"
                class="pill-opt-btn font-mono font-medium"
                class:active={is("code")}
                aria-label={t("editor.inlineCode")}
                onclick={() => chain().toggleCode().run()}
              >`code`</button>
            </div>
          </div>
        {:else if activePillPopover === "lists"}
          <div
            class="np-frost-pill np-pop-anim pointer-events-auto mb-2.5 w-full max-w-[348px] rounded-[22px] p-3"
            style="transform-origin: bottom center;"
          >
            <div class="mb-2 px-1 text-xs font-semibold tracking-wider uppercase" style="color: var(--fg-dim)">
              {t("editor.lists")}
            </div>
            <div class="grid grid-cols-3 gap-1.5 text-xs font-medium">
              <button
                type="button"
                class="pill-opt-btn h-10 gap-1"
                class:active={is("taskList")}
                onclick={() => {
                  chain().toggleTaskList().run();
                  activePillPopover = null;
                }}
              >
                <ListChecks size={15} />
                <span class="truncate">{t("editor.taskList")}</span>
              </button>
              <button
                type="button"
                class="pill-opt-btn h-10 gap-1"
                class:active={is("bulletList")}
                onclick={() => {
                  chain().toggleBulletList().run();
                  activePillPopover = null;
                }}
              >
                <List size={15} />
                <span class="truncate">{t("editor.bulletList")}</span>
              </button>
              <button
                type="button"
                class="pill-opt-btn h-10 gap-1"
                class:active={is("orderedList")}
                onclick={() => {
                  chain().toggleOrderedList().run();
                  activePillPopover = null;
                }}
              >
                <ListOrdered size={15} />
                <span class="truncate">{t("editor.orderedList")}</span>
              </button>
            </div>
          </div>
        {:else if activePillPopover === "blocks"}
          <div
            class="np-frost-pill np-pop-anim pointer-events-auto mb-2.5 w-full max-w-[348px] rounded-[22px] p-3"
            style="transform-origin: bottom center;"
          >
            <div class="mb-2 px-1 text-xs font-semibold tracking-wider uppercase" style="color: var(--fg-dim)">
              {t("editor.blocks")}
            </div>
            <div class="grid {vault ? 'grid-cols-4' : 'grid-cols-3'} gap-1.5 text-xs font-medium">
              <button
                type="button"
                class="pill-opt-btn h-10 gap-1"
                class:active={is("blockquote")}
                onclick={() => {
                  chain().toggleBlockquote().run();
                  activePillPopover = null;
                }}
              >
                <Quote size={14} />
                <span class="truncate">{t("editor.quote")}</span>
              </button>
              <button
                type="button"
                class="pill-opt-btn h-10 gap-1"
                class:active={is("codeBlock")}
                onclick={() => {
                  chain().toggleCodeBlock().run();
                  activePillPopover = null;
                }}
              >
                <SquareCode size={14} />
                <span class="truncate">{t("editor.codeBlock")}</span>
              </button>
              <button
                type="button"
                class="pill-opt-btn h-10 gap-1"
                class:active={is("link")}
                onclick={() => {
                  activePillPopover = null;
                  if (session) openLinkEditor(getActiveLinkInfo(session.editor));
                }}
              >
                <LinkIcon size={14} />
                <span class="truncate">{t("editor.link")}</span>
              </button>
              {#if vault}
                <button
                  type="button"
                  class="pill-opt-btn h-10 gap-1"
                  onclick={() => {
                    activePillPopover = null;
                    if (session) insertSecret(session.editor);
                  }}
                >
                  <KeyRound size={14} />
                  <span class="truncate">{t("editor.secret")}</span>
                </button>
              {/if}
            </div>
          </div>
        {:else if activePillPopover === "insert"}
          <div
            class="np-frost-pill np-pop-anim pointer-events-auto mb-2.5 w-full max-w-[348px] rounded-[22px] p-3"
            style="transform-origin: bottom center;"
          >
            <div class="mb-2 px-1 text-xs font-semibold tracking-wider uppercase" style="color: var(--fg-dim)">
              {t("editor.insert")}
            </div>
            <div class="grid grid-cols-3 gap-1.5 text-xs font-medium">
              <button
                type="button"
                class="pill-opt-btn h-14 flex-col gap-1"
                onclick={() => {
                  activePillPopover = null;
                  photoInput?.click();
                }}
              >
                <ImageIcon size={17} />
                <span>{t("editor.attachPhoto")}</span>
              </button>
              <button
                type="button"
                class="pill-opt-btn h-14 flex-col gap-1"
                onclick={() => {
                  activePillPopover = null;
                  pdfInput?.click();
                }}
              >
                <FileText size={17} />
                <span>{t("editor.attachPdf")}</span>
              </button>
              <button
                type="button"
                class="pill-opt-btn h-14 flex-col gap-1"
                onclick={() => {
                  activePillPopover = null;
                  fileInput?.click();
                }}
              >
                <Paperclip size={17} />
                <span>{t("editor.attachFile")}</span>
              </button>
            </div>
          </div>
        {/if}

        <div
          class="np-frost-pill pointer-events-auto flex h-14 items-center gap-1 rounded-full px-2.5"
          role="toolbar"
          tabindex="-1"
          aria-label={t("editor.toolbar")}
        >
          {#if editorKeyboardOpen}
            <!-- 1. Aa Text & Style (editing only) -->
            <button
              type="button"
              class="pill-icon-btn text-[15px] font-semibold"
              class:active={activePillPopover === "style"}
              aria-label={t("editor.textStyle")}
              aria-expanded={activePillPopover === "style"}
              title={t("editor.textStyle")}
              onclick={() => togglePillPopover("style")}
            >Aa</button>

            <!-- 2. Lists popover -->
            <button
              type="button"
              class="pill-icon-btn"
              class:active={activePillPopover === "lists" || is("taskList") || is("bulletList") || is("orderedList")}
              aria-label={t("editor.lists")}
              aria-expanded={activePillPopover === "lists"}
              title={t("editor.lists")}
              onclick={() => togglePillPopover("lists")}
            >
              <CircleCheck size={20} />
            </button>

            <!-- 3. Blocks popover -->
            <button
              type="button"
              class="pill-icon-btn"
              class:active={activePillPopover === "blocks"}
              aria-label={t("editor.blocks")}
              aria-expanded={activePillPopover === "blocks"}
              title={t("editor.blocks")}
              onclick={() => togglePillPopover("blocks")}
            >
              <Quote size={19} />
            </button>

            <!-- 4. Insert (+) popover -->
            <button
              type="button"
              class="pill-icon-btn"
              class:active={activePillPopover === "insert"}
              aria-label={t("editor.insert")}
              aria-expanded={activePillPopover === "insert"}
              title={t("editor.insert")}
              onclick={() => togglePillPopover("insert")}
            >
              <CirclePlus size={20} />
            </button>

            <!-- 5. Hide keyboard -->
            <button
              type="button"
              class="pill-icon-btn"
              aria-label={t("editor.hideKeyboard")}
              title={t("editor.hideKeyboard")}
              onclick={hideKeyboard}
            >
              <KeyboardOff size={19} />
            </button>
          {:else}
            <!-- Pre-edit: 3 buttons (Checklist · Insert · Voice) -->
            <button
              type="button"
              class="pill-icon-btn"
              class:active={is("taskList")}
              aria-label={t("editor.taskList")}
              title={t("editor.taskList")}
              onclick={() => chain().toggleTaskList().run()}
            >
              <CircleCheck size={20} />
            </button>

            <button
              type="button"
              class="pill-icon-btn"
              class:active={activePillPopover === "insert"}
              aria-label={t("editor.insert")}
              aria-expanded={activePillPopover === "insert"}
              title={t("editor.insert")}
              onclick={() => togglePillPopover("insert")}
            >
              <CirclePlus size={20} />
            </button>
          {/if}

          <!-- Voice (always shown on the right) -->
          <button
            type="button"
            class="pill-icon-btn voice"
            class:recording={editorRecording}
            disabled={voiceBusy}
            aria-label={t("voice.dictateLabel")}
            title={t("voice.dictateLabel")}
            onclick={() => void startRecording("editor", vault, handleEditorVoiceResult, { from: "dialog" })}
          >
            <Mic size={20} />
          </button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<!-- Mobile Folder Picker Bottom Sheet -->
{#if narrow && !vault && !inTrash && row}
  <dialog
    bind:this={folderDialogEl}
    class="np-dialog np-dialog-sheet"
    aria-labelledby="folder-picker-title"
    use:sheetSwipe={() => (folderPickerOpen = false)}
    oncancel={(e) => {
      e.preventDefault();
      folderPickerOpen = false;
    }}
    onclose={() => {
      if (!sheetsDestroyed) folderPickerOpen = false;
    }}
    onclick={(e) => handleSheetBackdropClick(e, folderDialogEl, () => (folderPickerOpen = false))}
  >
    <div class="flex shrink-0 justify-center pt-2.5 pb-1" style="background: var(--bg-elevated);">
      <span class="h-1 w-10 rounded-full opacity-35" style="background: var(--fg-dim);" aria-hidden="true"></span>
    </div>
    <div
      class="flex shrink-0 items-center justify-between gap-2 border-b px-4 pt-1 pb-3"
      style="background: var(--bg-elevated); border-color: var(--border);"
    >
      <h3 id="folder-picker-title" class="text-base font-semibold">{t("editor.moveToFolder")}</h3>
    </div>
    <div
      class="min-h-0 flex-1 space-y-1 overflow-y-auto px-3 pt-3"
      style="background: var(--bg-list); padding-bottom: calc(1rem + max(var(--safe-bottom), var(--ime-bottom, 0px)));"
    >
      <button
        type="button"
        class="flex w-full items-center gap-3 rounded-xl px-3 py-2.5 text-left text-sm transition-colors"
        style={!row.folder_id ? "background: var(--bg-sel); color: var(--sel-fg); font-weight: 600;" : "background: var(--bg-card); color: var(--fg);"}
        onclick={() => {
          folderPickerOpen = false;
          if (row!.folder_id) run(() => api.moveNote(id, ""));
        }}
      >
        <FolderInput size={17} style="color: {!row.folder_id ? 'var(--sel-fg)' : 'var(--fg-dim)'}" />
        <span class="min-w-0 flex-1 truncate">{t("editor.noFolder")}</span>
        {#if !row.folder_id}<Check size={16} />{/if}
      </button>

      {#each folderOptions as opt (opt.id)}
        {@const OptIcon = getFolderIcon(opt.folder.icon)}
        {@const optColor = getFolderColor(opt.folder.color)}
        {@const active = row.folder_id === opt.id}
        <button
          type="button"
          class="flex w-full items-center gap-3 rounded-xl py-2.5 pr-3 text-left text-sm transition-colors"
          style="padding-left: {12 + opt.depth * 18}px; {active ? 'background: var(--bg-sel); color: var(--sel-fg); font-weight: 600;' : 'background: var(--bg-card); color: var(--fg);'}"
          onclick={() => {
            folderPickerOpen = false;
            if (row!.folder_id !== opt.id) run(() => api.moveNote(id, opt.id));
          }}
        >
          <OptIcon size={17} style="color: {active ? 'var(--sel-fg)' : optColor}" class="shrink-0" />
          <span class="min-w-0 flex-1 truncate">{opt.folder.name}</span>
          {#if active}<Check size={16} class="shrink-0" />{/if}
        </button>
      {/each}

      {#if oncreateFolder}
        <button
          type="button"
          class="mt-2 flex w-full items-center justify-center gap-2 rounded-xl px-3 py-2.5 text-sm font-medium"
          style="background: var(--accent-soft); color: var(--sel-fg);"
          onclick={() => {
            folderPickerOpen = false;
            oncreateFolder();
          }}
        >
          <Plus size={16} />
          <span>{t("folder.newTitle")}</span>
        </button>
      {/if}
    </div>
  </dialog>
{/if}

<!-- Mobile Tag Picker Bottom Sheet (outside footer so IME never unmounts it) -->
{#if narrow && row && !inTrash}
  <dialog
    bind:this={tagDialogEl}
    class="np-dialog np-dialog-sheet"
    aria-labelledby="tag-picker-title"
    use:sheetSwipe={closeTagPicker}
    oncancel={(e) => {
      e.preventDefault();
      closeTagPicker();
    }}
    onclose={() => {
      if (!sheetsDestroyed) closeTagPicker();
    }}
    onclick={(e) => handleSheetBackdropClick(e, tagDialogEl, closeTagPicker)}
  >
    <div class="flex shrink-0 justify-center pt-2.5 pb-1" style="background: var(--bg-elevated);">
      <span class="h-1 w-10 rounded-full opacity-35" style="background: var(--fg-dim);" aria-hidden="true"></span>
    </div>
    <div
      class="flex shrink-0 items-center justify-between gap-2 border-b px-4 pt-1 pb-3"
      style="background: var(--bg-elevated); border-color: var(--border);"
    >
      <h3 id="tag-picker-title" class="text-base font-semibold">{t("sidebar.tags")}</h3>
    </div>
    <div
      class="flex min-h-0 flex-1 flex-col gap-3 px-4 pt-3"
      style="background: var(--bg-list); padding-bottom: calc(1rem + max(var(--safe-bottom), var(--ime-bottom, 0px)));"
    >
      <input
        bind:this={tagInputEl}
        class="w-full shrink-0 rounded-xl border px-3 py-2 text-sm outline-none"
        style="border-color: var(--border); background: var(--bg-card); color: var(--fg)"
        placeholder={t("editor.tagSearchPlaceholder")}
        bind:value={tagInput}
        onkeydown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            handleTagInputEnter();
          }
        }}
      />
      <div class="min-h-0 flex-1 space-y-1 overflow-y-auto">
        {#if canCreateTag}
          <button
            type="button"
            class="flex w-full items-center gap-2 rounded-xl px-3 py-2.5 text-left text-sm font-medium"
            style="background: var(--accent-soft); color: var(--sel-fg)"
            onclick={createTagFromQuery}
          >
            <Plus size={15} class="shrink-0" />
            <span class="truncate">{t("editor.createTagPrompt", { tag: normQuery })}</span>
          </button>
        {/if}

        {#each filteredTags as item (item.tag)}
          <button
            type="button"
            class="flex w-full items-center gap-2.5 rounded-xl px-3 py-2.5 text-left text-sm"
            style={item.attached ? "background: var(--bg-sel); color: var(--sel-fg); font-weight: 500;" : "background: var(--bg-card); color: var(--fg);"}
            onclick={() => toggleTagOption(item)}
          >
            <span class="inline-flex w-4 shrink-0 items-center justify-center">
              {#if item.attached}
                <Check size={15} />
              {/if}
            </span>
            <span class="min-w-0 flex-1 truncate">#{item.tag}</span>
            <span class="shrink-0 text-xs tabular-nums opacity-70">{item.count}</span>
          </button>
        {/each}

        {#if !canCreateTag && filteredTags.length === 0}
          <div class="py-4 text-center text-sm" style="color: var(--fg-dim)">
            {normQuery ? t("editor.noMatchingTags") : t("editor.noTagsYet")}
          </div>
        {/if}
      </div>
    </div>
  </dialog>
{/if}

<!-- Link Popover Modal -->
{#if linkPopover}
  <ModalDialog open={true} onclose={() => (linkPopover = null)} titleId="link-modal-title">
    <form
      onsubmit={(e) => {
        e.preventDefault();
        applyLink();
      }}
    >
      <div class="mb-3 flex items-center justify-between">
        <h3 id="link-modal-title" class="text-sm font-semibold">{t("editor.linkTitle")}</h3>
        <button
          type="button"
          class="tb"
          aria-label={t("common.close")}
          onclick={() => (linkPopover = null)}
        >
          <X size={15} />
        </button>
      </div>
      <div class="flex flex-col gap-2.5 text-sm">
        <label class="flex flex-col gap-1">
          <span class="text-xs" style="color: var(--fg-dim)">{t("editor.linkText")}</span>
          <input
            class="rounded-lg border px-2.5 py-1.5 outline-none"
            style="border-color: var(--border); background: var(--bg)"
            bind:value={linkText}
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-xs" style="color: var(--fg-dim)">{t("editor.linkUrl")}</span>
          <input
            class="rounded-lg border px-2.5 py-1.5 outline-none"
            style="border-color: var(--border); background: var(--bg)"
            placeholder="https://…"
            bind:value={linkHref}
            use:focusEl
          />
        </label>
      </div>
      <div class="mt-4 flex flex-wrap items-center gap-2">
        {#if linkHref.trim()}
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium"
            style="border-color: var(--border)"
            onclick={() => openExternalUrl(linkHref)}
          >
            <ExternalLink size={13} />
            <span>{t("editor.linkOpen")}</span>
          </button>
        {/if}
        {#if linkPopover.hasMark}
          <button
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium"
            style="border-color: var(--border); color: var(--danger)"
            onclick={removeLink}
          >
            <Unlink size={13} />
            <span>{t("editor.linkRemove")}</span>
          </button>
        {/if}
        <div class="flex-1"></div>
        <button
          type="button"
          class="rounded-lg border px-3 py-1.5 text-xs"
          style="border-color: var(--border)"
          onclick={() => (linkPopover = null)}>{t("common.cancel")}</button
        >
        <button
          type="submit"
          class="inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-semibold"
          style="background: var(--accent); color: var(--accent-fg)"
        >
          <Check size={13} />
          <span>{t("editor.linkApply")}</span>
        </button>
      </div>
    </form>
  </ModalDialog>
{/if}

<!-- Move to Vault Modal -->
{#if vaultModalOpen}
  {@const st = vaultStatusLive ?? vaultStatus}
  <ModalDialog open={true} onclose={() => (vaultModalOpen = false)} titleId="vault-move-modal-title">
    <div class="mb-2 flex items-center gap-2">
      <Lock size={17} style="color: var(--accent-strong)" />
      <h3 id="vault-move-modal-title" class="text-sm font-semibold">{t("editor.moveToVaultTitle")}</h3>
    </div>

    {#if !st?.exists}
      <p class="text-sm" style="color: var(--fg-dim)">{t("editor.moveToVaultNeedCreate")}</p>
      <div class="mt-4 flex justify-end gap-2">
        <!-- svelte-ignore a11y_autofocus -->
        <button
          type="button"
          class="rounded-lg border px-3 py-1.5 text-xs"
          style="border-color: var(--border)"
          autofocus
          onclick={() => (vaultModalOpen = false)}>{t("common.cancel")}</button
        >
        <button
          type="button"
          class="rounded-lg px-3 py-1.5 text-xs font-semibold"
          style="background: var(--accent); color: var(--accent-fg)"
          onclick={() => {
            vaultModalOpen = false;
            onopenVault?.();
          }}>{t("editor.moveToVaultOpenVault")}</button
        >
      </div>
    {:else if !st.unlocked}
      <p class="text-sm" style="color: var(--fg-dim)">{t("editor.moveToVaultNeedUnlock")}</p>
      <div class="mt-4 flex justify-end gap-2">
        <!-- svelte-ignore a11y_autofocus -->
        <button
          type="button"
          class="rounded-lg border px-3 py-1.5 text-xs"
          style="border-color: var(--border)"
          autofocus
          onclick={() => (vaultModalOpen = false)}>{t("common.cancel")}</button
        >
        <button
          type="button"
          class="rounded-lg px-3 py-1.5 text-xs font-semibold"
          style="background: var(--accent); color: var(--accent-fg)"
          onclick={() => {
            vaultModalOpen = false;
            onopenVault?.();
          }}>{t("editor.moveToVaultOpenVault")}</button
        >
      </div>
    {:else}
      <p class="text-sm" style="color: var(--fg-dim)">{t("editor.moveToVaultDesc")}</p>
      <div class="mt-4 flex justify-end gap-2">
        <!-- svelte-ignore a11y_autofocus -->
        <button
          type="button"
          class="rounded-lg border px-3 py-1.5 text-xs"
          style="border-color: var(--border)"
          autofocus
          disabled={movingToVault}
          onclick={() => (vaultModalOpen = false)}>{t("common.cancel")}</button
        >
        <button
          type="button"
          class="rounded-lg px-3 py-1.5 text-xs font-semibold"
          style="background: var(--accent); color: var(--accent-fg)"
          disabled={movingToVault}
          onclick={confirmMoveToVault}>{t("editor.moveToVaultConfirm")}</button
        >
      </div>
    {/if}
  </ModalDialog>
{/if}

{#snippet allCompletedContent()}
  {#if narrow}
    <div class="flex shrink-0 justify-center pt-2.5 pb-1" style="background: var(--bg-elevated);">
      <span class="h-1 w-10 rounded-full opacity-35" style="background: var(--fg-dim);" aria-hidden="true"></span>
    </div>
  {/if}
  <div
    class={narrow ? "px-5 pt-2" : ""}
    style={narrow ? "background: var(--bg-elevated); padding-bottom: calc(1.25rem + var(--safe-bottom));" : undefined}
  >
    <h3 id="all-completed-title" class="text-base font-semibold">{t("editor.allCompletedTitle")}</h3>
    <p class="mt-1.5 text-sm leading-relaxed" style="color: var(--fg-dim)">
      {t("editor.allCompletedMessage", { title: row?.title || t("common.untitled") })}
    </p>
    <div class="mt-5 flex items-center gap-2.5">
      <button
        bind:this={keepBtn}
        type="button"
        class="flex-1 rounded-xl border px-3.5 py-2.5 text-sm font-medium transition-colors hover:opacity-90"
        style="border-color: var(--border); background: var(--bg); color: var(--fg)"
        onclick={() => (allCompletedPromptOpen = false)}
      >
        {t("editor.keepNote")}
      </button>
      <button
        type="button"
        class="flex-1 rounded-xl px-3.5 py-2.5 text-sm font-semibold transition-opacity hover:opacity-90"
        style="background: var(--danger-solid); color: var(--danger-fg)"
        onclick={() => {
          allCompletedPromptOpen = false;
          if (allCompletedDialogEl?.open) allCompletedDialogEl.close();
          void run(() => ops.remove(id), true);
        }}
      >
        {t("editor.moveToTrash")}
      </button>
    </div>
  </div>
{/snippet}

{#if narrow}
  <dialog
    bind:this={allCompletedDialogEl}
    class="np-dialog np-dialog-sheet np-sheet-light-backdrop"
    aria-labelledby="all-completed-title"
    use:sheetSwipe={() => (allCompletedPromptOpen = false)}
    oncancel={(e) => {
      e.preventDefault();
      allCompletedPromptOpen = false;
    }}
    onclose={() => {
      if (!sheetsDestroyed) allCompletedPromptOpen = false;
    }}
  >
    {@render allCompletedContent()}
  </dialog>
{:else}
  <dialog
    bind:this={allCompletedDialogEl}
    class="np-dialog np-sheet-light-backdrop"
    style="max-width: 380px;"
    aria-labelledby="all-completed-title"
    oncancel={(e) => {
      e.preventDefault();
      allCompletedPromptOpen = false;
    }}
    onclose={() => {
      if (!sheetsDestroyed) allCompletedPromptOpen = false;
    }}
  >
    {@render allCompletedContent()}
  </dialog>
{/if}

<style>
  .tb {
    display: inline-flex;
    align-items: center;
    padding: 6px;
    border-radius: 6px;
    color: var(--fg-dim);
    touch-action: manipulation;
  }
  .tb:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .tb.on {
    color: var(--accent-strong);
    background: var(--accent-soft);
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
  .toolbar::-webkit-scrollbar {
    display: none;
  }
  .np-popover.note-more-menu {
    position: fixed;
    inset: auto;
    margin: 0;
    min-width: 224px;
    max-width: calc(100vw - 16px);
    padding: 0.35rem;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--fg);
    box-shadow: 0 10px 28px rgba(0, 0, 0, 0.2);
  }
  .note-menu-item {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    width: 100%;
    min-height: 40px;
    padding: 0.5rem 0.7rem;
    border-radius: 7px;
    font-size: 0.875rem;
    text-align: left;
    color: var(--fg);
  }
  .note-menu-item:hover {
    background: var(--bg-hover);
  }
  .tag-remove-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 24px;
    min-height: 24px;
    margin: -2px -4px -2px 0;
    border-radius: 9999px;
  }
  @media (pointer: coarse) {
    .tag-remove-btn {
      min-width: 32px;
      min-height: 32px;
      margin: -4px -6px -4px 0;
    }
  }
  .tag-opt:hover {
    background: var(--bg-hover);
  }
  .tag-opt.attached {
    background: var(--accent-soft);
    font-weight: 500;
  }
  .pill-icon-btn {
    width: 44px;
    height: 44px;
    border-radius: 9999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--fg);
    transition: background 140ms var(--ease-out), color 140ms var(--ease-out), transform 140ms var(--ease-out);
    touch-action: manipulation;
  }
  .pill-icon-btn:active {
    transform: scale(0.95);
    background: var(--bg-hover);
  }
  .pill-icon-btn.active {
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .pill-icon-btn.voice {
    color: var(--accent-strong);
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    -webkit-tap-highlight-color: transparent;
    touch-action: none;
  }
  .pill-icon-btn.voice.recording {
    background: var(--danger-solid);
    color: var(--danger-fg);
  }
  .pill-icon-btn:disabled {
    opacity: 0.48;
  }
  .pill-opt-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 36px;
    padding: 0 8px;
    border-radius: 12px;
    border: 1px solid var(--border);
    background: var(--bg-card);
    color: var(--fg);
    transition: background 120ms var(--ease-out), border-color 120ms var(--ease-out), color 120ms var(--ease-out), transform 140ms var(--ease-out);
  }
  .pill-opt-btn:active {
    transform: scale(0.97);
    background: var(--bg-hover);
  }
  .pill-opt-btn.active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .mic-toolbar-btn {
    height: 30px;
    padding: 0 9px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-size: 12px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    transition: background 150ms, color 150ms, transform 100ms;
    user-select: none;
    -webkit-user-select: none;
    -webkit-touch-callout: none;
    -webkit-tap-highlight-color: transparent;
    touch-action: none;
  }
  .mic-toolbar-btn.recording {
    background: var(--danger-solid);
    color: var(--danger-fg);
  }
  .mic-toolbar-btn:disabled {
    opacity: 0.48;
  }
  .voice-kbd {
    display: inline-flex;
    align-items: center;
    padding: 1px 5px;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    font-family: ui-monospace, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace;
    font-size: 10.5px;
    font-weight: 600;
  }
  .desk-hud-anchor {
    position: absolute;
    left: 50%;
    bottom: 54px;
    transform: translateX(-50%);
    z-index: 25;
    pointer-events: auto;
  }
  .editor-sticky-title {
    flex: 1;
    min-width: 0;
    font-size: 13.5px;
    font-weight: 600;
    line-height: 1.2;
    letter-spacing: -0.01em;
    text-align: center;
    padding: 2px 4px;
    color: var(--fg);
    display: -webkit-box;
    line-clamp: 2;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    word-break: break-word;
    opacity: var(--title-in, 0);
    transform: translate3d(0, calc((1 - var(--title-in, 0)) * 10px), 0)
      scale(calc(0.94 + 0.06 * var(--title-in, 0)));
    pointer-events: none;
    transition: none;
  }
  .editor-sticky-title.visible {
    pointer-events: auto;
  }
  .mobile-title-glide :global(.ProseMirror > h1:first-child) {
    transform-origin: left top;
    opacity: calc(1 - var(--title-out, 0));
    transform: scale(calc(1 - var(--title-out, 0) * 0.04));
  }
  @media (prefers-reduced-motion: reduce) {
    .editor-sticky-title {
      transform: none;
    }
    .mobile-title-glide :global(.ProseMirror > h1:first-child) {
      transform: none;
    }
  }
  .editor-ur-capsule {
    height: 40px;
    padding: 0 3px;
    border-radius: 9999px;
    background: var(--bg-card);
    box-shadow: var(--np-btn-shadow);
    display: inline-flex;
    align-items: center;
    gap: 1px;
    flex-shrink: 0;
  }
  .editor-ur-btn {
    width: 34px;
    height: 34px;
    border-radius: 9999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--fg);
    transition: background 120ms var(--ease-out), opacity 150ms var(--ease-out), transform 140ms var(--ease-out);
    touch-action: manipulation;
  }
  .editor-ur-btn:active:not(:disabled) {
    transform: scale(0.95);
    background: var(--accent-soft);
  }
  .editor-ur-btn:disabled {
    opacity: 0.35;
  }
  .np-circle-btn.check-only-active {
    background: var(--accent-soft);
    color: var(--accent);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 26%, transparent), var(--np-btn-shadow);
  }
  .check-only-desk-btn {
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--fg-dim);
    border: 1px solid transparent;
    transition: background 140ms var(--ease-out), color 140ms var(--ease-out), border-color 140ms var(--ease-out);
    touch-action: manipulation;
  }
  .check-only-desk-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .check-only-desk-btn.active {
    background: var(--accent-soft);
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 26%, transparent);
  }
  .mobile-pill-anchor.pill-hidden :global(button) {
    pointer-events: none;
  }
</style>
