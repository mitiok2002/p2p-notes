<script lang="ts">
  import { onMount } from "svelte";
  import { ChevronLeft, Download, Eye, EyeOff, Printer } from "@lucide/svelte";
  import {
    api,
    errorText,
    passwordScore,
    type BackupSettings,
    type BioStatus,
    type PickedFile,
    type VaultStatus,
  } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDate, formatSize, t } from "../lib/i18n";
  import { printRecoverySheet, saveRecoverySheet } from "../lib/recoverySheet";

  let {
    status,
    narrow: _narrow,
    onback,
    onchanged,
  }: {
    status: VaultStatus;
    narrow: boolean;
    onback: () => void;
    onchanged: () => void;
  } = $props();

  let bio = $state<BioStatus | null>(null);
  let backup = $state<BackupSettings | null>(null);
  let oldPw = $state("");
  let newPw = $state("");
  let newPw2 = $state("");
  let recPw = $state("");
  let recWordCount = $state<12 | 24>(12);
  let recWords = $state<string[] | null>(null);
  let recSheetBusy = $state(false);
  let msg = $state<Record<string, { ok: boolean; text: string }>>({});
  let busy = $state<string | null>(null);
  let imported = $state<PickedFile | null>(null);
  let restoreFile = $state<PickedFile | null>(null);
  let restorePw = $state("");
  let showPw = $state({ old: false, next: false, next2: false, rec: false, restore: false });
  let recOpen = $state(false);
  let restoreOpen = $state(false);

  const isAndroid = /android/i.test(navigator.userAgent);
  const newScore = $derived(passwordScore(newPw));
  const scoreKeys = ["vault.score0", "vault.score1", "vault.score2", "vault.score3", "vault.score4"] as const;

  const autolockOptions = $derived([
    [60, t("vset.1m")],
    [300, t("vset.5m")],
    [900, t("vset.15m")],
    [3600, t("vset.1h")],
  ] as const);

  async function load() {
    bio = await api.bioStatus().catch(() => null);
    backup = await api.backupSettings().catch(() => null);
  }
  onMount(load);

  async function act(key: string, f: () => Promise<string | void>) {
    busy = key;
    msg = { ...msg, [key]: undefined as never };
    try {
      const text = await f();
      if (text) msg = { ...msg, [key]: { ok: true, text } };
    } catch (e) {
      msg = { ...msg, [key]: { ok: false, text: errorText(e) } };
    } finally {
      busy = null;
      load();
    }
  }

  const changePassword = () =>
    act("pw", async () => {
      if (newPw !== newPw2) throw t("vset.newPwMismatch");
      if (passwordScore(newPw) < 2 && !(await confirmAction({ message: t("vset.weakNewConfirm"), confirmLabel: t("common.confirm") }))) return;
      await api.vaultChangePassword(oldPw, newPw);
      oldPw = newPw = newPw2 = "";
      showPw.old = showPw.next = showPw.next2 = false;
      return t("vset.pwChanged");
    });

  const regenerateRecovery = () =>
    act("rec", async () => {
      if (!(await confirmAction({ message: t("vset.regenConfirm"), confirmLabel: t("common.confirm"), danger: true }))) return;
      const w = await api.vaultRegenerateRecovery(recPw, recWordCount);
      recPw = "";
      recWords = w.trim().split(/\s+/);
      recOpen = true;
      showPw.rec = false;
    });

  async function printRecSheet() {
    if (!recWords) return;
    recSheetBusy = true;
    msg = { ...msg, rec: undefined as never };
    try {
      await printRecoverySheet(recWords);
    } catch (e) {
      msg = { ...msg, rec: { ok: false, text: errorText(e) } };
    } finally {
      recSheetBusy = false;
    }
  }

  async function saveRecSheet() {
    if (!recWords) return;
    recSheetBusy = true;
    msg = { ...msg, rec: undefined as never };
    try {
      const where = await saveRecoverySheet(recWords);
      if (where) msg = { ...msg, rec: { ok: true, text: t("vault.sheetSaved", { where }) } };
    } catch (e) {
      msg = { ...msg, rec: { ok: false, text: errorText(e) } };
    } finally {
      recSheetBusy = false;
    }
  }

  const toggleBio = () =>
    act("bio", async () => {
      if (bio?.enabled) {
        await api.bioDisable();
        return t("vset.bioDisabled");
      }
      await api.bioEnable();
      return t("vset.bioEnabled");
    });

  const importBw = () =>
    act("bw", async () => {
      const f = await api.pickFile("bitwarden");
      if (!f) return;
      const s = await api.importBitwarden(f);
      imported = f;
      onchanged();
      const skipped = s.skipped ? t("vset.bwSkipped", { skipped: s.skipped }) : "";
      return `${t("vset.bwDone", { notes: s.notes, secrets: s.secrets })}${skipped}.`;
    });

  const deleteExport = () =>
    act("bw", async () => {
      await api.deletePicked(imported!);
      imported = null;
      return t("vset.bwDeleted");
    });

  const backupNow = () =>
    act("backup", async () => {
      const where = await api.backupNow();
      return where ? t("vset.backupSaved", { where }) : undefined;
    });

  const chooseDir = (clear: boolean) =>
    act("backup", async () => {
      const d = await api.setBackupDir(clear);
      return clear ? t("vset.autoOff") : d ? t("vset.autoOn", { dir: d }) : undefined;
    });

  const pickRestore = () =>
    act("restore", async () => {
      restoreFile = await api.pickFile("backup");
      if (restoreFile) restoreOpen = true;
    });

  const restore = () =>
    act("restore", async () => {
      const s = await api.restoreBackup(restoreFile!, restorePw);
      restoreFile = null;
      restorePw = "";
      showPw.restore = false;
      onchanged();
      return t("vset.restoredSummary", {
        docs: s.docs,
        vault_packets: s.vault_packets,
        blobs: s.blobs,
        size: formatSize(s.bytes),
      });
    });
