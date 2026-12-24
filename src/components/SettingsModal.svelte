<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    Check,
    ChevronDown,
    ChevronRight,
    Download,
    Folder as FolderIcon,
    Laptop,
    ListChecks,
    Mic,
    Moon,
    Palette,
    Pencil,
    Plus,
    RefreshCw,
    RotateCcw,
    Smartphone,
    Sun,
    Trash2,
    X,
  } from "@lucide/svelte";
  import {
    api,
    type AppInfo,
    type AppendMode,
    type BgSyncStatus,
    type Folder,
    type RuleAction,
    type VoiceModelInfo,
    type VoiceRule,
    type VoiceRuleResult,
    type VoiceRulesConfig,
  } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { toast } from "../lib/editor";
  import { formatDueDate, formatSize, formatSpeed, t, todayIso } from "../lib/i18n";
  import {
    prefs,
    setFont,
    setLang,
    setMoveCompletedTasks,
    setHideCompletedByDefault,
    setSuggestTrashCompletedList,
    setTheme,
    setVoiceAutoStop,
    setVoiceHotkey,
    setVoiceHotkeyGlobal,
    setVoiceMode,
    setVoiceSaveAudio,
    type FontPref,
    type LangPref,
    type ThemePref,
  } from "../lib/prefs";
  import { checkForUpdate, installUpdate, updater } from "../lib/updater.svelte";
  import {
    cancelVoiceDownload,
    deleteVoiceModel,
    downloadVoiceModel,
    eventToHotkeyString,
    formatHotkeyDisplay,
    refreshVoiceModels,
    refreshVoiceRules,
    resetVoiceRules,
    saveVoiceRules,
    selectVoiceModel,
    testVoiceRules,
    voiceState,
  } from "../lib/voice.svelte";
  import { sheetSwipe } from "../lib/sheetSwipe";
  import Devices from "./Devices.svelte";
  import ModalDialog from "./ModalDialog.svelte";
  import VoiceRuleEditor from "./VoiceRuleEditor.svelte";

  let {
    appVersion,
    narrow = false,
    folders = [],
    info = null,
    devicesTick = 0,
    onlineDevicesCount = 0,
    pairedDevicesCount = 0,
    subView = "main",
    onsubViewChange,
    onerror,
    onclose,
  }: {
    appVersion?: string;
    narrow?: boolean;
    folders?: Folder[];
    info?: AppInfo | null;
    devicesTick?: number;
    onlineDevicesCount?: number;
    pairedDevicesCount?: number;
    subView?: "main" | "devices";
    onsubViewChange?: (v: "main" | "devices") => void;
    onerror?: (e: unknown) => void;
    onclose: () => void;
  } = $props();

  let sheetDialogEl: HTMLDialogElement | undefined = $state();
  let sheetDestroyed = false;

  onDestroy(() => {
    sheetDestroyed = true;
    if (sheetDialogEl?.open) sheetDialogEl.close();
  });

  $effect(() => {
    if (!narrow || !sheetDialogEl) return;
    sheetDialogEl.setAttribute("closedby", "any");
    if (!sheetDialogEl.open) sheetDialogEl.showModal();
  });

  function setSubView(v: "main" | "devices") {
    onsubViewChange?.(v);
  }

  function handleSheetBackdropClick(e: MouseEvent) {
    if (!sheetDialogEl?.open || e.target !== sheetDialogEl) return;
    if (e.clientX === 0 && e.clientY === 0 && e.detail === 0) return;
    const rect = sheetDialogEl.getBoundingClientRect();
    const inside =
      e.clientX >= rect.left &&
      e.clientX <= rect.right &&
      e.clientY >= rect.top &&
      e.clientY <= rect.bottom;
    if (!inside) handleDialogClose();
  }

  let notesOpen = $state(false);
  let bgSync = $state<BgSyncStatus>({ supported: false, enabled: false });
  let bgSyncBusy = $state(false);
  let hotkeySyncBusy = $state(false);
  let editingRule = $state<{ rule: VoiceRule; isNew: boolean } | null>(null);
  let testerOpen = $state(false);
  let testInput = $state("");
  let testResult = $state<VoiceRuleResult | null>(null);
  let testRunning = $state(false);
  let testTimer: ReturnType<typeof setTimeout> | undefined;
  const rulesCfg = $derived(voiceState.rulesConfig);

  const busy = $derived(
    updater.status === "checking" ||
      updater.status === "downloading" ||
      updater.status === "verifying" ||
      updater.status === "installing",
  );

  const progressPct = $derived.by(() => {
    const p = updater.progress;
    if (!p || !p.totalBytes || p.totalBytes <= 0) return null;
    return Math.min(100, Math.round((p.downloadedBytes / p.totalBytes) * 100));
  });

  const progressLabel = $derived.by(() => {
    const p = updater.progress;
    if (!p) return "";
    if (progressPct !== null && p.totalBytes) {
      return `${progressPct}% (${formatSize(p.downloadedBytes)} / ${formatSize(p.totalBytes)})`;
    }
    return formatSize(p.downloadedBytes);
  });

  const langOptions: { value: LangPref; labelKey: "settings.langSystem" | "settings.langRu" | "settings.langEn" }[] = [
    { value: "system", labelKey: "settings.langSystem" },
    { value: "ru", labelKey: "settings.langRu" },
    { value: "en", labelKey: "settings.langEn" },
  ];

  const themeOptions: {
    value: ThemePref;
    labelKey: "settings.themeSystem" | "settings.themeDark" | "settings.themeLight";
  }[] = [
    { value: "system", labelKey: "settings.themeSystem" },
    { value: "dark", labelKey: "settings.themeDark" },
    { value: "light", labelKey: "settings.themeLight" },
  ];

  const activeThemeLabelKey = $derived(
    themeOptions.find((opt) => opt.value === prefs.theme)?.labelKey ?? "settings.themeSystem",
  );

  const fontOptions: {
    value: FontPref;
    labelKey: "settings.fontSans" | "settings.fontSerif" | "settings.fontMono";
    sampleFont: string;
  }[] = [
    { value: "sans", labelKey: "settings.fontSans", sampleFont: "var(--font-sans)" },
    {
      value: "serif",
      labelKey: "settings.fontSerif",
      sampleFont: '"New York", Georgia, "Charter", "Times New Roman", serif',
    },
    {
      value: "mono",
      labelKey: "settings.fontMono",
      sampleFont: 'ui-monospace, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace',
    },
  ];

  onMount(() => {
    void refreshVoiceModels();
    void refreshVoiceRules();
    api.bgSyncStatus().then((s) => { bgSync = s; }).catch(() => {});
    window.addEventListener("keydown", handleWindowKeydown, true);
    return () => {
      clearTimeout(testTimer);
      window.removeEventListener("keydown", handleWindowKeydown, true);
    };
  });

  async function toggleBgSync() {
    if (bgSyncBusy || !bgSync.supported) return;
    const next = !bgSync.enabled;
    bgSyncBusy = true;
    try {
      await api.setBgSync(next, t("app.name"), t("settings.bgSyncNotifText"));
      bgSync = { ...bgSync, enabled: next };
    } catch (e) {
      onerror?.(e);
    } finally {
      bgSyncBusy = false;
    }
  }

  onDestroy(() => {
    voiceState.capturingHotkey = false;
  });

  function handleDialogClose() {
    if (voiceState.capturingHotkey) {
      voiceState.capturingHotkey = false;
      return;
    }
    if (narrow && subView === "devices") {
      setSubView("main");
      return;
    }
    onclose();
  }

  const totalModelDiskBytes = $derived(
    voiceState.models.reduce((acc, m) => acc + (m.installed && !m.downloading ? m.disk_bytes : 0), 0),
  );

  function modelTitle(m: VoiceModelInfo): string {
    if (m.id === "gigaam-v3") return t("voice.model.gigaam.name");
    if (m.id === "parakeet-v3") return t("voice.model.parakeet.name");
    return m.name;
  }

  function modelDesc(m: VoiceModelInfo): string {
    if (m.id === "gigaam-v3") return t("voice.model.gigaam.desc");
    if (m.id === "parakeet-v3") return t("voice.model.parakeet.desc");
    return m.description;
  }

  function modelDownloadPct(m: VoiceModelInfo): number {
    const p = voiceState.downloadProgress[m.id];
    if (!p) return 0;
    if (p.phase === "verifying" || p.phase === "extracting" || p.phase === "done") return 100;
    const total = p.total_bytes ?? m.size_bytes;
    if (!total || total <= 0) return 0;
    return Math.min(100, Math.round((p.downloaded_bytes / total) * 100));
  }

  function modelPhaseLabel(m: VoiceModelInfo): string {
    const p = voiceState.downloadProgress[m.id];
    if (p?.phase === "verifying") return t("settings.voicePhaseVerifying");
    if (p?.phase === "extracting") return t("settings.voicePhaseExtracting");
    return t("settings.voicePhaseDownloading");
  }

  function modelProgressBytesLabel(m: VoiceModelInfo): string {
    const p = voiceState.downloadProgress[m.id];
    const total = p?.total_bytes ?? m.size_bytes;
    const dl = p?.downloaded_bytes ?? 0;
    return `${formatSize(dl)} / ${formatSize(total)}`;
  }

  async function syncGlobalHotkey(nextEnabled: boolean, nextShortcut: string) {
    hotkeySyncBusy = true;
    try {
      await api.setGlobalVoiceHotkey(nextEnabled, nextShortcut);
    } catch (e) {
      setVoiceHotkeyGlobal(false);
      const detail = typeof e === "string" ? e : e instanceof Error ? e.message : "";
      toast(detail ? `${t("settings.voiceHotkeyConflict")}: ${detail}` : t("settings.voiceHotkeyConflict"));
    } finally {
      hotkeySyncBusy = false;
    }
  }

  function handleVoiceHotkeyScope(global: boolean) {
    if (hotkeySyncBusy || prefs.voiceHotkeyGlobal === global) return;
    setVoiceHotkeyGlobal(global);
    void syncGlobalHotkey(global, prefs.voiceHotkey);
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (!voiceState.capturingHotkey) return;
    if (["Shift", "Control", "Alt", "Meta"].includes(e.key)) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      voiceState.capturingHotkey = false;
      return;
    }
    const next = eventToHotkeyString(e);
    if (next) {
      setVoiceHotkey(next);
      voiceState.capturingHotkey = false;
      if (prefs.voiceHotkeyGlobal) {
        void syncGlobalHotkey(true, next);
      }
    }
  }

  function actionLabel(action: RuleAction): string {
    if (action === "checklist") return t("voice.rules.action.checklist");
    if (action === "tasks") return t("voice.rules.action.tasks");
    return t("voice.rules.action.note");
  }

  function appendBadgeLabel(mode: AppendMode): string | null {
    if (mode === "append_matching") return t("voice.rules.appendBadge.append_matching");
    if (mode === "append_last") return t("voice.rules.appendBadge.append_last");
    return null;
  }

  function resolveFolderName(raw: string | null): string | null {
    if (!raw) return null;
    const trimmed = raw.trim();
    if (!trimmed) return null;
    const lower = trimmed.toLowerCase();
    return folders.find((f) => f.id === trimmed || f.name.trim().toLowerCase() === lower)?.name ?? trimmed;
  }

  function formatTriggersSummary(triggers: string[]): string {
    if (triggers.length <= 4) return triggers.join(", ");
    return `${triggers.slice(0, 4).join(", ")}…`;
  }

  async function updateRulesConfig(next: VoiceRulesConfig) {
    const saved = await saveVoiceRules(next);
    if (saved && testerOpen && testInput.trim()) {
      scheduleRuleTest(0);
    }
  }

  function toggleGlobalRuleSwitch(
    field: "enabled" | "clean_fillers" | "convert_numbers" | "keep_raw_transcript",
  ) {
    const cfg = voiceState.rulesConfig;
    if (!cfg) return;
    void updateRulesConfig({ ...cfg, [field]: !cfg[field] });
  }

  function toggleRuleEnabled(ruleId: string) {
    const cfg = voiceState.rulesConfig;
    if (!cfg || !cfg.enabled) return;
    void updateRulesConfig({
      ...cfg,
      rules: cfg.rules.map((r) => (r.id === ruleId ? { ...r, enabled: !r.enabled } : r)),
    });
  }

  function openAddRule() {
    editingRule = {
      isNew: true,
      rule: {
        id: `custom-${crypto.randomUUID().slice(0, 8)}`,
        name: "",
        enabled: true,
        builtin: false,
        triggers: [],
        action: "note",
        append_mode: "always_new",
        default_title: null,
        target_folder: null,
        tags: [],
        keep_raw: false,
      },
    };
  }

  function openEditRule(rule: VoiceRule) {
    editingRule = {
      isNew: false,
      rule: {
        ...rule,
        triggers: [...rule.triggers],
        tags: [...rule.tags],
      },
    };
  }

  async function handleSaveRule(savedRule: VoiceRule) {
    const cfg = voiceState.rulesConfig;
    if (!cfg || !editingRule) return;
    const rules = editingRule.isNew
      ? [...cfg.rules, savedRule]
      : cfg.rules.map((r) => (r.id === savedRule.id ? savedRule : r));
    const saved = await saveVoiceRules({ ...cfg, rules });
    if (saved) {
      editingRule = null;
      if (testerOpen && testInput.trim()) {
        scheduleRuleTest(0);
      }
    }
  }

  async function handleDeleteRule(rule: VoiceRule) {
    const cfg = voiceState.rulesConfig;
    if (!cfg || rule.builtin) return;
    if (
      await confirmAction({
        message: t("voice.rules.deleteConfirm", { name: rule.name }),
        confirmLabel: t("common.delete"),
        danger: true,
      })
    ) {
      await updateRulesConfig({
        ...cfg,
        rules: cfg.rules.filter((r) => r.id !== rule.id),
      });
    }
  }

  async function handleResetRules() {
    if (
      await confirmAction({
        message: t("voice.rules.resetConfirm"),
        confirmLabel: t("voice.rules.reset"),
        danger: true,
      })
    ) {
      editingRule = null;
      const cfg = await resetVoiceRules();
      if (cfg && testerOpen && testInput.trim()) {
        scheduleRuleTest(0);
      }
    }
  }

  async function runRuleTest(text: string) {
    const trimmed = text.trim();
    if (!trimmed) {
      testResult = null;
      return;
    }
    testRunning = true;
    const res = await testVoiceRules(trimmed);
    testRunning = false;
    if (testInput.trim() === trimmed) {
      testResult = res;
    }
  }

  function scheduleRuleTest(delay = 180) {
    clearTimeout(testTimer);
    if (!testInput.trim()) {
      testResult = null;
      return;
    }
    testTimer = setTimeout(() => {
      void runRuleTest(testInput);
    }, delay);
  }

  function applyTestPreset(text: string) {
    testInput = text;
    clearTimeout(testTimer);
    void runRuleTest(text);
  }
