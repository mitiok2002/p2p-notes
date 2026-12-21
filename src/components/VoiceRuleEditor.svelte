<script lang="ts">
  import { untrack } from "svelte";
  import type { AppendMode, Folder, RuleAction, VoiceRule } from "../lib/api";
  import { t } from "../lib/i18n";

  let {
    rule,
    folders,
    isNew,
    onsave,
    oncancel,
  }: {
    rule: VoiceRule;
    folders: Folder[];
    isNew: boolean;
    onsave: (rule: VoiceRule) => void;
    oncancel: () => void;
  } = $props();

  function resolveInitialFolder(raw: string | null): string {
    if (!raw) return "";
    const trimmed = raw.trim();
    if (!trimmed) return "";
    const lower = trimmed.toLowerCase();
    const matched = folders.find((f) => f.id === trimmed || f.name.trim().toLowerCase() === lower);
    return matched ? matched.id : trimmed;
  }

  let name = $state(untrack(() => rule.name));
  let triggersText = $state(untrack(() => rule.triggers.join(", ")));
  let action = $state<RuleAction>(untrack(() => rule.action));
  let appendMode = $state<AppendMode>(untrack(() => rule.append_mode ?? "always_new"));
  let defaultTitle = $state(untrack(() => rule.default_title ?? ""));
  let targetFolder = $state(untrack(() => resolveInitialFolder(rule.target_folder)));
  let tagsText = $state(untrack(() => rule.tags.join(", ")));
  let keepRaw = $state(untrack(() => rule.keep_raw));
  let validationError = $state<string | null>(null);

  const actionOptions: { value: RuleAction; labelKey: "voice.rules.action.checklist" | "voice.rules.action.tasks" | "voice.rules.action.note" }[] = [
    { value: "checklist", labelKey: "voice.rules.action.checklist" },
    { value: "tasks", labelKey: "voice.rules.action.tasks" },
    { value: "note", labelKey: "voice.rules.action.note" },
  ];

  const appendModeOptions: {
    value: AppendMode;
    labelKey: "voice.rules.appendMode.always_new" | "voice.rules.appendMode.append_matching" | "voice.rules.appendMode.append_last";
  }[] = [
    { value: "always_new", labelKey: "voice.rules.appendMode.always_new" },
    { value: "append_matching", labelKey: "voice.rules.appendMode.append_matching" },
    { value: "append_last", labelKey: "voice.rules.appendMode.append_last" },
  ];

  function appendHintText(mode: AppendMode): string {
    if (mode === "append_matching") return t("voice.rules.appendHint.append_matching");
    if (mode === "append_last") return t("voice.rules.appendHint.append_last");
    return t("voice.rules.appendHint.always_new");
  }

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

  const unmatchedSavedFolder = $derived(
    targetFolder && !folders.some((f) => f.id === targetFolder) ? targetFolder : null,
  );

  function handleSubmit(e: SubmitEvent) {
    e.preventDefault();
    const cleanName = name.trim();
    const triggers = triggersText
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);

    if (!cleanName || triggers.length === 0) {
      validationError = t("voice.rules.editorValidation");
      return;
    }

    const tags: string[] = [];
    const seenTags = new Set<string>();
    for (const rawTag of tagsText.split(",")) {
      const clean = rawTag.trim().replace(/^#+/, "");
      if (!clean) continue;
      const key = clean.toLowerCase();
      if (!seenTags.has(key)) {
        seenTags.add(key);
        tags.push(clean);
      }
    }

    validationError = null;
    onsave({
      ...rule,
      name: cleanName,
      triggers,
      action,
      append_mode: appendMode,
      default_title: defaultTitle.trim() || null,
      target_folder: targetFolder.trim() || null,
      tags,
      keep_raw: keepRaw,
    });
  }
</script>

<form
  class="flex flex-col gap-3 border-t px-3.5 py-3.5"
  style="border-color: var(--border); background: var(--bg-side)"
  onsubmit={handleSubmit}
