<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    Bold,
    Check,
    ChevronLeft,
    Code,
    ExternalLink,
    Eye,
    EyeOff,
    Folder as FolderIcon,
    FolderInput,
    Heading,
    Italic,
    KeyRound,
    Link as LinkIcon,
    List,
    ListChecks,
    ListOrdered,
    Lock,
    Paperclip,
    Pin,
    PinOff,
    Plus,
    Quote,
    RotateCcw,
    SquareCode,
    Trash2,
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
  } from "../lib/api";
  import {
    addFiles,
    getActiveLinkInfo,
    insertSecret,
    openExternalUrl,
    openNote,
    toast,
    type LinkEditInfo,
    type NoteSession,
  } from "../lib/editor";
  import { t } from "../lib/i18n";

  let {
    id,
    row,
    folders,
    allTags = [],
    narrow,
    remote,
    vault = false,
    vaultStatus = null,
    onback,
    onerror,
    onremoved,
    onchanged,
    onopenSettings,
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
    onback: () => void;
    onerror: (e: unknown) => void;
    onremoved: () => void;
    onchanged?: () => void;
    onopenSettings?: () => void;
    onopenVault?: () => void;
  } = $props();

  let host: HTMLDivElement;
  let fileInput = $state<HTMLInputElement>()!;
  let session = $state<NoteSession | null>(null);
  let loading = $state(true);
  // bumps on every transaction so toolbar active states & completed task count refresh
  let tick = $state(0);
  let lastRemote = 0;
  let hideCompleted = $state(false);

  // Link popover state
  let linkPopover = $state<LinkEditInfo | null>(null);
  let linkHref = $state("");
  let linkText = $state("");

  // Move to Vault confirmation modal state
  let vaultModalOpen = $state(false);
  let vaultStatusLive = $state<VaultStatus | null>(null);
  let movingToVault = $state(false);

  // Tag picker state
  let addingTag = $state(false);
  let tagInput = $state("");
  let tagInputEl = $state<HTMLInputElement | null>(null);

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

  // Build indented folder options for <select>
  const folderOptions = $derived.by(() => {
    const ids = new Set(folders.map((f) => f.id));
    const byParent = new Map<string, Folder[]>();
    for (const f of folders) {
      const pid = f.parent_id && ids.has(f.parent_id) && f.parent_id !== f.id ? f.parent_id : "";
      const list = byParent.get(pid);
      if (list) list.push(f);
      else byParent.set(pid, [f]);
    }
    const out: { id: string; label: string }[] = [];
    const walk = (pid: string, depth: number, seen: Set<string>) => {
      for (const f of byParent.get(pid) ?? []) {
        if (seen.has(f.id)) continue;
        seen.add(f.id);
        const prefix = depth > 0 ? `${"— ".repeat(depth)}` : "";
        out.push({ id: f.id, label: `${prefix}${f.name}` });
        walk(f.id, depth + 1, seen);
      }
    };
    walk("", 0, new Set());
    return out;
  });

  const currentFolderName = $derived(
    row?.folder_id ? folders.find((f) => f.id === row.folder_id)?.name ?? t("editor.noFolder") : t("editor.noFolder"),
  );

  // Count checked taskItems in live doc
  const completedCount = $derived.by(() => {
    tick;
    if (!session) return 0;
    let count = 0;
    session.editor.state.doc.descendants((node) => {
      if (node.type.name === "taskItem" && node.attrs.checked) count++;
    });
    return count;
  });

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

  onMount(async () => {
    try {
      const snap = await ops.snapshot(id);
      session = openNote(host, id, snap, onerror, {
        push: ops.push,
        isVault: vault,
        onLinkClick: openLinkEditor,
      });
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
    id;
    addingTag = false;
    tagInput = "";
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
    addingTag = false;
    tagInput = "";
  }

  function clampPopover(el: HTMLElement) {
    const rect = el.getBoundingClientRect();
    const overflow = rect.right - (window.innerWidth - 8);
    if (overflow > 0) {
      el.style.left = `${Math.max(-rect.left + 8, -overflow)}px`;
    }
  }

  const focusEl = (el: HTMLInputElement) => el.focus();
</script>

<svelte:window
  onpointerdown={(e) => {
    if (!addingTag) return;
    const target = e.target as HTMLElement | null;
    if (!target?.closest(".tag-picker-anchor")) closeTagPicker();
  }}
  onkeydown={(e) => {
    if (addingTag && e.key === "Escape") {
      e.preventDefault();
      closeTagPicker();
    }
  }}
/>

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
      <button class="tb" onclick={onback} title={t("common.back")}><ChevronLeft size={20} /></button>
    {/if}
    {#if !inTrash}
      <button
        class="tb"
        class:on={is("heading")}
        title={t("editor.heading")}
        onclick={() => chain().toggleHeading({ level: 2 }).run()}><Heading size={17} /></button
      >
      <button class="tb" class:on={is("bold")} title={t("editor.bold")} onclick={() => chain().toggleBold().run()}
        ><Bold size={16} /></button
      >
      <button class="tb" class:on={is("italic")} title={t("editor.italic")} onclick={() => chain().toggleItalic().run()}
        ><Italic size={16} /></button
      >
      <span class="sep"></span>
      <button
        class="tb"
        class:on={is("bulletList")}
        title={t("editor.bulletList")}
        onclick={() => chain().toggleBulletList().run()}><List size={17} /></button
      >
      <button
        class="tb"
        class:on={is("orderedList")}
        title={t("editor.orderedList")}
        onclick={() => chain().toggleOrderedList().run()}><ListOrdered size={17} /></button
      >
      <button
        class="tb"
        class:on={is("taskList")}
        title={t("editor.taskList")}
        onclick={() => chain().toggleTaskList().run()}><ListChecks size={17} /></button
      >
      <span class="sep"></span>
      <button
        class="tb"
        class:on={is("link")}
        title={t("editor.link")}
        onclick={() => session && openLinkEditor(getActiveLinkInfo(session.editor))}><LinkIcon size={16} /></button
      >
      <button
        class="tb"
        class:on={is("blockquote")}
        title={t("editor.quote")}
        onclick={() => chain().toggleBlockquote().run()}><Quote size={16} /></button
      >
      <button class="tb" class:on={is("code")} title={t("editor.inlineCode")} onclick={() => chain().toggleCode().run()}
        ><Code size={16} /></button
      >
      <button
        class="tb"
        class:on={is("codeBlock")}
        title={t("editor.codeBlock")}
        onclick={() => chain().toggleCodeBlock().run()}><SquareCode size={16} /></button
      >
      <span class="sep"></span>
      {#if vault}
        <button class="tb" title={t("editor.secret")} onclick={() => session && insertSecret(session.editor)}
          ><KeyRound size={17} /></button
        >
      {/if}
      <button class="tb" title={t("editor.attach")} onclick={() => fileInput?.click()}><Paperclip size={17} /></button>
      <input bind:this={fileInput} type="file" multiple hidden onchange={pickFiles} />
    {/if}
    <div class="flex-1"></div>
    {#if inTrash}
      <button class="tb text-sm" title={t("editor.restore")} onclick={() => run(() => ops.restore(id))}>
        <RotateCcw size={16} /> <span class="ml-1">{t("editor.restore")}</span>
      </button>
      <button
        class="tb text-sm text-red-500"
        title={t("editor.purge")}
        onclick={() => confirm(t("editor.purgeConfirm")) && run(() => ops.purge(id), true)}
      >
        <Trash2 size={16} />
      </button>
    {:else if row}
      {#if !vault}
        <label class="tb relative" title={t("editor.moveToFolder")}>
          <FolderInput size={17} />
          <select
            class="absolute inset-0 cursor-pointer opacity-0"
            value={row.folder_id}
            onchange={(e) => run(() => api.moveNote(id, (e.target as HTMLSelectElement).value))}
          >
            <option value="">{t("editor.noFolder")}</option>
            {#each folderOptions as f (f.id)}<option value={f.id}>{f.label}</option>{/each}
          </select>
        </label>
        <button class="tb" title={t("editor.moveToVault")} onclick={openMoveToVaultModal}>
          <Lock size={16} />
        </button>
      {/if}
      <button
        class="tb"
        class:on={row.pinned}
        title={row.pinned ? t("editor.unpin") : t("editor.pin")}
        onclick={() => run(() => ops.pin(id, !row!.pinned))}
      >
        {#if row.pinned}<PinOff size={17} />{:else}<Pin size={17} />{/if}
      </button>
      <button class="tb" title={t("editor.toTrash")} onclick={() => run(() => ops.remove(id), true)}
        ><Trash2 size={17} /></button
      >
    {/if}
  </div>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="mx-auto max-w-3xl px-6 pt-4 sm:px-10">
      {#if row && (inTrash || completedCount > 0)}
        <div class="mb-2 flex items-center justify-center gap-3 text-xs" style="color: var(--fg-dim)">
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
      {#if loading}<div class="text-sm" style="color: var(--fg-dim)">{t("common.loading")}</div>{/if}
      <div bind:this={host}></div>
    </div>
  </div>

  <!-- Footer: Folder chip + Tags + Aa Settings button -->
  <footer
    class="safe-bottom flex flex-wrap items-center gap-2 border-t px-4 pt-2 text-xs"
    style="border-color: var(--border); background: var(--bg-list)"
  >
    {#if !vault && row}
      <span
        class="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5"
        style="border-color: var(--border); background: var(--bg); color: var(--fg-dim)"
      >
        <FolderIcon size={12} style="color: var(--accent-strong)" />
        <span class="max-w-[140px] truncate">{currentFolderName}</span>
      </span>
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
              class="opacity-70 hover:opacity-100"
              title={t("editor.removeTag")}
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
            onclick={() => {
              if (addingTag) closeTagPicker();
              else {
                tagInput = "";
                addingTag = true;
              }
            }}
          >
            <Plus size={11} />
            <span>{t("editor.addTag").replace(/^\+\s*/, "")}</span>
          </button>

          {#if addingTag}
            <div
              class="tag-picker-popover rounded-xl border p-1.5 shadow-xl"
              style="position: absolute; bottom: calc(100% + 6px); left: 0; z-index: 40; width: 236px; max-width: calc(100vw - 16px); background: var(--bg-elevated); border-color: var(--border)"
              role="dialog"
              use:clampPopover
            >
              <input
                bind:this={tagInputEl}
                class="mb-1.5 w-full rounded-lg border px-2.5 py-1 text-xs outline-none"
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

              <div class="flex max-h-52 flex-col gap-0.5 overflow-y-auto">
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

    {#if onopenSettings}
      <button
        type="button"
        class="rounded-md border px-2 py-0.5 font-serif text-xs font-semibold hover:opacity-90"
        style="border-color: var(--border); background: var(--bg); color: var(--fg)"
        title={t("editor.appearance")}
        onclick={onopenSettings}
      >
        Aa
      </button>
    {/if}
  </footer>
</div>

<!-- Link Popover Modal -->
{#if linkPopover}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) linkPopover = null;
    }}
    onkeydown={(e) => {
      if (e.key === "Escape") linkPopover = null;
    }}
  >
    <form
      class="w-full max-w-sm rounded-xl border p-4 shadow-xl"
      style="background: var(--bg-elevated); border-color: var(--border)"
      onsubmit={(e) => {
        e.preventDefault();
        applyLink();
      }}
    >
      <div class="mb-3 flex items-center justify-between">
        <h3 class="text-sm font-semibold">{t("editor.linkTitle")}</h3>
        <button type="button" class="tb" onclick={() => (linkPopover = null)}><X size={15} /></button>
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
            class="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs font-medium text-red-500"
            style="border-color: var(--border)"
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
  </div>
{/if}

<!-- Move to Vault Modal -->
{#if vaultModalOpen}
  {@const st = vaultStatusLive ?? vaultStatus}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    onclick={(e) => {
      if (e.target === e.currentTarget) vaultModalOpen = false;
    }}
    onkeydown={(e) => {
      if (e.key === "Escape") vaultModalOpen = false;
    }}
  >
    <div
      class="w-full max-w-sm rounded-xl border p-4 shadow-xl"
      style="background: var(--bg-elevated); border-color: var(--border)"
    >
      <div class="mb-2 flex items-center gap-2">
        <Lock size={17} style="color: var(--accent-strong)" />
        <h3 class="text-sm font-semibold">{t("editor.moveToVaultTitle")}</h3>
      </div>

      {#if !st?.exists}
        <p class="text-sm" style="color: var(--fg-dim)">{t("editor.moveToVaultNeedCreate")}</p>
        <div class="mt-4 flex justify-end gap-2">
          <button
            type="button"
            class="rounded-lg border px-3 py-1.5 text-xs"
            style="border-color: var(--border)"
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
          <button
            type="button"
            class="rounded-lg border px-3 py-1.5 text-xs"
            style="border-color: var(--border)"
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
          <button
            type="button"
            class="rounded-lg border px-3 py-1.5 text-xs"
            style="border-color: var(--border)"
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
    </div>
  </div>
{/if}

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
  .tag-opt:hover {
    background: var(--bg-hover);
  }
  .tag-opt.attached {
    background: var(--accent-soft);
    font-weight: 550;
  }
</style>