</script>

{#snippet settingsContent()}
  <div
    class="settings-scroll p-4 text-sm"
    style={narrow ? "padding-bottom: calc(1.25rem + var(--safe-bottom))" : undefined}
  >
    <div class="flex flex-col gap-4">
    {#if narrow}
      <!-- Mobile Devices entry card -->
      <button
        type="button"
        class="devices-entry-card flex w-full items-center gap-3 rounded-2xl border px-3.5 py-3 text-left transition-transform active:scale-[0.99]"
        style="background: var(--bg-elevated); border-color: var(--border);"
        onclick={() => setSubView("devices")}
      >
        <span
          class="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl"
          style="background: var(--accent-soft); color: var(--accent-strong);"
        >
          <Laptop size={18} />
        </span>
        <div class="min-w-0 flex-1">
          <div class="text-[14px] font-semibold leading-snug">{t("settings.devicesRow")}</div>
          <div class="mt-0.5 flex items-center gap-1.5 text-xs" style="color: var(--fg-dim);">
            {#if pairedDevicesCount > 0}
              <span
                class="inline-block h-2 w-2 shrink-0 rounded-full"
                style="background: {onlineDevicesCount > 0 ? 'var(--ok)' : 'var(--fg-dim)'};"
                aria-hidden="true"
              ></span>
              <span class="truncate">
                {onlineDevicesCount > 0 ? `${onlineDevicesCount} ${t("settings.devicesOnline")}` : t("devices.offline")}
              </span>
            {:else}
              <span class="truncate">{t("settings.devicesLocal")}</span>
            {/if}
          </div>
        </div>
        <span
          class="shrink-0 rounded-full px-2.5 py-0.5 text-[11px] font-semibold tabular-nums"
          style="background: var(--accent-soft); color: var(--accent-strong);"
        >
          {t("settings.devicesCount", { n: pairedDevicesCount })}
        </span>
        <ChevronRight size={16} class="shrink-0" style="color: var(--fg-dim);" />
      </button>
    {/if}

    {#if bgSync.supported}
      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border);"
      >
        <div class="flex items-center gap-3 px-3.5 py-3">
          <span
            class="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-xl"
            style="background: var(--accent-soft); color: var(--accent-strong);"
          >
            <RefreshCw size={18} />
          </span>
          <div class="min-w-0 flex-1">
            <div class="text-[14px] font-semibold leading-snug">{t("settings.bgSyncTitle")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim);">
              {t("settings.bgSyncDesc")}
            </div>
          </div>
          <button
            type="button"
            class="np-switch"
            role="switch"
            disabled={bgSyncBusy}
            aria-checked={bgSync.enabled}
            aria-label={t("settings.bgSyncTitle")}
            onclick={() => void toggleBgSync()}
          ></button>
        </div>
        {#if bgSync.enabled}
          <div
            class="border-t px-3.5 py-2.5 text-xs"
            style="border-color: var(--border); color: var(--fg-dim);"
          >
            {t("settings.bgSyncNotifHint")}
          </div>
        {/if}
      </div>
    {/if}

    <!-- Section 1: Appearance & Language -->
    <section class="flex flex-col gap-2">
      <div class="flex items-center gap-2 px-1">
        <span
          class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md"
          style="background: rgba(139, 92, 246, 0.14); color: var(--tok-kw)"
        >
          <Palette size={14} />
        </span>
        <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("settings.appearanceSection")}
        </span>
      </div>

      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border)"
      >
        <!-- Row 1: Theme -->
        <div class="flex items-center justify-between gap-3 px-3.5 py-3">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.theme")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t(activeThemeLabelKey)}</div>
          </div>

          <div class="theme-capsule" role="radiogroup" aria-label={t("settings.theme")}>
            {#each themeOptions as opt (opt.value)}
              <button
                type="button"
                class="theme-thumb"
                class:active={prefs.theme === opt.value}
                role="radio"
                aria-checked={prefs.theme === opt.value}
                aria-label={t(opt.labelKey)}
                title={t(opt.labelKey)}
                onclick={() => setTheme(opt.value)}
              >
                {#if opt.value === "system"}
                  <Smartphone size={15} />
                {:else if opt.value === "dark"}
                  <Moon size={15} />
                {:else}
                  <Sun size={15} />
                {/if}
              </button>
            {/each}
          </div>
        </div>

        <!-- Row 2: Language -->
        <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.language")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("settings.languageDesc")}</div>
          </div>

          <select
            class="pill-select shrink-0"
            aria-label={t("settings.language")}
            value={prefs.lang}
            onchange={(e) => setLang(e.currentTarget.value as LangPref)}
          >
            {#each langOptions as opt (opt.value)}
              <option value={opt.value}>{t(opt.labelKey)}</option>
            {/each}
          </select>
        </div>

        <!-- Row 3: Note Font -->
        <div
          class="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 border-t px-3.5 py-3"
          style="border-color: var(--border)"
        >
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.font")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("settings.fontDesc")}</div>
          </div>

          <div class="font-seg ml-auto shrink-0" role="radiogroup" aria-label={t("settings.font")}>
            {#each fontOptions as opt (opt.value)}
              <button
                type="button"
                class="font-seg-btn"
                class:active={prefs.font === opt.value}
                role="radio"
                aria-checked={prefs.font === opt.value}
                style="font-family: {opt.sampleFont}"
                onclick={() => setFont(opt.value)}
              >
                {t(opt.labelKey)}
              </button>
            {/each}
          </div>
        </div>

        <!-- Embedded Live Preview -->
        <div
          class="np-editor-body border-t px-3.5 py-3"
          style="border-color: var(--border); background: var(--bg-list)"
        >
          <div
            class="mb-1 text-[11px] font-medium tracking-wide uppercase"
            style="font-family: var(--font-sans); color: var(--fg-dim)"
          >
            {t("settings.previewCap")}
          </div>
          <div class="text-[15px] font-bold">{t("settings.previewTitle")}</div>
          <p class="mt-0.5 text-sm leading-relaxed" style="color: var(--fg-dim)">
            {t("settings.previewBody")}
          </p>
        </div>
      </div>
    </section>

    <!-- Section: Editor -->
    <section class="flex flex-col gap-2">
      <div class="flex items-center gap-2 px-1">
        <span
          class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md"
          style="background: var(--accent-soft); color: var(--accent-strong)"
        >
          <ListChecks size={14} />
        </span>
        <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("settings.editorSection")}
        </span>
      </div>

      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border)"
      >
        <div class="flex items-center justify-between gap-3 px-3.5 py-3">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.moveCompletedTasks")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
              {t("settings.moveCompletedTasksDesc")}
            </div>
          </div>
          <button
            type="button"
            class="np-switch"
            role="switch"
            aria-checked={prefs.moveCompletedTasks}
            aria-label={t("settings.moveCompletedTasks")}
            onclick={() => setMoveCompletedTasks(!prefs.moveCompletedTasks)}
          ></button>
        </div>

        <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.hideCompletedByDefault")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
              {t("settings.hideCompletedByDefaultDesc")}
            </div>
          </div>
          <button
            type="button"
            class="np-switch"
            role="switch"
            aria-checked={prefs.hideCompletedByDefault}
            aria-label={t("settings.hideCompletedByDefault")}
            onclick={() => setHideCompletedByDefault(!prefs.hideCompletedByDefault)}
          ></button>
        </div>

        <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.suggestTrashCompletedList")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
              {t("settings.suggestTrashCompletedListDesc")}
            </div>
          </div>
          <button
            type="button"
            class="np-switch"
            role="switch"
            aria-checked={prefs.suggestTrashCompletedList}
            aria-label={t("settings.suggestTrashCompletedList")}
            onclick={() => setSuggestTrashCompletedList(!prefs.suggestTrashCompletedList)}
          ></button>
        </div>
      </div>
    </section>

    <!-- Section 2: Voice & Speech Recognition -->
    <section class="flex flex-col gap-2">
      <div class="flex items-center gap-2 px-1">
        <span
          class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md"
          style="background: var(--accent-soft); color: var(--accent-strong)"
        >
          <Mic size={14} />
        </span>
        <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("settings.voiceSection")}
        </span>
      </div>

      <!-- Card 1: Input & Recording -->
      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border)"
      >
        {#if !narrow}
          <div class="flex items-center justify-between gap-3 px-3.5 py-3">
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("settings.voiceMode")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
                {t("settings.voiceModeDesc")}
              </div>
            </div>

            <div class="font-seg shrink-0" role="radiogroup" aria-label={t("settings.voiceMode")}>
              <button
                type="button"
                class="font-seg-btn"
                class:active={prefs.voiceMode === "hold"}
                role="radio"
                aria-checked={prefs.voiceMode === "hold"}
                onclick={() => setVoiceMode("hold")}
              >
                {t("settings.voiceModeHold")}
              </button>
              <button
                type="button"
                class="font-seg-btn"
                class:active={prefs.voiceMode === "tap"}
                role="radio"
                aria-checked={prefs.voiceMode === "tap"}
                onclick={() => setVoiceMode("tap")}
              >
                {t("settings.voiceModeTap")}
              </button>
            </div>
          </div>

          <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("settings.voiceHotkey")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("settings.voiceHotkeyDesc")}</div>
            </div>
            <div class="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                class="hotkey-btn"
                class:capturing={voiceState.capturingHotkey}
                onclick={() => (voiceState.capturingHotkey = !voiceState.capturingHotkey)}
              >
                {voiceState.capturingHotkey
                  ? t("settings.voiceHotkeyCapture")
                  : formatHotkeyDisplay(prefs.voiceHotkey)}
              </button>
              <button
                type="button"
                class="hotkey-reset-btn"
                title={t("settings.voiceHotkeyReset")}
                aria-label={t("settings.voiceHotkeyReset")}
                onclick={() => {
                  voiceState.capturingHotkey = false;
                  setVoiceHotkey("Alt+Space");
                  if (prefs.voiceHotkeyGlobal) {
                    void syncGlobalHotkey(true, "Alt+Space");
                  }
                }}
              >
                <RotateCcw size={13} />
              </button>
            </div>
          </div>

          <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("settings.voiceHotkeyScope")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("settings.voiceHotkeyScopeDesc")}</div>
            </div>
            <div class="font-seg shrink-0" role="radiogroup" aria-label={t("settings.voiceHotkeyScope")}>
              <button
                type="button"
                class="font-seg-btn"
                class:active={!prefs.voiceHotkeyGlobal}
                disabled={hotkeySyncBusy}
                role="radio"
                aria-checked={!prefs.voiceHotkeyGlobal}
                onclick={() => handleVoiceHotkeyScope(false)}
              >
                {t("settings.voiceHotkeyLocal")}
              </button>
              <button
                type="button"
                class="font-seg-btn"
                class:active={prefs.voiceHotkeyGlobal}
                disabled={hotkeySyncBusy}
                role="radio"
                aria-checked={prefs.voiceHotkeyGlobal}
                onclick={() => handleVoiceHotkeyScope(true)}
              >
                {t("settings.voiceHotkeyGlobal")}
              </button>
            </div>
          </div>
        {/if}

        <div class="flex items-center justify-between gap-3 px-3.5 py-3" class:border-t={!narrow} style="border-color: var(--border)">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.voiceAutoStop")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
              {narrow ? t("settings.voiceAutoStopShort") : t("settings.voiceAutoStopDesc")}
            </div>
          </div>
          <button
            type="button"
            class="np-switch"
            role="switch"
            aria-checked={prefs.voiceAutoStop}
            aria-label={t("settings.voiceAutoStop")}
            onclick={() => setVoiceAutoStop(!prefs.voiceAutoStop)}
          ></button>
        </div>

        <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.voiceSaveAudio")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
              {narrow ? t("settings.voiceSaveAudioShort") : t("settings.voiceSaveAudioDesc")}
            </div>
          </div>
          <button
            type="button"
            class="np-switch"
            role="switch"
            aria-checked={prefs.voiceSaveAudio}
            aria-label={t("settings.voiceSaveAudio")}
            onclick={() => setVoiceSaveAudio(!prefs.voiceSaveAudio)}
          ></button>
        </div>
      </div>

      <!-- Card 2: Local Rules -->
      <div class="mt-1 flex items-center justify-between gap-2 px-1">
        <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("settings.voiceRulesCard")}
        </span>
        <span class="model-badge">{t("settings.voiceRulesBadge")}</span>
      </div>

      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border)"
      >
        {#if rulesCfg}
          <div class="flex items-center justify-between gap-3 px-3.5 py-3">
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("voice.rules.enabled")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("voice.rules.enabledDesc")}</div>
            </div>
            <button
              type="button"
              class="np-switch"
              role="switch"
              aria-checked={rulesCfg.enabled}
              aria-label={t("voice.rules.enabled")}
              onclick={() => toggleGlobalRuleSwitch("enabled")}
            ></button>
          </div>

          <div
            class="flex items-center justify-between gap-3 border-t px-3.5 py-3"
            class:opacity-55={!rulesCfg.enabled}
            style="border-color: var(--border)"
          >
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("voice.rules.cleanFillers")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("voice.rules.cleanFillersDesc")}</div>
            </div>
            <button
              type="button"
              class="np-switch"
              role="switch"
              disabled={!rulesCfg.enabled}
              aria-checked={rulesCfg.clean_fillers}
              aria-label={t("voice.rules.cleanFillers")}
              onclick={() => toggleGlobalRuleSwitch("clean_fillers")}
            ></button>
          </div>

          <div
            class="flex items-center justify-between gap-3 border-t px-3.5 py-3"
            class:opacity-55={!rulesCfg.enabled}
            style="border-color: var(--border)"
          >
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("voice.convertNumbers")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("voice.convertNumbersDesc")}</div>
            </div>
            <button
              type="button"
              class="np-switch"
              role="switch"
              disabled={!rulesCfg.enabled}
              aria-checked={rulesCfg.convert_numbers}
              aria-label={t("voice.convertNumbers")}
              onclick={() => toggleGlobalRuleSwitch("convert_numbers")}
            ></button>
          </div>

          <div
            class="flex items-center justify-between gap-3 border-t px-3.5 py-3"
            class:opacity-55={!rulesCfg.enabled}
            style="border-color: var(--border)"
          >
            <div class="min-w-0">
              <div class="text-[13.5px] font-medium leading-snug">{t("voice.rules.keepRaw")}</div>
              <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">{t("voice.rules.keepRawDesc")}</div>
            </div>
            <button
              type="button"
              class="np-switch"
              role="switch"
              disabled={!rulesCfg.enabled}
              aria-checked={rulesCfg.keep_raw_transcript}
              aria-label={t("voice.rules.keepRaw")}
              onclick={() => toggleGlobalRuleSwitch("keep_raw_transcript")}
            ></button>
          </div>

          {#if editingRule}
            {#key editingRule.rule.id}
              <VoiceRuleEditor
                rule={editingRule.rule}
                {folders}
                isNew={editingRule.isNew}
                onsave={handleSaveRule}
                oncancel={() => (editingRule = null)}
              />
            {/key}
          {:else}
            {#each rulesCfg.rules as r (r.id)}
              {@const folderLabel = resolveFolderName(r.target_folder)}
              {@const appendBadge = appendBadgeLabel(r.append_mode)}
              <div
                class="flex items-start justify-between gap-2.5 border-t px-3.5 py-2.5"
                class:opacity-55={!rulesCfg.enabled || !r.enabled}
                style="border-color: var(--border)"
              >
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-[13.5px] font-medium leading-snug">{r.name}</span>
                    <span class="model-badge rec">{actionLabel(r.action)}</span>
                    {#if appendBadge}
                      <span class="model-badge">{appendBadge}</span>
                    {/if}
                  </div>
                  {#if r.triggers.length > 0}
                    <div class="mt-0.5 truncate text-xs" style="color: var(--fg-dim)">
                      {formatTriggersSummary(r.triggers)}
                    </div>
                  {/if}
                  {#if folderLabel || r.tags.length > 0}
                    <div class="mt-1 flex flex-wrap items-center gap-1">
                      {#if folderLabel}
                        <span class="rule-meta-chip">
                          <FolderIcon size={11} />
                          <span>{folderLabel}</span>
                        </span>
                      {/if}
                      {#each r.tags as tag (tag)}
                        <span class="rule-meta-chip">#{tag}</span>
                      {/each}
                    </div>
                  {/if}
                </div>

                <div class="flex shrink-0 items-center gap-1 pt-0.5">
                  <button
                    type="button"
                    class="np-switch"
                    role="switch"
                    disabled={!rulesCfg.enabled}
                    aria-checked={r.enabled}
                    aria-label={r.name}
                    onclick={() => toggleRuleEnabled(r.id)}
                  ></button>
                  <button
                    type="button"
                    class="rule-icon-btn"
                    title={t("voice.rules.editRule")}
                    aria-label={t("voice.rules.editRule")}
                    onclick={() => openEditRule(r)}
                  >
                    <Pencil size={13} />
                  </button>
                  {#if !r.builtin}
                    <button
                      type="button"
                      class="model-trash-btn"
                      title={t("voice.rules.deleteRule")}
                      aria-label={t("voice.rules.deleteRule")}
                      onclick={() => handleDeleteRule(r)}
                    >
                      <Trash2 size={14} />
                    </button>
                  {/if}
                </div>
              </div>
            {/each}

            <div
              class="flex flex-wrap items-center justify-between gap-2 border-t px-3.5 py-2.5"
              style="border-color: var(--border)"
            >
              <button type="button" class="check-btn" onclick={openAddRule}>
                <Plus size={13} />
                <span>{t("voice.rules.addRule")}</span>
              </button>
              <button type="button" class="check-btn" onclick={handleResetRules}>
                <RotateCcw size={13} />
                <span>{t("voice.rules.reset")}</span>
              </button>
            </div>
          {/if}

          <!-- Collapsible interactive rule tester -->
          <div class="border-t" style="border-color: var(--border)">
            <button
              type="button"
              class="flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left text-xs font-medium transition-colors hover:bg-[var(--bg-hover)]"
              style="color: var(--fg)"
              aria-expanded={testerOpen}
              onclick={() => (testerOpen = !testerOpen)}
            >
              <span>{t("voice.rules.testTitle")}</span>
              {#if testerOpen}
                <ChevronDown size={15} style="color: var(--fg-dim)" />
              {:else}
                <ChevronRight size={15} style="color: var(--fg-dim)" />
              {/if}
            </button>

            {#if testerOpen}
              <div
                class="flex flex-col gap-2.5 border-t px-3.5 py-3"
                style="border-color: var(--border); background: var(--bg-side)"
              >
                <div class="flex flex-wrap gap-1.5">
                  <button
                    type="button"
                    class="preset-chip"
                    onclick={() => applyTestPreset(t("voice.rules.testPreset1Text"))}
                  >
                    {t("voice.rules.testPreset1Label")}
                  </button>
                  <button
                    type="button"
                    class="preset-chip"
                    onclick={() => applyTestPreset(t("voice.rules.testPreset2Text"))}
                  >
                    {t("voice.rules.testPreset2Label")}
                  </button>
                  <button
                    type="button"
                    class="preset-chip"
                    onclick={() => applyTestPreset(t("voice.rules.testPreset3Text"))}
                  >
                    {t("voice.rules.testPreset3Label")}
                  </button>
                  <button
                    type="button"
                    class="preset-chip"
                    onclick={() => applyTestPreset(t("voice.rules.presetContinueText"))}
                  >
                    {t("voice.rules.presetContinueLabel")}
                  </button>
                </div>

                <input
                  type="text"
                  class="tester-input"
                  placeholder={t("voice.rules.testPlaceholder")}
                  bind:value={testInput}
                  oninput={() => scheduleRuleTest()}
                  onkeydown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      clearTimeout(testTimer);
                      void runRuleTest(testInput);
                    }
                  }}
                />

                {#if testRunning && !testResult}
                  <div class="text-xs" style="color: var(--fg-dim)">{t("common.loading")}</div>
                {:else if testResult}
                  {@const previewFolder = resolveFolderName(testResult.target_folder)}
                  {@const testAppendBadge = appendBadgeLabel(testResult.append_mode)}
                  {@const today = todayIso()}
                  <div
                    class="flex flex-col gap-2 rounded-xl border p-2.5 text-xs"
                    style="background: var(--bg); border-color: var(--border)"
                  >
                    <div class="flex flex-wrap items-center justify-between gap-1.5">
                      {#if testResult.rule_name}
                        <span class="font-semibold" style="color: var(--accent-strong)">
                          {t("voice.rules.testMatched", { name: testResult.rule_name })}
                        </span>
                        <div class="flex flex-wrap items-center gap-1">
                          {#if testResult.action}
                            <span class="model-badge rec">{actionLabel(testResult.action)}</span>
                          {/if}
                          {#if testAppendBadge}
                            <span class="model-badge">{testAppendBadge}</span>
                          {/if}
                        </div>
                      {:else}
                        <span class="font-medium" style="color: var(--fg-dim)">
                          {t("voice.rules.testNoMatch")}
                        </span>
                      {/if}
                    </div>

                    {#if testResult.title}
                      <div class="text-[13px] font-semibold leading-snug">{testResult.title}</div>
                    {/if}

                    {#if testResult.items.length > 0}
                      <ul class="flex flex-col gap-1">
                        {#each testResult.items as item, idx (idx)}
                          <li class="flex items-start gap-2">
                            <span
                              class="mt-0.5 inline-block h-3.5 w-3.5 shrink-0 rounded-[4px] border"
                              style="border-color: var(--fg-dim)"
                              aria-hidden="true"
                            ></span>
                            <span class="min-w-0 flex-1 leading-snug">{item.text}</span>
                            {#if item.due}
                              <span
                                class="shrink-0 rounded-full px-1.5 py-0.5 text-[10.5px] font-medium"
                                style={item.due < today
                                  ? "background: var(--danger-soft); color: var(--danger-soft-fg)"
                                  : item.due === today
                                    ? "background: var(--bg-sel); color: var(--sel-fg)"
                                    : "background: var(--bg-hover); color: var(--fg-dim)"}
                              >
                                {formatDueDate(item.due)}
                              </span>
                            {/if}
                          </li>
                        {/each}
                      </ul>
                    {:else}
                      <div class="leading-relaxed" style="color: var(--fg)">
                        {testResult.paragraphs.length > 0
                          ? testResult.paragraphs.join("\n")
                          : testResult.cleaned_text}
                      </div>
                    {/if}

                    {#if previewFolder || testResult.tags.length > 0}
                      <div class="flex flex-wrap items-center gap-1 pt-0.5">
                        {#if previewFolder}
                          <span class="rule-meta-chip">
                            <FolderIcon size={11} />
                            <span>{previewFolder}</span>
                          </span>
                        {/if}
                        {#each testResult.tags as tag (tag)}
                          <span class="rule-meta-chip">#{tag}</span>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        {:else}
          <div class="px-3.5 py-3 text-xs" style="color: var(--fg-dim)">{t("common.loading")}</div>
        {/if}
      </div>

      <!-- Card 3: Local ONNX Models -->
      <div class="mt-1 flex items-center justify-between gap-2 px-1">
        <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("settings.voiceModelsCard")}
        </span>
        <span class="text-xs tabular-nums" style="color: var(--fg-dim)">
          {t("settings.voiceDiskUsage", { size: formatSize(totalModelDiskBytes) })}
        </span>
      </div>

      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border)"
      >
        {#each voiceState.models as m, i (m.id)}
          {@const p = voiceState.downloadProgress[m.id]}
          {@const dlErr = voiceState.downloadErrors[m.id]}
          {@const speedBps = voiceState.downloadSpeedBps[m.id]}
          {@const isDownloading = m.downloading || (p != null && p.phase !== "done" && p.phase !== "error")}
          {@const isConnecting = isDownloading && (!p || (p.phase === "downloading" && p.downloaded_bytes === 0))}
          {@const pct = modelDownloadPct(m)}
          <div class="flex flex-col gap-2 px-3.5 py-3" class:border-t={i > 0} style="border-color: var(--border)">
            <div class="flex items-start justify-between gap-2.5">
              <div class="min-w-0 flex-1">
                <div class="text-[13.5px] font-semibold leading-snug">{modelTitle(m)}</div>
                <div class="mt-1 flex flex-wrap gap-1">
                  {#if m.recommended}
                    <span class="model-badge rec">{t("voice.badge.recommendedRu")}</span>
                  {:else}
                    <span class="model-badge">{m.languages}</span>
                  {/if}
                  <span class="model-badge">{t("voice.badge.punctuation")}</span>
                  <span class="model-badge">
                    {m.recommended ? t("voice.badge.fast") : t("voice.badge.highAccuracy")}
                  </span>
                  <span class="model-badge tabular-nums">
                    {m.disk_bytes > m.size_bytes
                      ? t("voice.diskSize", { dl: formatSize(m.size_bytes), disk: formatSize(m.disk_bytes) })
                      : formatSize(m.size_bytes)}
                  </span>
                </div>
                {#if !narrow}
                  <div class="mt-1.5 text-xs leading-relaxed" style="color: var(--fg-dim)">
                    {modelDesc(m)}
                  </div>
                {/if}
              </div>

              <div class="flex shrink-0 items-center gap-1.5">
                {#if isDownloading}
                  <button
                    type="button"
                    class="check-btn"
                    onclick={() => cancelVoiceDownload(m.id)}
                  >
                    {t("common.cancel")}
                  </button>
                {:else if !m.installed}
                  <button
                    type="button"
                    class="model-dl-btn"
                    onclick={() => downloadVoiceModel(m.id)}
                  >
                    {dlErr ? t("settings.voiceRetry") : t("settings.voiceDownload")}
                  </button>
                {:else}
                  {#if m.active}
                    <span class="model-status-active">
                      <Check size={12} />
                      <span>{t("settings.voiceActive")}</span>
                    </span>
                  {:else}
                    <button
                      type="button"
                      class="check-btn"
                      onclick={() => selectVoiceModel(m.id)}
                    >
                      {t("settings.voiceSelect")}
                    </button>
                  {/if}
                  <button
                    type="button"
                    class="model-trash-btn"
                    title={t("settings.voiceDeleteModel")}
                    aria-label={t("settings.voiceDeleteModel")}
                    onclick={async () => {
                      if (
                        await confirmAction({
                          message: t("settings.voiceDeleteModelConfirm", { name: modelTitle(m) }),
                          confirmLabel: t("common.delete"),
                          danger: true,
                        })
                      ) {
                        void deleteVoiceModel(m.id);
                      }
                    }}
                  >
                    <Trash2 size={14} />
                  </button>
                {/if}
              </div>
            </div>

            {#if isDownloading}
              <div class="flex flex-col gap-1">
                <div class="flex items-center justify-between gap-2 text-[11.5px]" style="color: var(--fg-dim)">
                  <span class="min-w-0 truncate tabular-nums">
                    {#if isConnecting}
                      {t("settings.voicePhaseConnecting")}
                    {:else if !p || p.phase === "downloading"}
                      {t("settings.voicePhaseDownloading")} {pct}%{speedBps ? ` · ${formatSpeed(speedBps)}` : ""}
                    {:else}
                      {modelPhaseLabel(m)}
                    {/if}
                  </span>
                  <span class="shrink-0 tabular-nums">
                    {isConnecting ? formatSize(m.size_bytes) : modelProgressBytesLabel(m)}
                  </span>
                </div>
                <progress
                  class="np-progress"
                  value={isConnecting || p?.phase === "verifying" || p?.phase === "extracting" ? undefined : pct}
                  max={100}
                ></progress>
              </div>
            {:else if !m.installed && dlErr}
              <div
                class="rounded-lg px-2.5 py-1.5 text-[11.5px] leading-snug break-words"
                role="alert"
                style="background: var(--danger-soft); color: var(--danger-soft-fg)"
              >
                {dlErr}
              </div>
            {/if}
          </div>
        {/each}
      </div>

      <div class="future-note">
        {t("settings.voiceFutureNote")}
      </div>
    </section>

    <!-- Section 3: Updates -->
    <section class="flex flex-col gap-2">
      <div class="flex items-center gap-2 px-1">
        <span
          class="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-md"
          style="background: var(--accent-soft); color: var(--accent-strong)"
        >
          <RefreshCw size={14} />
        </span>
        <span class="text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("update.section")}
        </span>
      </div>

      <div
        class="overflow-hidden rounded-2xl border"
        style="background: var(--bg-elevated); border-color: var(--border)"
      >
        <div class="flex items-center justify-between gap-3 px-3.5 py-3">
          <div class="min-w-0 flex-1">
            <div class="text-[13.5px] font-medium leading-snug">
              {t("update.currentVersion", { version: appVersion ?? "..." })}
            </div>
            {#if updater.status === "up-to-date"}
              <p class="mt-0.5 text-xs font-medium" role="status" aria-live="polite" style="color: var(--ok)">
                {t("update.upToDate")}
              </p>
            {:else if updater.status === "error" && !updater.available}
              <p class="mt-0.5 text-xs" role="alert" style="color: var(--danger)">
                {updater.error || t("update.error")}
              </p>
            {:else if updater.available}
              <p class="mt-0.5 text-xs font-medium" style="color: var(--accent-strong)">
                {t("update.available", { version: updater.available.version })}
              </p>
            {/if}
          </div>

          <button
            type="button"
            class="check-btn shrink-0"
            disabled={busy}
            onclick={() => checkForUpdate(false)}
          >
            <RefreshCw size={13} class={updater.status === "checking" ? "animate-spin" : ""} />
            <span>{updater.status === "checking" ? t("update.checking") : t("update.check")}</span>
          </button>
        </div>

        {#if updater.available}
          <div class="border-t p-3.5" style="border-color: var(--border); background: var(--accent-soft)">
            <div class="flex items-center justify-between gap-2">
              <span class="font-semibold" style="color: var(--accent-strong)">
                {t("update.available", { version: updater.available.version })}
              </span>
              {#if updater.available.notes?.trim()}
                <button
                  type="button"
                  class="inline-flex items-center gap-0.5 text-xs font-medium"
                  style="color: var(--accent-strong)"
                  aria-expanded={notesOpen}
                  onclick={() => (notesOpen = !notesOpen)}
                >
                  {#if notesOpen}
                    <ChevronDown size={14} />
                    <span>{t("update.hideNotes")}</span>
                  {:else}
                    <ChevronRight size={14} />
                    <span>{t("update.showNotes")}</span>
                  {/if}
                </button>
              {/if}
            </div>

            {#if notesOpen && updater.available.notes?.trim()}
              <div
                class="mt-2 max-h-40 overflow-y-auto rounded-lg border p-2.5 text-xs leading-relaxed whitespace-pre-wrap"
                style="border-color: var(--border); background: var(--bg); color: var(--fg)"
              >
                {updater.available.notes}
              </div>
            {/if}

            {#if updater.status === "downloading" || updater.status === "verifying" || updater.status === "installing"}
              <div class="mt-2.5">
                <div class="mb-1 text-xs" role="status" aria-live="polite" style="color: var(--fg)">
                  {#if updater.status === "downloading"}
                    {t("update.downloading", { progress: progressLabel })}
                  {:else if updater.status === "verifying"}
                    {t("update.verifying")}
                  {:else}
                    {t("update.installing")}
                  {/if}
                </div>
                <progress
                  class="np-progress"
                  value={updater.status === "downloading" && progressPct !== null ? progressPct : undefined}
                  max={100}
                  aria-label={t("update.section")}
                ></progress>
              </div>
            {:else if updater.status === "permission-needed"}
              <p class="mt-2 text-xs leading-relaxed" role="status" aria-live="polite" style="color: var(--warn-soft-fg)">
                {t("update.permissionHint")}
              </p>
              {#if updater.error}
                <p class="mt-1 text-xs" role="alert" style="color: var(--fg-dim)">{updater.error}</p>
              {/if}
            {:else if updater.status === "error" && updater.error}
              <p class="mt-2 text-xs" role="alert" style="color: var(--danger)">{updater.error}</p>
            {/if}

            <div class="mt-2.5 flex justify-end">
              <button
                type="button"
                class="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold disabled:opacity-50"
                style="background: var(--accent); color: var(--accent-fg)"
                disabled={busy}
                onclick={installUpdate}
              >
                <Download size={13} />
                <span>
                  {updater.status === "permission-needed" ? t("update.installAgain") : t("update.install")}
                </span>
              </button>
            </div>
          </div>
        {/if}
      </div>
    </section>
    </div>
  </div>
{/snippet}

{#if narrow}
  <dialog
    bind:this={sheetDialogEl}
    class="np-dialog np-dialog-sheet"
    aria-labelledby="settings-modal-title"
    use:sheetSwipe={onclose}
    oncancel={(e) => {
      e.preventDefault();
      handleDialogClose();
    }}
    onclose={() => {
      if (!sheetDestroyed) onclose();
    }}
    onclick={handleSheetBackdropClick}
  >
    <!-- Drag handle pill -->
    <div class="flex shrink-0 justify-center pt-2.5 pb-1" style="background: var(--bg-elevated);">
      <span class="h-1 w-10 rounded-full opacity-35" style="background: var(--fg-dim);" aria-hidden="true"></span>
    </div>

    {#if subView === "devices"}
      <div class="flex min-h-0 flex-1 flex-col overflow-hidden" style="background: var(--bg);">
        <Devices
          {info}
          narrow={true}
          embedded={true}
          tick={devicesTick}
          onback={() => setSubView("main")}
          onerror={(e) => onerror?.(e)}
        />
      </div>
    {:else}
      <div
        class="flex shrink-0 items-center justify-between gap-3 border-b px-4 pt-1 pb-3"
        style="background: var(--bg-elevated); border-color: var(--border);"
      >
        <div class="min-w-0">
          <h2 id="settings-modal-title" class="text-base font-semibold leading-tight">{t("settings.title")}</h2>
          <p class="mt-0.5 text-xs" style="color: var(--fg-dim)">Notes P2P · v{appVersion ?? "..."}</p>
        </div>
      </div>

      {@render settingsContent()}
    {/if}
  </dialog>
{:else}
  <ModalDialog
    open={true}
    onclose={handleDialogClose}
    titleId="settings-modal-title"
    maxWidthClass="max-w-lg"
    fullscreenOnNarrow={false}
    {narrow}
    flush={true}
  >
    <div
      class="flex shrink-0 items-center justify-between gap-3 border-b"
      style="background: var(--bg-elevated); border-color: var(--border); padding: 0.9rem 1rem"
    >
      <div class="min-w-0">
        <h2 id="settings-modal-title" class="text-base font-semibold leading-tight">{t("settings.title")}</h2>
        <p class="mt-0.5 text-xs" style="color: var(--fg-dim)">Notes P2P · v{appVersion ?? "..."}</p>
      </div>
      <button
        type="button"
        class="close-btn"
        title={t("common.close")}
        aria-label={t("common.close")}
        onclick={onclose}
      >
        <X size={16} />
      </button>
    </div>

    {@render settingsContent()}
  </ModalDialog>
{/if}

<style>
  :global(dialog.np-dialog.np-dialog-flush) {
    padding: 0;
    background: var(--bg-side);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  :global(dialog.np-dialog.np-dialog-flush:not(.np-dialog-fullscreen)) {
    height: min(680px, 86vh);
    height: min(680px, 86dvh);
    max-height: 86vh;
    max-height: 86dvh;
  }
  :global(dialog.np-dialog.np-dialog-flush:not([open])) {
    display: none;
  }
  :global(dialog.np-dialog.np-dialog-fullscreen.np-dialog-flush) {
    padding: 0;
  }
  .settings-scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }

  .close-btn {
    width: 32px;
    height: 32px;
    border-radius: 9999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: color 0.12s, background 0.12s;
  }
  .close-btn:hover {
    color: var(--fg);
  }

  .theme-capsule {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: 9999px;
    border: 1px solid var(--border);
    background: var(--bg-side);
    flex-shrink: 0;
  }
  .theme-thumb {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 28px;
    border-radius: 9999px;
    color: var(--fg-dim);
    transition: background 0.15s, color 0.15s, box-shadow 0.15s;
  }
  .theme-thumb:hover:not(.active) {
    color: var(--fg);
  }
  .theme-thumb.active {
    background: var(--bg-elevated);
    color: var(--accent-strong);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.16);
  }

  .pill-select {
    padding: 0.36rem 0.65rem;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-side);
    color: var(--fg);
    font-size: 0.8rem;
    font-weight: 500;
  }
  .pill-select:hover {
    background: var(--bg-hover);
  }

  .font-seg {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background: var(--bg-side);
  }
  .font-seg-btn {
    padding: 0.3rem 0.55rem;
    border-radius: 7px;
    color: var(--fg-dim);
    font-size: 0.76rem;
    font-weight: 500;
    white-space: nowrap;
    transition: background 0.15s, color 0.15s, box-shadow 0.15s;
  }
  .font-seg-btn:hover:not(.active) {
    color: var(--fg);
  }
  .font-seg-btn.active {
    background: var(--bg-elevated);
    color: var(--accent-strong);
    font-weight: 600;
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.14);
  }

  .check-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.4rem 0.7rem;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg-side);
    color: var(--fg);
    font-size: 0.75rem;
    font-weight: 500;
    white-space: nowrap;
    transition: background 0.12s;
  }
  .check-btn:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .check-btn:disabled {
    opacity: 0.55;
  }

  .hotkey-btn {
    min-width: 96px;
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-side);
    color: var(--fg);
    font-family: ui-monospace, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace;
    font-size: 0.78rem;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .hotkey-btn:hover {
    background: var(--bg-hover);
  }
  .hotkey-btn.capturing {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-strong);
  }
  .hotkey-reset-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .hotkey-reset-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }

  .rule-icon-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .rule-icon-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .rule-meta-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 1px 7px;
    border-radius: 9999px;
    background: var(--bg-side);
    border: 1px solid var(--border);
    color: var(--fg-dim);
    font-size: 11px;
    font-weight: 500;
  }
  .preset-chip {
    padding: 3px 9px;
    border-radius: 9999px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    font-size: 11.5px;
    font-weight: 500;
    transition: background 0.12s, border-color 0.12s;
  }
  .preset-chip:hover {
    background: var(--bg-hover);
    border-color: var(--accent);
  }
  .tester-input {
    width: 100%;
    height: 34px;
    padding: 0 10px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    font-size: 0.8rem;
    outline: none;
  }
  .tester-input:focus {
    border-color: var(--accent);
  }

  .model-badge {
    font-size: 11px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 9999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
  }
  .model-badge.rec {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
  .model-dl-btn {
    height: 30px;
    padding: 0 11px;
    border-radius: 8px;
    background: var(--accent);
    color: var(--accent-fg);
    font-size: 0.75rem;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    white-space: nowrap;
  }
  .model-dl-btn:hover {
    background: var(--accent-strong);
  }
  .model-status-active {
    height: 28px;
    padding: 0 9px;
    border-radius: 9999px;
    background: rgba(21, 128, 61, 0.12);
    color: var(--ok);
    font-size: 0.74rem;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }
  :global([data-theme="dark"]) .model-status-active {
    background: rgba(74, 222, 128, 0.16);
  }
  .model-trash-btn {
    width: 30px;
    height: 30px;
    border-radius: 8px;
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .model-trash-btn:hover {
    background: var(--danger-soft);
    color: var(--danger);
  }
  .future-note {
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px dashed var(--border);
    font-size: 12px;
    color: var(--fg-dim);
    line-height: 1.45;
  }
</style>
