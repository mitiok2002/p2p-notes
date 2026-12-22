<script lang="ts">
  import { onMount } from "svelte";
  import {
    ChevronLeft,
    Download,
    Eye,
    EyeOff,
    Fingerprint,
    KeyRound,
    Lock,
    Menu,
    Printer,
    QrCode,
    Settings,
    ShieldCheck,
  } from "@lucide/svelte";
  import { api, errorText, passwordScore, type BioStatus, type PickedFile, type VaultStatus } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { t } from "../lib/i18n";
  import { printRecoverySheet, saveRecoverySheet } from "../lib/recoverySheet";

  let {
    status,
    narrow,
    showDrawerToggle = false,
    hasUpdate = false,
    onopenDrawer,
    onopenSettings,
    onback: _onback,
    onopened,
    hold,
  }: {
    status: VaultStatus;
    narrow: boolean;
    showDrawerToggle?: boolean;
    hasUpdate?: boolean;
    onopenDrawer?: () => void;
    onopenSettings?: () => void;
    onback: () => void;
    onopened: () => void;
    /** Keeps this screen up while the recovery words are shown (the vault is already open). */
    hold: (on: boolean) => void;
  } = $props();

  type Mode = "create" | "words" | "unlock" | "recover" | "restore" | "bioPrompt";
  const BIO_PROMPTED_KEY = "notes-p2p-bio-prompted";
  let modeOverride = $state<Mode | null>(null);
  const mode = $derived<Mode>(modeOverride ?? (status.exists ? "unlock" : "create"));
  let password = $state("");
  let confirm2 = $state("");
  let showPw = $state(false);
  let wordCount = $state<12 | 24>(12);
  let words = $state("");
  let recoveryWords = $state<string[]>([]);
  let saved = $state(false);
  let busy = $state(false);
  let sheetBusy = $state(false);
  let sheetMsg = $state<string | null>(null);
  let error = $state<string | null>(null);
  let info = $state<string | null>(null);
  let bio = $state<BioStatus | null>(null);
  let backupFile = $state<PickedFile | null>(null);
  let unlockInput = $state<HTMLInputElement | null>(null);
  let narrowRootEl = $state<HTMLDivElement | null>(null);
  let largeTitleEl = $state<HTMLHeadingElement | null>(null);
  let scrollEl = $state<HTMLDivElement | null>(null);
  let scrolled = $state(false);

  function updateScrollProgress(top: number) {
    const h1H = largeTitleEl?.offsetHeight || 40;
    const outP = Math.max(0, Math.min(1, (top - 4) / Math.max(24, h1H * 0.65)));
    const inP = Math.max(0, Math.min(1, (top - h1H * 0.62) / 28));
    narrowRootEl?.style.setProperty("--list-title-out", outP.toFixed(3));
    narrowRootEl?.style.setProperty("--list-title-in", inP.toFixed(3));
    const isScrolled = top > 24;
    if (isScrolled !== scrolled) scrolled = isScrolled;
  }

  const isAndroid = /android/i.test(navigator.userAgent);

  const score = $derived(passwordScore(password));
  const scoreKeys = ["vault.score0", "vault.score1", "vault.score2", "vault.score3", "vault.score4"] as const;

  $effect(() => {
    if (!narrow && mode === "unlock") {
      unlockInput?.focus();
    }
  });

  function switchMode(next: "recover" | "unlock" | null) {
    password = "";
    confirm2 = "";
    words = "";
    showPw = false;
    error = null;
    if (next === null) backupFile = null;
    modeOverride = next;
  }

  onMount(() => {
    // offer the fingerprint right away, like other password apps — once the app is on screen
    const once = () => {
      if (document.visibilityState !== "visible") return;
      document.removeEventListener("visibilitychange", once);
      if (mode === "unlock" && bio?.enabled && bio.available) unlockBio();
    };
    api
      .bioStatus()
      .catch(() => null)
      .then((b) => {
        bio = b;
        if (mode === "unlock" && b?.enabled && b.available && /android/i.test(navigator.userAgent)) {
          if (document.visibilityState === "visible") unlockBio();
          else document.addEventListener("visibilitychange", once);
        }
      });
    return () => document.removeEventListener("visibilitychange", once);
  });

  async function run(f: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await f();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  const create = () =>
    run(async () => {
      if (password !== confirm2) throw t("vault.pwMismatch");
      if (score < 2 && !(await confirmAction({ message: t("vault.weakConfirm"), confirmLabel: t("common.confirm") }))) return;
      hold(true);
      let w: string;
      try {
        w = await api.vaultCreate(password, wordCount);
      } catch (e) {
        hold(false);
        throw e;
      }
      recoveryWords = w.trim().split(/\s+/);
      saved = false;
      sheetMsg = null;
      password = confirm2 = "";
      modeOverride = "words";
    });

  async function printSheet() {
    sheetBusy = true;
    error = null;
    try {
      await printRecoverySheet(recoveryWords);
    } catch (e) {
      error = errorText(e);
    } finally {
      sheetBusy = false;
    }
  }

  async function saveSheet() {
    sheetBusy = true;
    error = null;
    sheetMsg = null;
    try {
      const where = await saveRecoverySheet(recoveryWords);
      if (where) sheetMsg = t("vault.sheetSaved", { where });
    } catch (e) {
      error = errorText(e);
    } finally {
      sheetBusy = false;
    }
  }

  const scanRecoveryQr = () =>
    run(async () => {
      const scanned = await api.scanQr();
      if (scanned && scanned.trim()) words = scanned.trim();
    });

  function wasBioPrompted(): boolean {
    try {
      return localStorage.getItem(BIO_PROMPTED_KEY) === "1";
    } catch {
      return false;
    }
  }

  function markBioPrompted(): void {
    try {
      localStorage.setItem(BIO_PROMPTED_KEY, "1");
    } catch {
      // ignore storage errors
    }
  }

  async function finishOpened() {
    if (!wasBioPrompted()) {
      hold(true);
      const b = await api.bioStatus().catch(() => bio);
      if (b) bio = b;
      if (b?.available && !b?.enabled) {
        error = null;
        modeOverride = "bioPrompt";
        return;
      }
    }
    modeOverride = null;
    hold(false);
    onopened();
  }

  async function enableBioNow() {
    busy = true;
    error = null;
    try {
      await api.bioEnable();
      markBioPrompted();
      modeOverride = null;
      hold(false);
      onopened();
    } catch (e) {
      const txt = errorText(e);
      if (!/cancel|отмен/i.test(txt)) error = txt;
    } finally {
      busy = false;
    }
  }

  function skipBioPrompt() {
    markBioPrompted();
    modeOverride = null;
    hold(false);
    onopened();
  }

  const unlock = () =>
    run(async () => {
      hold(true);
      try {
        await api.vaultUnlock(password);
      } catch (e) {
        hold(false);
        throw e;
      }
      password = "";
      await finishOpened();
    });

  async function unlockBio() {
    busy = true;
    error = null;
    try {
      await api.bioUnlock();
      onopened();
    } catch (e) {
      // closing the fingerprint sheet is not an error
      const txt = errorText(e);
      if (!/cancel|отмен/i.test(txt)) error = txt;
    } finally {
      busy = false;
    }
  }

  const recover = () =>
    run(async () => {
      if (password !== confirm2) throw t("vault.pwMismatch");
      hold(true);
      try {
        await api.vaultUnlockRecovery(words, password);
      } catch (e) {
        hold(false);
        throw e;
      }
      words = password = confirm2 = "";
      await finishOpened();
    });

  const pickBackup = () =>
    run(async () => {
      backupFile = await api.pickFile("backup");
      if (backupFile) modeOverride = "restore";
    });

  const restore = () =>
    run(async () => {
      const s = await api.restoreBackup(backupFile!, password);
      info = t("vault.restoredInfo", { docs: s.docs, vault_packets: s.vault_packets, blobs: s.blobs });
      let unlocked = false;
      hold(true);
      try {
        await api.vaultUnlock(password);
        unlocked = true;
      } catch {
        hold(false);
      }
      password = "";
      backupFile = null;
      if (unlocked) await finishOpened();
      else {
        modeOverride = null;
        hold(false);
        onopened();
      }
    });
</script>

<div bind:this={narrowRootEl} class="relative flex h-full min-h-0 flex-col {narrow ? '' : 'safe-top'}" style={narrow ? "background: var(--bg-list);" : undefined}>
  {#if narrow}
    <!-- Sticky Top Bar: back (recover/restore) + collapsing title + Settings circle -->
    <div
      class="absolute inset-x-0 top-0 z-20 px-4 pb-2 transition-[background-color,opacity] duration-200 ease-[var(--ease-out)]"
      class:np-sticky-blur={scrolled}
      style="padding-top: calc(var(--safe-top) + 6px); background: {scrolled ? 'var(--np-blur-grad)' : 'transparent'};"
    >
      <div class="flex h-11 items-center justify-between gap-2">
        <div class="flex min-w-0 items-center gap-2">
          {#if mode === "recover" || mode === "restore"}
            <button
              type="button"
              class="np-circle-btn"
              onclick={() => switchMode(mode === "recover" ? "unlock" : null)}
              title={t("common.back")}
              aria-label={t("common.back")}
            >
              <ChevronLeft size={19} />
            </button>
          {/if}
          <h2
            class="np-list-sticky-title truncate text-lg font-bold tracking-tight {scrolled
              ? ''
              : 'pointer-events-none'}"
          >
            {t("vault.title")}
          </h2>
        </div>

        {#if onopenSettings}
          <button
            type="button"
            class="np-circle-btn relative"
            aria-label={t("sidebar.settings")}
            title={t("sidebar.settings")}
            onclick={onopenSettings}
          >
            <Settings size={18} />
            {#if hasUpdate}
              <span class="update-dot" aria-hidden="true"></span>
            {/if}
          </button>
        {/if}
      </div>
    </div>
  {:else}
    <header class="flex h-12 shrink-0 items-center gap-2 border-b px-3" style="border-color: var(--border)">
      {#if showDrawerToggle}
        <button
          type="button"
          class="btn"
          aria-label={t("nav.folders")}
          title={t("nav.folders")}
          onclick={() => onopenDrawer?.()}
        >
          <Menu size={18} />
        </button>
      {/if}
      <h1 class="text-base font-semibold">{t("vault.title")}</h1>
    </header>
  {/if}

  <div
    bind:this={scrollEl}
    class="min-h-0 flex-1 overflow-y-auto {narrow ? 'no-scrollbar' : ''}"
    onscroll={() => {
      if (narrow) updateScrollProgress(scrollEl?.scrollTop ?? 0);
    }}
  >
    <div
      class="mx-auto flex max-w-md flex-col gap-4 {narrow ? 'px-4' : 'px-5 pt-8'} text-sm"
      style={narrow
        ? "padding-top: calc(var(--safe-top) + 58px); padding-bottom: calc(6.5rem + var(--safe-bottom));"
        : "padding-bottom: calc(1.25rem + var(--safe-bottom))"}
    >
      {#if narrow}
        <div class="mb-1 px-0.5">
          <h1
            bind:this={largeTitleEl}
            class="np-list-large-title text-[32px] leading-tight font-bold tracking-tight"
          >{t("vault.title")}</h1>
        </div>
      {/if}
      <div
        class={narrow ? "flex flex-col gap-4 rounded-[24px] p-6" : "flex flex-col gap-4"}
        style={narrow ? "background: var(--bg-card); box-shadow: var(--np-btn-shadow);" : undefined}
      >
      {#if mode === "create"}
        <div class="flex flex-col items-center gap-2 text-center">
          <ShieldCheck size={40} style="color: var(--accent-strong)" />
          <h2 class="text-lg font-semibold">{t("vault.createTitle")}</h2>
          <p style="color: var(--fg-dim)">{t("vault.createDesc")}</p>
        </div>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), create())}>
          <div class="relative flex items-center">
            <input
              class="field w-full pr-10"
              type={showPw ? "text" : "password"}
              placeholder={t("vault.masterPw")}
              aria-label={t("vault.masterPw")}
              bind:value={password}
              autocomplete="new-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw}
              onclick={() => (showPw = !showPw)}
            >
              {#if showPw}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          {#if password}
            <div class="flex flex-col gap-1 text-xs">
              <div class="flex items-center gap-2">
                <meter
                  class="np-meter min-w-0 flex-1"
                  min="0"
                  max="4"
                  low="2"
                  high="3"
                  optimum="4"
                  value={score}
                  aria-label={t("vault.masterPw")}
                ></meter>
                <span class="shrink-0" style="color: var(--fg-dim)">{t(scoreKeys[score])}</span>
              </div>
              {#if password.length < 8}
                <p style="color: var(--fg-dim)">{t("vault.minLenHint")}</p>
              {/if}
            </div>
          {/if}
          <input
            class="field"
            type={showPw ? "text" : "password"}
            placeholder={t("vault.repeatPw")}
            aria-label={t("vault.repeatPw")}
            bind:value={confirm2}
            autocomplete="new-password"
          />
          <div class="flex flex-col gap-1.5">
            <span id="vg-word-count-label" class="text-xs font-medium" style="color: var(--fg-dim)"
              >{t("vault.wordsLengthLabel")}</span
            >
            <div class="grid grid-cols-2 gap-2" role="radiogroup" aria-labelledby="vg-word-count-label">
              <button
                type="button"
                class="seg-opt"
                class:active={wordCount === 12}
                role="radio"
                aria-checked={wordCount === 12}
                onclick={() => (wordCount = 12)}
              >
                {t("vault.words12Default")}
              </button>
              <button
                type="button"
                class="seg-opt"
                class:active={wordCount === 24}
                role="radio"
                aria-checked={wordCount === 24}
                onclick={() => (wordCount = 24)}
              >
                {t("vault.words24")}
              </button>
            </div>
          </div>
          <button type="submit" class="primary" disabled={busy || password.length < 8 || !confirm2}>
            {busy ? t("vault.creating") : t("vault.createBtn")}
          </button>
        </form>
        <div class="text-center text-xs" style="color: var(--fg-dim)">
          {t("vault.alreadyHave")}
          <br />{t("vault.or")} <button type="button" class="link" onclick={pickBackup}>{t("vault.restoreLink")}</button>.
        </div>
      {:else if mode === "words"}
        <div class="flex flex-col items-center gap-2 text-center">
          <KeyRound size={36} style="color: var(--accent-strong)" />
          <h2 class="text-lg font-semibold">{t("vault.wordsTitle")}</h2>
          <p style="color: var(--fg-dim)">{t("vault.wordsDesc")}</p>
        </div>
        <ol class="words">
          {#each recoveryWords as w, i}<li><span aria-hidden="true">{i + 1}</span>{w}</li>{/each}
        </ol>
        <div class="flex flex-wrap gap-2">
          {#if !isAndroid}
            <button type="button" class="secondary flex-1" disabled={sheetBusy} onclick={printSheet}>
              <Printer size={15} />
              <span>{t("vault.printSheet")}</span>
            </button>
          {/if}
          <button type="button" class="secondary flex-1" disabled={sheetBusy} onclick={saveSheet}>
            <Download size={15} />
            <span>{t("vault.saveSheet")}</span>
          </button>
        </div>
        {#if sheetMsg}<p class="text-xs" role="status" style="color: var(--ok)">{sheetMsg}</p>{/if}
        <label class="flex items-start gap-2">
          <input type="checkbox" bind:checked={saved} aria-label={t("vault.wordsSaved")} class="mt-0.5" />
          <span>{t("vault.wordsSaved")}</span>
        </label>
        <button
          type="button"
          class="primary"
          disabled={!saved}
          onclick={async () => {
            recoveryWords = [];
            await finishOpened();
          }}>{t("vault.openVault")}</button
        >
      {:else if mode === "unlock"}
        <div class="flex flex-col items-center gap-2 text-center">
          <Lock size={40} style="color: var(--accent-strong)" />
          <h2 class="text-lg font-semibold">{t("vault.lockedTitle")}</h2>
        </div>
        {#if info}<p role="status" style="color: var(--ok)">{info}</p>{/if}
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), unlock())}>
          <div class="relative flex items-center">
            <input
              bind:this={unlockInput}
              class="field w-full pr-10"
              type={showPw ? "text" : "password"}
              placeholder={t("vault.masterPw")}
              aria-label={t("vault.masterPw")}
              bind:value={password}
              autocomplete="current-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw}
              onclick={() => (showPw = !showPw)}
            >
              {#if showPw}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          <button type="submit" class="primary" disabled={busy || !password}>
            {busy ? t("vault.checking") : t("vault.unlockBtn")}
          </button>
        </form>
        {#if bio?.enabled && bio.available}
          <button type="button" class="secondary self-center" disabled={busy} onclick={unlockBio}>
            <Fingerprint size={17} />
            {bio.kind === "touch_id" ? t("vault.touchId") : t("vault.fingerprint")}
          </button>
        {/if}
        <button type="button" class="link self-center text-xs" onclick={() => switchMode("recover")}>
          {t("vault.forgotPw")}
        </button>
      {:else if mode === "recover"}
        <h2 class="text-lg font-semibold">{t("vault.recoverTitle")}</h2>
        <p style="color: var(--fg-dim)">{t("vault.recoverDesc")}</p>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), recover())}>
          <textarea
            class="field min-h-24 font-mono text-xs"
            placeholder={t("vault.wordsPh")}
            aria-label={t("vault.wordsPh")}
            bind:value={words}
            autocomplete="off"
            autocorrect="off"
            autocapitalize="none"
            spellcheck="false"
          ></textarea>
          {#if isAndroid}
            <button type="button" class="secondary self-start" disabled={busy} onclick={scanRecoveryQr}>
              <QrCode size={16} />
              <span>{t("vault.scanQr")}</span>
            </button>
          {/if}
          <div class="relative flex items-center">
            <input
              class="field w-full pr-10"
              type={showPw ? "text" : "password"}
              placeholder={t("vault.newMasterPw")}
              aria-label={t("vault.newMasterPw")}
              bind:value={password}
              autocomplete="new-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw}
              onclick={() => (showPw = !showPw)}
            >
              {#if showPw}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          {#if password}
            <div class="flex flex-col gap-1 text-xs">
              <div class="flex items-center gap-2">
                <meter
                  class="np-meter min-w-0 flex-1"
                  min="0"
                  max="4"
                  low="2"
                  high="3"
                  optimum="4"
                  value={score}
                  aria-label={t("vault.masterPw")}
                ></meter>
                <span class="shrink-0" style="color: var(--fg-dim)">{t(scoreKeys[score])}</span>
              </div>
              {#if password.length < 8}
                <p style="color: var(--fg-dim)">{t("vault.minLenHint")}</p>
              {/if}
            </div>
          {/if}
          <input
            class="field"
            type={showPw ? "text" : "password"}
            placeholder={t("vault.repeatPw")}
            aria-label={t("vault.repeatPw")}
            bind:value={confirm2}
            autocomplete="new-password"
          />
          <button type="submit" class="primary" disabled={busy || !words.trim() || password.length < 8 || !confirm2}>
            {busy ? t("vault.checking") : t("vault.recoverBtn")}
          </button>
        </form>
        <button type="button" class="link self-center text-xs" onclick={() => switchMode("unlock")}>
          {t("common.back")}
        </button>
      {:else if mode === "restore"}
        <h2 class="text-lg font-semibold">{t("vault.restoreTitle")}</h2>
        <p style="color: var(--fg-dim)">
          {t("vault.restoreDescPrefix")} <b>{backupFile?.name}</b>. {t("vault.restoreDescSuffix")}
        </p>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), restore())}>
          <div class="relative flex items-center">
            <input
              class="field w-full pr-10"
              type={showPw ? "text" : "password"}
              placeholder={t("vault.masterPw")}
              aria-label={t("vault.masterPw")}
              bind:value={password}
              autocomplete="current-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw}
              onclick={() => (showPw = !showPw)}
            >
              {#if showPw}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          <button type="submit" class="primary" disabled={busy || !password}>
            {busy ? t("vault.restoring") : t("vault.restoreBtn")}
          </button>
        </form>
        <button type="button" class="link self-center text-xs" onclick={() => switchMode(null)}>
          {t("common.cancel")}
        </button>
      {:else if mode === "bioPrompt"}
        {@const isTouchId = bio?.kind === "touch_id"}
        <div class="flex flex-col items-center gap-2 text-center">
          <Fingerprint size={40} style="color: var(--accent-strong)" />
          <h2 class="text-lg font-semibold">
            {isTouchId ? t("vault.bioPromptTitleTouchId") : t("vault.bioPromptTitleFingerprint")}
          </h2>
          <p style="color: var(--fg-dim)">
            {isTouchId ? t("vault.bioPromptDescTouchId") : t("vault.bioPromptDescFingerprint")}
          </p>
        </div>
        <div class="flex flex-col gap-2">
          <button type="button" class="primary" disabled={busy} onclick={enableBioNow}>
            {isTouchId ? t("vault.bioPromptEnableTouchId") : t("vault.bioPromptEnableFingerprint")}
          </button>
          <button type="button" class="secondary" disabled={busy} onclick={skipBioPrompt}>
            {t("vault.bioPromptLater")}
          </button>
        </div>
      {/if}
      {#if error}<p style="color: var(--danger)" role="alert">{error}</p>{/if}
      </div>
    </div>
  </div>
</div>

<style>
  .field {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.55rem 0.7rem;
    background: var(--bg);
    outline: none;
  }
  .field:focus {
    border-color: var(--accent);
  }
  .btn {
    padding: 5px;
    border-radius: 6px;
    color: var(--fg-dim);
  }
  .update-dot {
    position: absolute;
    top: 7px;
    right: 7px;
    width: 7px;
    height: 7px;
    border-radius: 9999px;
    background: var(--accent);
  }
  .pw-toggle {
    position: absolute;
    right: 0.35rem;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0.35rem;
    border-radius: 6px;
    color: var(--fg-dim);
  }
  .pw-toggle:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .primary,
  .secondary {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.4rem;
    border-radius: 8px;
    padding: 0.55rem 0.9rem;
    font-weight: 550;
  }
  .primary {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .primary:hover {
    background: var(--accent-strong);
  }
  .primary:disabled,
  .secondary:disabled {
    opacity: 0.5;
  }
  .secondary {
    border: 1px solid var(--border);
  }
  .secondary:hover {
    background: var(--bg-hover);
  }
  .seg-opt {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.45rem 0.6rem;
    font-size: 0.78rem;
    line-height: 1.25;
    text-align: center;
    background: var(--bg);
    color: var(--fg-dim);
  }
  .seg-opt:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .seg-opt.active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
  .link {
    color: var(--accent-strong);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .words {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 0.35rem 0.6rem;
    padding: 0.8rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-list);
    font-family: ui-monospace, "SF Mono", Menlo, monospace;
    font-size: 0.8rem;
    user-select: text;
  }
  .words span {
    display: inline-block;
    width: 1.6rem;
    color: var(--fg-dim);
    user-select: none;
  }
  @media (max-width: 420px) {
    .words {
      grid-template-columns: repeat(2, 1fr);
    }
  }
</style>