</script>

{#snippet note(key: string)}
  {#if msg[key]}
    <p role={msg[key].ok ? "status" : "alert"} style="color: {msg[key].ok ? 'var(--ok)' : 'var(--danger)'}">
      {msg[key].text}
    </p>
  {/if}
{/snippet}

<div class="safe-top flex h-full min-h-0 flex-col">
  <header class="flex h-12 shrink-0 items-center gap-2 border-b px-3" style="border-color: var(--border)">
    <button type="button" class="btn" onclick={onback} title={t("common.back")} aria-label={t("common.back")}>
      <ChevronLeft size={20} />
    </button>
    <h1 class="text-base font-semibold">{t("vset.title")}</h1>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div
      class="mx-auto flex max-w-xl flex-col gap-6 px-5 pt-5 text-sm"
      style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
    >
      <section>
        <h2 class="label">{t("vset.lockSection")}</h2>
        <div class="card flex flex-col gap-3 p-4">
          <label class="flex items-center justify-between gap-3">
            <span>{t("vset.autolockLabel")}</span>
            <select
              class="field"
              value={status.autolock_secs}
              onchange={(e) =>
                act("lock", async () => {
                  await api.vaultSetAutolock(Number((e.target as HTMLSelectElement).value));
                  onchanged();
                })}
            >
              {#each autolockOptions as [v, lbl]}<option value={v}>{lbl}</option>{/each}
            </select>
          </label>
          <p class="dim">{t("vset.autolockHint")}</p>
          {#if bio?.available}
            <label class="flex items-center justify-between gap-3">
              <span>{bio.kind === "touch_id" ? t("vault.touchId") : t("vault.fingerprint")}</span>
              <input
                type="checkbox"
                style="accent-color: var(--accent)"
                checked={bio.enabled}
                disabled={busy === "bio"}
                onchange={toggleBio}
              />
            </label>
            <p class="dim">{t("vset.bioHint")}</p>
          {/if}
          {@render note("bio")}
          {@render note("lock")}
        </div>
      </section>

      <section>
        <h2 class="label">{t("vset.pwSection")}</h2>
        <form class="card flex flex-col gap-3 p-4" onsubmit={(e) => (e.preventDefault(), changePassword())}>
          <div class="relative flex items-center">
            <input
              class="field w-full pr-10"
              type={showPw.old ? "text" : "password"}
              placeholder={t("vset.curPw")}
              aria-label={t("vset.curPw")}
              bind:value={oldPw}
              autocomplete="current-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw.old ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw.old}
              onclick={() => (showPw.old = !showPw.old)}
            >
              {#if showPw.old}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          <div class="relative flex items-center">
            <input
              class="field w-full pr-10"
              type={showPw.next ? "text" : "password"}
              placeholder={t("vset.newPw")}
              aria-label={t("vset.newPw")}
              bind:value={newPw}
              autocomplete="new-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw.next ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw.next}
              onclick={() => (showPw.next = !showPw.next)}
            >
              {#if showPw.next}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          {#if newPw}
            <div class="flex flex-col gap-1 text-xs">
              <div class="flex items-center gap-2">
                <meter
                  class="np-meter min-w-0 flex-1"
                  min="0"
                  max="4"
                  low="2"
                  high="3"
                  optimum="4"
                  value={newScore}
                  aria-label={t("vset.newPw")}
                ></meter>
                <span class="shrink-0" style="color: var(--fg-dim)">{t(scoreKeys[newScore])}</span>
              </div>
              {#if newPw.length < 8}
                <p style="color: var(--fg-dim)">{t("vault.minLenHint")}</p>
              {/if}
            </div>
          {/if}
          <div class="relative flex items-center">
            <input
              class="field w-full pr-10"
              type={showPw.next2 ? "text" : "password"}
              placeholder={t("vset.newPw2")}
              aria-label={t("vset.newPw2")}
              bind:value={newPw2}
              autocomplete="new-password"
            />
            <button
              type="button"
              class="pw-toggle"
              aria-label={showPw.next2 ? t("vault.hidePassword") : t("vault.showPassword")}
              aria-pressed={showPw.next2}
              onclick={() => (showPw.next2 = !showPw.next2)}
            >
              {#if showPw.next2}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
            </button>
          </div>
          <button type="submit" class="primary self-start" disabled={busy === "pw" || !oldPw || newPw.length < 8 || !newPw2}>
            {busy === "pw" ? t("vset.changingPw") : t("vset.changePwBtn")}
          </button>
          {@render note("pw")}
        </form>
      </section>

      <section>
        <h2 class="label">{t("vset.backupSection")}</h2>
        <div class="card flex flex-col gap-3 p-4">
          <p class="dim">{t("vset.backupDesc")}</p>
          {#if backup?.last}<p>{t("vset.lastBackup", { date: formatDate(backup.last) })}</p>{/if}
          <div class="flex flex-wrap gap-2">
            <button type="button" class="primary" disabled={busy === "backup"} onclick={backupNow}>
              {busy === "backup" ? t("vset.saving") : t("vset.saveCopy")}
            </button>
            {#if backup?.auto_supported}
              {#if backup.dir}
                <button type="button" class="secondary" disabled={busy === "backup"} onclick={() => chooseDir(true)}>
                  {t("vset.disableWeekly")}
                </button>
              {:else}
                <button type="button" class="secondary" disabled={busy === "backup"} onclick={() => chooseDir(false)}>
                  {t("vset.weeklyInDir")}
                </button>
              {/if}
            {/if}
          </div>
          {#if backup?.dir}<p class="dim">{t("vset.weeklyHint", { dir: backup.dir })}</p>{/if}
          {@render note("backup")}
        </div>
      </section>

      <section>
        <h2 class="label">{t("vset.advanced")}</h2>
        <div class="flex flex-col gap-3">
          <details class="card p-4" bind:open={recOpen}>
            <summary class="cursor-pointer font-medium select-none">{t("vset.recSection")}</summary>
            <div class="mt-3 flex flex-col gap-3">
              <p class="dim">{t("vset.recDesc")}</p>
              <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), regenerateRecovery())}>
                <div class="relative flex items-center">
                  <input
                    class="field w-full pr-10"
                    type={showPw.rec ? "text" : "password"}
                    placeholder={t("vset.curPw")}
                    aria-label={t("vset.curPw")}
                    bind:value={recPw}
                    autocomplete="current-password"
                  />
                  <button
                    type="button"
                    class="pw-toggle"
                    aria-label={showPw.rec ? t("vault.hidePassword") : t("vault.showPassword")}
                    aria-pressed={showPw.rec}
                    onclick={() => (showPw.rec = !showPw.rec)}
                  >
                    {#if showPw.rec}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
                  </button>
                </div>
                <div class="grid grid-cols-2 gap-2" role="radiogroup" aria-label={t("vault.wordsLengthLabel")}>
                  <button
                    type="button"
                    class="seg-opt"
                    class:active={recWordCount === 12}
                    role="radio"
                    aria-checked={recWordCount === 12}
                    onclick={() => (recWordCount = 12)}
                  >
                    {t("vault.words12Short")}
                  </button>
                  <button
                    type="button"
                    class="seg-opt"
                    class:active={recWordCount === 24}
                    role="radio"
                    aria-checked={recWordCount === 24}
                    onclick={() => (recWordCount = 24)}
                  >
                    {t("vault.words24Short")}
                  </button>
                </div>
                <button type="submit" class="primary self-start" disabled={busy === "rec" || !recPw}>
                  {busy === "rec" ? t("vset.recRegenerating") : t("vset.recRegenerateBtn")}
                </button>
              </form>

              {#if recWords}
                <div class="warn text-xs">{t("vset.recOldInvalid")}</div>
                <ol class="words">
                  {#each recWords as w, i}<li><span aria-hidden="true">{i + 1}</span>{w}</li>{/each}
                </ol>
                <div class="flex flex-wrap gap-2">
                  {#if !isAndroid}
                    <button type="button" class="secondary" disabled={recSheetBusy} onclick={printRecSheet}>
                      <Printer size={15} />
                      <span>{t("vault.printSheet")}</span>
                    </button>
                  {/if}
                  <button type="button" class="secondary" disabled={recSheetBusy} onclick={saveRecSheet}>
                    <Download size={15} />
                    <span>{t("vault.saveSheet")}</span>
                  </button>
                  <button
                    type="button"
                    class="secondary"
                    onclick={() => {
                      recWords = null;
                      msg = { ...msg, rec: undefined as never };
                    }}
                  >
                    <EyeOff size={15} />
                    <span>{t("vset.recHideWords")}</span>
                  </button>
                </div>
              {/if}

              {@render note("rec")}
            </div>
          </details>

          <details class="card p-4">
            <summary class="cursor-pointer font-medium select-none">{t("vset.bwSection")}</summary>
            <div class="mt-3 flex flex-col gap-3">
              <p class="dim">{t("vset.bwDesc")}</p>
              <button type="button" class="primary self-start" disabled={busy === "bw"} onclick={importBw}>
                {busy === "bw" ? t("vset.bwImporting") : t("vset.bwPick")}
              </button>
              {@render note("bw")}
              {#if imported}
                <div class="warn">
                  <span>{t("vset.bwWarn")}</span>
                  <button type="button" class="danger" onclick={deleteExport}>
                    {t("vset.bwDeleteFile", { name: imported.name })}
                  </button>
                </div>
              {/if}
            </div>
          </details>

          <details class="card p-4" bind:open={restoreOpen}>
            <summary class="cursor-pointer font-medium select-none">{t("vset.restoreSection")}</summary>
            <div class="mt-3 flex flex-col gap-3">
              {#if restoreFile}
                <p>{t("vset.restoreFileLabel")} <b>{restoreFile.name}</b></p>
                <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), restore())}>
                  <div class="relative flex items-center">
                    <input
                      class="field w-full pr-10"
                      type={showPw.restore ? "text" : "password"}
                      placeholder={t("vset.backupPw")}
                      aria-label={t("vset.backupPw")}
                      bind:value={restorePw}
                      autocomplete="current-password"
                    />
                    <button
                      type="button"
                      class="pw-toggle"
                      aria-label={showPw.restore ? t("vault.hidePassword") : t("vault.showPassword")}
                      aria-pressed={showPw.restore}
                      onclick={() => (showPw.restore = !showPw.restore)}
                    >
                      {#if showPw.restore}<EyeOff size={16} />{:else}<Eye size={16} />{/if}
                    </button>
                  </div>
                  <div class="flex gap-2">
                    <button type="submit" class="primary" disabled={busy === "restore" || !restorePw}>
                      {busy === "restore" ? t("vault.restoring") : t("vault.restoreBtn")}
                    </button>
                    <button
                      type="button"
                      class="secondary"
                      onclick={() => {
                        restoreFile = null;
                        restorePw = "";
                        showPw.restore = false;
                      }}
                    >
                      {t("common.cancel")}
                    </button>
                  </div>
                </form>
              {:else}
                <p class="dim">{t("vset.restoreHint")}</p>
                <button type="button" class="secondary self-start" onclick={pickRestore}>{t("vset.pickBackup")}</button>
              {/if}
              {@render note("restore")}
            </div>
          </details>
        </div>
      </section>
    </div>
  </div>
</div>

<style>
  .label {
    font-size: 0.75rem;
    font-weight: 600;
    color: var(--fg-dim);
    margin-bottom: 0.4rem;
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }
  .dim {
    color: var(--fg-dim);
  }
  .card {
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-list);
  }
  .field {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 0.45rem 0.6rem;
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
  .btn:hover {
    background: var(--bg-hover);
    color: var(--fg);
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
  .secondary,
  .danger {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    border-radius: 8px;
    padding: 0.45rem 0.9rem;
    font-weight: 550;
  }
  .primary {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .primary:hover {
    background: var(--accent-strong);
  }
  .primary:disabled {
    opacity: 0.5;
  }
  .secondary {
    border: 1px solid var(--border);
  }
  .secondary:hover {
    background: var(--bg-hover);
  }
  .secondary:disabled {
    opacity: 0.45;
  }
  .danger {
    background: var(--danger-solid);
    color: var(--danger-fg);
  }
  .warn {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    align-items: flex-start;
    border-radius: 8px;
    padding: 0.6rem 0.75rem;
    background: var(--danger-soft);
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
  .words {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 0.35rem 0.6rem;
    padding: 0.8rem;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg);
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
