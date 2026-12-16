<script lang="ts">
  import {
    ChevronDown,
    ChevronRight,
    Download,
    Moon,
    Palette,
    RefreshCw,
    Smartphone,
    Sun,
    X,
  } from "@lucide/svelte";
  import { formatSize, t } from "../lib/i18n";
  import { prefs, setFont, setLang, setTheme, type FontPref, type LangPref, type ThemePref } from "../lib/prefs";
  import { checkForUpdate, installUpdate, updater } from "../lib/updater.svelte";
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
</script>

<ModalDialog
  open={true}
  {onclose}
  titleId="settings-modal-title"
  maxWidthClass="max-w-md"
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
    class="flex flex-1 flex-col gap-4 overflow-y-auto p-4 text-sm"
    style={narrow ? "padding-bottom: calc(1.25rem + var(--safe-bottom))" : undefined}
  >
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

    <!-- Section 2: Updates -->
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
</ModalDialog>

<style>
  :global(dialog.np-dialog.np-dialog-flush) {
    padding: 0;
    background: var(--bg-side);
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  :global(dialog.np-dialog.np-dialog-flush:not([open])) {
    display: none;
  }
  :global(dialog.np-dialog.np-dialog-fullscreen.np-dialog-flush) {
    padding: 0;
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
</style>