>
  <div class="flex items-center justify-between gap-2">
    <span class="text-[13px] font-semibold">
      {isNew ? t("voice.rules.newTitle") : t("voice.rules.editTitle")}
    </span>
  </div>

  <div class="flex flex-col gap-1">
    <label for="vr-name" class="text-xs font-medium" style="color: var(--fg-dim)">
      {t("voice.rules.editorName")}
    </label>
    <input
      id="vr-name"
      type="text"
      class="rule-input"
      placeholder={t("voice.rules.editorNamePh")}
      bind:value={name}
      oninput={() => (validationError = null)}
    />
  </div>

  <div class="flex flex-col gap-1">
    <label for="vr-triggers" class="text-xs font-medium" style="color: var(--fg-dim)">
      {t("voice.rules.editorTriggers")}
    </label>
    <input
      id="vr-triggers"
      type="text"
      class="rule-input"
      placeholder={t("voice.rules.editorTriggersPh")}
      bind:value={triggersText}
      oninput={() => (validationError = null)}
    />
    <p class="text-[11px] leading-snug" style="color: var(--fg-dim)">
      {t("voice.rules.editorTriggersHint")}
    </p>
  </div>

  <div class="flex flex-col gap-1">
    <span class="text-xs font-medium" style="color: var(--fg-dim)">
      {t("voice.rules.editorAction")}
    </span>
    <div class="rule-seg self-start" role="radiogroup" aria-label={t("voice.rules.editorAction")}>
      {#each actionOptions as opt (opt.value)}
        <button
          type="button"
          class="rule-seg-btn"
          class:active={action === opt.value}
          role="radio"
          aria-checked={action === opt.value}
          onclick={() => (action = opt.value)}
        >
          {t(opt.labelKey)}
        </button>
      {/each}
    </div>
  </div>

  <div class="flex flex-col gap-1">
    <span class="text-xs font-medium" style="color: var(--fg-dim)">
      {t("voice.rules.editorAppendMode")}
    </span>
    <div class="rule-seg flex-wrap self-start" role="radiogroup" aria-label={t("voice.rules.editorAppendMode")}>
      {#each appendModeOptions as opt (opt.value)}
        <button
          type="button"
          class="rule-seg-btn"
          class:active={appendMode === opt.value}
          role="radio"
          aria-checked={appendMode === opt.value}
          onclick={() => (appendMode = opt.value)}
        >
          {t(opt.labelKey)}
        </button>
      {/each}
    </div>
    <p class="text-[11px] leading-snug" style="color: var(--fg-dim)">
      {appendHintText(appendMode)}
    </p>
  </div>

  <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
    <div class="flex flex-col gap-1">
      <label for="vr-title" class="text-xs font-medium" style="color: var(--fg-dim)">
        {t("voice.rules.editorDefaultTitle")}
      </label>
      <input
        id="vr-title"
        type="text"
        class="rule-input"
        placeholder={t("voice.rules.editorDefaultTitlePh")}
        bind:value={defaultTitle}
      />
    </div>

    <div class="flex flex-col gap-1">
      <label for="vr-folder" class="text-xs font-medium" style="color: var(--fg-dim)">
        {t("voice.rules.editorFolder")}
      </label>
      <select id="vr-folder" class="rule-select" bind:value={targetFolder}>
        <option value="">{t("voice.rules.editorNoFolder")}</option>
        {#if unmatchedSavedFolder}
          <option value={unmatchedSavedFolder}>{unmatchedSavedFolder}</option>
        {/if}
        {#each folderOptions as f (f.id)}
          <option value={f.id}>{f.label}</option>
        {/each}
      </select>
    </div>
  </div>

  <div class="flex flex-col gap-1">
    <label for="vr-tags" class="text-xs font-medium" style="color: var(--fg-dim)">
      {t("voice.rules.editorTags")}
    </label>
    <input
      id="vr-tags"
      type="text"
      class="rule-input"
      placeholder={t("voice.rules.editorTagsPh")}
      bind:value={tagsText}
    />
  </div>

  <div class="flex items-center justify-between gap-3 pt-0.5">
    <span class="text-[12.5px] font-medium" style="color: var(--fg)">
      {t("voice.rules.editorKeepRaw")}
    </span>
    <button
      type="button"
      class="rule-switch"
      role="switch"
      aria-checked={keepRaw}
      aria-label={t("voice.rules.editorKeepRaw")}
      onclick={() => (keepRaw = !keepRaw)}
    ></button>
  </div>

  {#if validationError}
    <p
      class="rounded-lg px-2.5 py-1.5 text-xs leading-snug"
      role="alert"
      style="background: var(--danger-soft); color: var(--danger-soft-fg)"
    >
      {validationError}
    </p>
  {/if}

  <div class="flex items-center justify-end gap-2 pt-1">
    <button type="button" class="rule-btn-secondary" onclick={oncancel}>
      {t("common.cancel")}
    </button>
    <button type="submit" class="rule-btn-primary">
      {t("common.save")}
    </button>
  </div>
</form>

<style>
  .rule-input,
  .rule-select {
    width: 100%;
    height: 34px;
    padding: 0 10px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    font-size: 0.8rem;
    outline: none;
    transition: border-color 0.12s;
  }
  .rule-input:focus,
  .rule-select:focus {
    border-color: var(--accent);
  }

  .rule-seg {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg);
  }
  .rule-seg-btn {
    padding: 0.28rem 0.6rem;
    border-radius: 7px;
    color: var(--fg-dim);
    font-size: 0.76rem;
    font-weight: 500;
    white-space: nowrap;
    transition: background 0.15s, color 0.15s, box-shadow 0.15s;
  }
  .rule-seg-btn:hover:not(.active) {
    color: var(--fg);
  }
  .rule-seg-btn.active {
    background: var(--bg-elevated);
    color: var(--accent-strong);
    font-weight: 600;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.14);
  }

  .rule-switch {
    width: 42px;
    height: 24px;
    border-radius: 9999px;
    background: rgba(15, 45, 45, 0.22);
    position: relative;
    transition: background 150ms;
    flex-shrink: 0;
  }
  :global([data-theme="dark"]) .rule-switch {
    background: rgba(255, 255, 255, 0.22);
  }
  .rule-switch::after {
    content: "";
    position: absolute;
    top: 3px;
    left: 3px;
    width: 18px;
    height: 18px;
    border-radius: 9999px;
    background: #ffffff;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.25);
    transition: transform 150ms cubic-bezier(0.2, 0, 0, 1);
  }
  .rule-switch[aria-checked="true"] {
    background: var(--accent);
  }
  .rule-switch[aria-checked="true"]::after {
    transform: translateX(18px);
  }

  .rule-btn-secondary {
    height: 32px;
    padding: 0 12px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    font-size: 0.78rem;
    font-weight: 500;
  }
  .rule-btn-secondary:hover {
    background: var(--bg-hover);
  }

  .rule-btn-primary {
    height: 32px;
    padding: 0 14px;
    border-radius: 8px;
    background: var(--accent);
    color: var(--accent-fg);
    font-size: 0.78rem;
    font-weight: 600;
  }
  .rule-btn-primary:hover {
    background: var(--accent-strong);
  }
</style>
