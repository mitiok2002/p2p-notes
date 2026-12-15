<script lang="ts">
  import { Monitor, Moon, Sun, X } from "@lucide/svelte";
  import { t } from "../lib/i18n";
  import { prefs, setFont, setLang, setTheme, type FontPref, type LangPref, type ThemePref } from "../lib/prefs";

  let {
    onclose,
  }: {
    onclose: () => void;
  } = $props();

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

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") onclose();
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
  role="dialog"
  aria-modal="true"
  tabindex="-1"
  onclick={(e) => {
    if (e.target === e.currentTarget) onclose();
  }}
>
  <div
    class="w-full max-w-md rounded-2xl border p-5 shadow-2xl"
    style="background: var(--bg-elevated); border-color: var(--border)"
  >
    <div class="mb-4 flex items-center justify-between">
      <h2 class="text-base font-semibold">{t("settings.title")}</h2>
      <button type="button" class="close-btn" title={t("common.close")} onclick={onclose}>
        <X size={17} />
      </button>
    </div>

    <div class="flex flex-col gap-4 text-sm">
      <!-- Language -->
      <div>
        <div class="mb-1.5 text-xs font-semibold tracking-wide uppercase" style="color: var(--fg-dim)">
          {t("settings.language")}
        </div>
        <div class="grid grid-cols-3 gap-1.5">
          {#each langOptions as opt (opt.value)}
            <button
              type="button"
              class="seg-btn"
              class:active={prefs.lang === opt.value}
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
        <div class="grid grid-cols-3 gap-1.5">
          {#each themeOptions as opt (opt.value)}
            <button
              type="button"
              class="seg-btn"
              class:active={prefs.theme === opt.value}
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
        <div class="grid grid-cols-3 gap-1.5">
          {#each fontOptions as opt (opt.value)}
            <button
              type="button"
              class="seg-btn"
              class:active={prefs.font === opt.value}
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
    </div>
  </div>
</div>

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
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
</style>
