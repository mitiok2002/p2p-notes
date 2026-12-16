<script lang="ts">
  import { onMount } from "svelte";
  import { ChevronLeft, Download, Fingerprint, KeyRound, Lock, Printer, QrCode, ShieldCheck } from "@lucide/svelte";
  import { api, errorText, passwordScore, type BioStatus, type PickedFile, type VaultStatus } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { t } from "../lib/i18n";
  import { printRecoverySheet, saveRecoverySheet } from "../lib/recoverySheet";

  let {
    status,
    narrow,
    onback,
    onopened,
    hold,
  }: {
    status: VaultStatus;
    narrow: boolean;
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

  const isAndroid = /android/i.test(navigator.userAgent);

  const score = $derived(passwordScore(password));
  const scoreKeys = ["vault.score0", "vault.score1", "vault.score2", "vault.score3", "vault.score4"] as const;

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

<div class="safe-top flex h-full min-h-0 flex-col">
  <header class="flex items-center gap-2 border-b px-3 py-2.5" style="border-color: var(--border)">
    {#if narrow}
      <button class="btn" onclick={onback} title={t("common.back")}><ChevronLeft size={20} /></button>
    {/if}
    <h1 class="text-base font-semibold">{t("vault.title")}</h1>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div
      class="mx-auto flex max-w-md flex-col gap-4 px-5 pt-8 text-sm"
      style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
    >
      {#if mode === "create"}
        <div class="flex flex-col items-center gap-2 text-center">
          <ShieldCheck size={40} style="color: var(--accent-strong)" />
          <h2 class="text-lg font-semibold">{t("vault.createTitle")}</h2>
          <p style="color: var(--fg-dim)">{t("vault.createDesc")}</p>
        </div>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), create())}>
          <input
            class="field"
            type="password"
            placeholder={t("vault.masterPw")}
            bind:value={password}
            autocomplete="new-password"
          />
          {#if password}
            <div class="flex items-center gap-2 text-xs">
              <div class="meter"><div class="fill s{score}" style="width: {score * 25}%"></div></div>
              <span style="color: var(--fg-dim)">{t(scoreKeys[score])}</span>
            </div>
          {/if}
          <input
            class="field"
            type="password"
            placeholder={t("vault.repeatPw")}
            bind:value={confirm2}
            autocomplete="new-password"
          />
          <div class="flex flex-col gap-1.5">
            <span class="text-xs font-medium" style="color: var(--fg-dim)">{t("vault.wordsLengthLabel")}</span>
            <div class="grid grid-cols-2 gap-2">
              <button
                type="button"
                class="seg-opt"
                class:active={wordCount === 12}
                onclick={() => (wordCount = 12)}
              >
                {t("vault.words12Default")}
              </button>
              <button
                type="button"
                class="seg-opt"
                class:active={wordCount === 24}
                onclick={() => (wordCount = 24)}
              >
                {t("vault.words24")}
              </button>
            </div>
          </div>
          <button class="primary" disabled={busy || password.length < 8 || !confirm2}>
            {busy ? t("vault.creating") : t("vault.createBtn")}
          </button>
        </form>
        <div class="text-center text-xs" style="color: var(--fg-dim)">
          {t("vault.alreadyHave")}
          <br />{t("vault.or")} <button class="link" onclick={pickBackup}>{t("vault.restoreLink")}</button>.
        </div>
      {:else if mode === "words"}
        <div class="flex flex-col items-center gap-2 text-center">
          <KeyRound size={36} style="color: var(--accent-strong)" />
          <h2 class="text-lg font-semibold">{t("vault.wordsTitle")}</h2>
          <p style="color: var(--fg-dim)">{t("vault.wordsDesc")}</p>
        </div>
        <ol class="words">
          {#each recoveryWords as w, i}<li><span>{i + 1}</span>{w}</li>{/each}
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
        {#if sheetMsg}<p class="text-xs" style="color: var(--ok)">{sheetMsg}</p>{/if}
        <label class="flex items-start gap-2">
          <input type="checkbox" bind:checked={saved} class="mt-0.5" />
          <span>{t("vault.wordsSaved")}</span>
        </label>
        <button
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
        {#if info}<p style="color: var(--ok)">{info}</p>{/if}
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), unlock())}>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="field"
            type="password"
            placeholder={t("vault.masterPw")}
            bind:value={password}
            autocomplete="current-password"
            autofocus={!narrow}
          />
          <button class="primary" disabled={busy || !password}>
            {busy ? t("vault.checking") : t("vault.unlockBtn")}
          </button>
        </form>
        {#if bio?.enabled && bio.available}
          <button class="secondary self-center" disabled={busy} onclick={unlockBio}>
            <Fingerprint size={17} />
            {bio.kind === "touch_id" ? t("vault.touchId") : t("vault.fingerprint")}
          </button>
        {/if}
        <button class="link self-center text-xs" onclick={() => ((modeOverride = "recover"), (error = null))}>
          {t("vault.forgotPw")}
        </button>
      {:else if mode === "recover"}
        <h2 class="text-lg font-semibold">{t("vault.recoverTitle")}</h2>
        <p style="color: var(--fg-dim)">{t("vault.recoverDesc")}</p>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), recover())}>
          <textarea
            class="field min-h-24 font-mono text-xs"
            placeholder={t("vault.wordsPh")}
            bind:value={words}
            spellcheck="false"
            autocapitalize="none"
          ></textarea>
          {#if isAndroid}
            <button type="button" class="secondary self-start" disabled={busy} onclick={scanRecoveryQr}>
              <QrCode size={16} />
              <span>{t("vault.scanQr")}</span>
            </button>
          {/if}
          <input
            class="field"
            type="password"
            placeholder={t("vault.newMasterPw")}
            bind:value={password}
            autocomplete="new-password"
          />
          <input
            class="field"
            type="password"
            placeholder={t("vault.repeatPw")}
            bind:value={confirm2}
            autocomplete="new-password"
          />
          <button class="primary" disabled={busy || !words.trim() || password.length < 8}>
            {busy ? t("vault.checking") : t("vault.recoverBtn")}
          </button>
        </form>
        <button class="link self-center text-xs" onclick={() => ((modeOverride = "unlock"), (error = null))}>
          {t("common.back")}
        </button>
      {:else if mode === "restore"}
        <h2 class="text-lg font-semibold">{t("vault.restoreTitle")}</h2>
        <p style="color: var(--fg-dim)">
          {t("vault.restoreDescPrefix")} <b>{backupFile?.name}</b>. {t("vault.restoreDescSuffix")}
        </p>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), restore())}>
          <input
            class="field"
            type="password"
            placeholder={t("vault.masterPw")}
            bind:value={password}
            autocomplete="current-password"
          />
          <button class="primary" disabled={busy || !password}>
            {busy ? t("vault.restoring") : t("vault.restoreBtn")}
          </button>
        </form>
        <button class="link self-center text-xs" onclick={() => ((modeOverride = null), (error = null))}>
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
  .meter {
    flex: 1;
    height: 4px;
    border-radius: 2px;
    background: var(--bg-hover);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    transition: width 0.2s;
  }
  .s0,
  .s1 {
    background: var(--danger);
  }
  .s2 {
    background: var(--warn);
  }
  .s3,
  .s4 {
    background: var(--ok);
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
  }
  @media (max-width: 420px) {
    .words {
      grid-template-columns: repeat(2, 1fr);
    }
  }
</style>
