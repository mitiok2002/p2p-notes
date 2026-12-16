<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    Check,
    ChevronDown,
    ChevronRight,
    Download,
    Mic,
    Moon,
    Palette,
    RefreshCw,
    RotateCcw,
    Smartphone,
    Sun,
    Trash2,
    X,
  } from "@lucide/svelte";
  import type { VoiceModelInfo } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatSize, formatSpeed, t } from "../lib/i18n";
  import {
    prefs,
    setFont,
    setLang,
    setTheme,
    setVoiceAutoStop,
    setVoiceHotkey,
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
    selectVoiceModel,
    voiceState,
  } from "../lib/voice.svelte";
  import ModalDialog from "./ModalDialog.svelte";

  let {
    appVersion,
    narrow = false,
    onclose,
  }: {
    appVersion?: string;
    narrow?: boolean;
    onclose: () => void;
  } = $props();

  let notesOpen = $state(false);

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
    window.addEventListener("keydown", handleWindowKeydown, true);
    return () => {
      window.removeEventListener("keydown", handleWindowKeydown, true);
    };
  });

  onDestroy(() => {
    voiceState.capturingHotkey = false;
  });

  function handleDialogClose() {
    if (voiceState.capturingHotkey) {
      voiceState.capturingHotkey = false;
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
    }
  }
</script>

<ModalDialog
  open={true}
  onclose={handleDialogClose}
  titleId="settings-modal-title"
  maxWidthClass="max-w-lg"
  fullscreenOnNarrow={true}
  {narrow}
  flush={true}
>
  <div
    class="flex shrink-0 items-center justify-between gap-3 border-b"
    style="background: var(--bg-elevated); border-color: var(--border); padding: {narrow
      ? 'calc(0.85rem + var(--safe-top)) 1rem 0.85rem'
      : '0.9rem 1rem'}"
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

  <div
    class="settings-scroll p-4 text-sm"
    style={narrow ? "padding-bottom: calc(1.25rem + var(--safe-bottom))" : undefined}
  >
    <div class="flex flex-col gap-4">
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
        <div class="flex items-center justify-between gap-3 px-3.5 py-3">
          <div class="min-w-0">
            <div class="text-[13.5px] font-medium leading-snug">{t("settings.voiceMode")}</div>
            <div class="mt-0.5 text-xs" style="color: var(--fg-dim)">
              {narrow ? t("settings.voiceModeShortDesc") : t("settings.voiceModeDesc")}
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
              {narrow ? t("settings.voiceModeHoldShort") : t("settings.voiceModeHold")}
            </button>
            <button
              type="button"
              class="font-seg-btn"
              class:active={prefs.voiceMode === "tap"}
              role="radio"
              aria-checked={prefs.voiceMode === "tap"}
              onclick={() => setVoiceMode("tap")}
            >
              {narrow ? t("settings.voiceModeTapShort") : t("settings.voiceModeTap")}
            </button>
          </div>
        </div>

        {#if !narrow}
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
                }}
              >
                <RotateCcw size={13} />
              </button>
            </div>
          </div>
        {/if}

        <div class="flex items-center justify-between gap-3 border-t px-3.5 py-3" style="border-color: var(--border)">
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

      <!-- Card 2: Local ONNX Models -->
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
</ModalDialog>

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

  .np-switch {
    width: 42px;
    height: 24px;
    border-radius: 9999px;
    background: rgba(15, 45, 45, 0.22);
    position: relative;
    transition: background 150ms;
    flex-shrink: 0;
  }
  :global([data-theme="dark"]) .np-switch {
    background: rgba(255, 255, 255, 0.22);
  }
  .np-switch::after {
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
  .np-switch[aria-checked="true"] {
    background: var(--accent);
  }
  .np-switch[aria-checked="true"]::after {
    transform: translateX(18px);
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
