<script lang="ts">
  import { ChevronDown, ChevronRight, Download, Monitor, Moon, RefreshCw, Sun, X } from "@lucide/svelte";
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
    labelKey: "settings.themeSystem" | "settings.themeLight" | "settings.themeDark";
  }[] = [
    { value: "system", labelKey: "settings.themeSystem" },
    { value: "light", labelKey: "settings.themeLight" },
    { value: "dark", labelKey: "settings.themeDark" },
  ];

  const fontOptions: {
    value: FontPref;
    labelKey: "settings.fontSans" | "settings.fontSerif" | "settings.fontMono";
    sampleFont: string;
  }[] = [
    { value: "sans", labelKey: "settings.fontSans", sampleFont: "var(--font-sans)" },
    { value: "serif", labelKey: "settings.fontSerif", sampleFont: '"New York", Georgia, "Charter", serif' },
    { value: "mono", labelKey: "settings.fontMono", sampleFont: 'ui-monospace, "SF Mono", Menlo, monospace' },
  ];
</script>

<ModalDialog
  open={true}
  {onclose}
  titleId="settings-modal-title"
  maxWidthClass="max-w-md"
  fullscreenOnNarrow={true}
  {narrow}
>
  <div class="mb-4 flex items-center justify-between">
    <h2 id="settings-modal-title" class="text-base font-semibold">{t("settings.title")}</h2>
    <button
      type="button"
      class="close-btn"
      title={t("common.close")}
      aria-label={t("common.close")}
      onclick={onclose}
    >
      <X size={17} />
    </button>
  </div>

  <div class="flex flex-col gap-4 text-sm">
    <!-- Language -->
    <div>
      <div class="mb-1.5 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
        {t("settings.language")}
      </div>
      <div class="grid grid-cols-3 gap-1.5" role="radiogroup" aria-label={t("settings.language")}>
        {#each langOptions as opt (opt.value)}
          <button
            type="button"
            class="seg-btn"
            class:active={prefs.lang === opt.value}
            role="radio"
            aria-checked={prefs.lang === opt.value}
            onclick={() => setLang(opt.value)}
          >
            {t(opt.labelKey)}
          </button>
        {/each}
      </div>
    </div>

    <!-- Theme -->
    <div>
      <div class="mb-1.5 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
        {t("settings.theme")}
      </div>
      <div class="grid grid-cols-3 gap-1.5" role="radiogroup" aria-label={t("settings.theme")}>
        {#each themeOptions as opt (opt.value)}
          <button
            type="button"
            class="seg-btn"
            class:active={prefs.theme === opt.value}
            role="radio"
            aria-checked={prefs.theme === opt.value}
            onclick={() => setTheme(opt.value)}
          >
            {#if opt.value === "system"}
              <Monitor size={14} />
            {:else if opt.value === "light"}
              <Sun size={14} />
            {:else}
              <Moon size={14} />
            {/if}
            <span>{t(opt.labelKey)}</span>
          </button>
        {/each}
      </div>
    </div>

    <!-- Note Font -->
    <div>
      <div class="mb-1.5 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
        {t("settings.font")}
      </div>
      <div class="grid grid-cols-3 gap-1.5" role="radiogroup" aria-label={t("settings.font")}>
        {#each fontOptions as opt (opt.value)}
          <button
            type="button"
            class="seg-btn"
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

      <!-- Live preview -->
      <div
        class="np-editor-body mt-2.5 rounded-xl border p-3.5"
        style="border-color: var(--border); background: var(--bg-list)"
      >
        <div class="text-base font-bold">{t("settings.previewTitle")}</div>
        <p class="mt-1 text-sm leading-relaxed" style="color: var(--fg-dim)">
          {t("settings.previewBody")}
        </p>
      </div>
    </div>

    <!-- Updates -->
    <div class="border-t pt-4" style="border-color: var(--border)">
      <div class="mb-2 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
        {t("update.section")}
      </div>

      <div class="flex items-center justify-between gap-2">
        <span class="text-xs" style="color: var(--fg-dim)">
          {t("update.currentVersion", { version: appVersion ?? "..." })}
        </span>
        <button
          type="button"
          class="seg-btn shrink-0 !px-2.5 !py-1.5 text-xs"
          disabled={busy}
          onclick={() => checkForUpdate(false)}
        >
          <RefreshCw size={13} class={updater.status === "checking" ? "animate-spin" : ""} />
          <span>{updater.status === "checking" ? t("update.checking") : t("update.check")}</span>
        </button>
      </div>

      {#if updater.status === "up-to-date"}
        <p class="mt-2 text-xs font-medium" role="status" aria-live="polite" style="color: var(--ok)">
          {t("update.upToDate")}
        </p>
      {:else if updater.status === "error" && !updater.available}
        <p class="mt-2 text-xs" role="alert" style="color: var(--danger)">
          {updater.error || t("update.error")}
        </p>
      {/if}

      {#if updater.available}
        <div
          class="mt-3 rounded-xl border p-3"
          style="border-color: var(--accent); background: var(--accent-soft)"
        >
          <div class="flex items-center justify-between gap-2">
            <span class="font-semibold" style="color: var(--accent-strong)">
              {t("update.available", { version: updater.available.version })}
            </span>
            {#if updater.available.notes?.trim()}
              <button
                type="button"
                class="inline-flex items-center gap-0.5 text-xs font-medium"
                style="color: var(--accent-strong)"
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
              <div
                class="h-1.5 w-full overflow-hidden rounded-full"
                style="background: var(--border)"
                role="progressbar"
                aria-valuenow={progressPct ?? undefined}
                aria-valuemin={0}
                aria-valuemax={100}
              >
                <div
                  class="h-full rounded-full transition-all duration-150 {updater.status !== 'downloading' ||
                  progressPct === null
                    ? 'animate-pulse'
                    : ''}"
                  style="background: var(--accent); width: {updater.status === 'downloading'
                    ? progressPct !== null
                      ? `${progressPct}%`
                      : '45%'
                    : '100%'}"
                ></div>
              </div>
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
  </div>
</ModalDialog>

<style>
  .close-btn {
    padding: 5px;
    border-radius: 7px;
    color: var(--fg-dim);
  }
  .close-btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .seg-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.35rem;
    padding: 0.45rem 0.5rem;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--fg);
    font-size: 0.82rem;
    font-weight: 500;
  }
  .seg-btn:hover {
    background: var(--bg-hover);
  }
  .seg-btn.active {
    border-color: var(--accent);
    background: var(--bg-sel);
    color: var(--sel-fg);
    font-weight: 600;
  }
</style>
