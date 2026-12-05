<script lang="ts">
  import { onMount } from "svelte";
  import { ChevronLeft, Fingerprint, KeyRound, Lock, ShieldCheck } from "@lucide/svelte";
  import { api, errorText, passwordScore, type BioStatus, type PickedFile, type VaultStatus } from "../lib/api";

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

  type Mode = "create" | "words" | "unlock" | "recover" | "restore";
  let mode = $state<Mode>(status.exists ? "unlock" : "create");
  let password = $state("");
  let confirm2 = $state("");
  let words = $state("");
  let recoveryWords = $state<string[]>([]);
  let saved = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let info = $state<string | null>(null);
  let bio = $state<BioStatus | null>(null);
  let backupFile = $state<PickedFile | null>(null);

  const score = $derived(passwordScore(password));
  const scoreText = ["слишком короткий", "слабый", "средний", "хороший", "сильный"];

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
      if (password !== confirm2) throw "Пароли не совпадают";
      if (score < 2 && !window.confirm("Пароль слабый: его можно подобрать, если утечёт резервная копия. Всё равно использовать?"))
        return;
      hold(true);
      let w: string;
      try {
        w = await api.vaultCreate(password);
      } catch (e) {
        hold(false);
        throw e;
      }
      recoveryWords = w.split(" ");
      password = confirm2 = "";
      mode = "words";
    });

  const unlock = () =>
    run(async () => {
      await api.vaultUnlock(password);
      password = "";
      onopened();
    });

  async function unlockBio() {
    busy = true;
    error = null;
    try {
      await api.bioUnlock();
      onopened();
    } catch (e) {
      // closing the fingerprint sheet is not an error
      const t = errorText(e);
      if (!/cancel|отмен/i.test(t)) error = t;
    } finally {
      busy = false;
    }
  }

  const recover = () =>
    run(async () => {
      if (password !== confirm2) throw "Пароли не совпадают";
      await api.vaultUnlockRecovery(words, password);
      words = password = confirm2 = "";
      onopened();
    });

  const pickBackup = () =>
    run(async () => {
      backupFile = await api.pickFile("backup");
      if (backupFile) mode = "restore";
    });

  const restore = () =>
    run(async () => {
      const s = await api.restoreBackup(backupFile!, password);
      info = `Восстановлено: ${s.docs} документов, ${s.vault_packets} записей сейфа, ${s.blobs} файлов. Откройте сейф тем же мастер-паролем.`;
      await api.vaultUnlock(password).catch(() => {});
      password = "";
      backupFile = null;
      onopened();
    });

</script>

<div class="safe-top flex h-full min-h-0 flex-col">
  <header class="flex items-center gap-2 border-b px-3 py-2.5" style="border-color: var(--border)">
    {#if narrow}
      <button class="btn" onclick={onback} title="Назад"><ChevronLeft size={20} /></button>
    {/if}
    <h1 class="text-base font-semibold">Сейф</h1>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="mx-auto flex max-w-md flex-col gap-4 px-5 py-8 text-sm">
      {#if mode === "create"}
        <div class="flex flex-col items-center gap-2 text-center">
          <ShieldCheck size={40} class="text-accent-strong" />
          <h2 class="text-lg font-semibold">Создайте сейф</h2>
          <p style="color: var(--fg-dim)">
            Заметки сейфа шифруются мастер-паролем и синхронизируются между вашими устройствами только в
            зашифрованном виде. Пароль нигде не хранится — восстановить его нельзя, только ключом восстановления.
          </p>
        </div>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), create())}>
          <input class="field" type="password" placeholder="Мастер-пароль" bind:value={password} autocomplete="new-password" />
          {#if password}
            <div class="flex items-center gap-2 text-xs">
              <div class="meter"><div class="fill s{score}" style="width: {score * 25}%"></div></div>
              <span style="color: var(--fg-dim)">{scoreText[score]}</span>
            </div>
          {/if}
          <input class="field" type="password" placeholder="Ещё раз" bind:value={confirm2} autocomplete="new-password" />
          <button class="primary" disabled={busy || password.length < 8 || !confirm2}>
            {busy ? "Создание…" : "Создать сейф"}
          </button>
        </form>
        <div class="text-center text-xs" style="color: var(--fg-dim)">
          Уже есть сейф на другом устройстве? Подключите это устройство в разделе «Устройства» — сейф придёт сам.
          <br />Или <button class="link" onclick={pickBackup}>восстановите из резервной копии</button>.
        </div>
      {:else if mode === "words"}
        <div class="flex flex-col items-center gap-2 text-center">
          <KeyRound size={36} class="text-accent-strong" />
          <h2 class="text-lg font-semibold">Ключ восстановления</h2>
          <p style="color: var(--fg-dim)">
            Запишите эти 24 слова на бумаге и храните отдельно от устройств. Если забудете мастер-пароль, только они
            откроют сейф. Больше они не будут показаны.
          </p>
        </div>
        <ol class="words">
          {#each recoveryWords as w, i}<li><span>{i + 1}</span>{w}</li>{/each}
        </ol>
        <label class="flex items-start gap-2">
          <input type="checkbox" bind:checked={saved} class="mt-0.5" />
          <span>Я записал(а) ключ восстановления в надёжное место</span>
        </label>
        <button
          class="primary"
          disabled={!saved}
          onclick={() => {
            recoveryWords = [];
            hold(false);
            onopened();
          }}>Открыть сейф</button
        >
      {:else if mode === "unlock"}
        <div class="flex flex-col items-center gap-2 text-center">
          <Lock size={40} class="text-accent-strong" />
          <h2 class="text-lg font-semibold">Сейф закрыт</h2>
        </div>
        {#if info}<p class="text-green-600">{info}</p>{/if}
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), unlock())}>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="field"
            type="password"
            placeholder="Мастер-пароль"
            bind:value={password}
            autocomplete="current-password"
            autofocus={!narrow}
          />
          <button class="primary" disabled={busy || !password}>{busy ? "Проверка…" : "Открыть"}</button>
        </form>
        {#if bio?.enabled && bio.available}
          <button class="secondary self-center" disabled={busy} onclick={unlockBio}>
            <Fingerprint size={17} />
            {bio.kind === "touch_id" ? "Открыть по Touch ID" : "Открыть по отпечатку"}
          </button>
        {/if}
        <button class="link self-center text-xs" onclick={() => ((mode = "recover"), (error = null))}>
          Забыли пароль? Ключ восстановления
        </button>
      {:else if mode === "recover"}
        <h2 class="text-lg font-semibold">Восстановление доступа</h2>
        <p style="color: var(--fg-dim)">Введите 24 слова ключа восстановления и задайте новый мастер-пароль.</p>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), recover())}>
          <textarea class="field min-h-24 font-mono text-xs" placeholder="слово1 слово2 …" bind:value={words} spellcheck="false" autocapitalize="none"
          ></textarea>
          <input class="field" type="password" placeholder="Новый мастер-пароль" bind:value={password} autocomplete="new-password" />
          <input class="field" type="password" placeholder="Ещё раз" bind:value={confirm2} autocomplete="new-password" />
          <button class="primary" disabled={busy || !words.trim() || password.length < 8}>
            {busy ? "Проверка…" : "Восстановить доступ"}
          </button>
        </form>
        <button class="link self-center text-xs" onclick={() => ((mode = "unlock"), (error = null))}>Назад</button>
      {:else if mode === "restore"}
        <h2 class="text-lg font-semibold">Восстановление из копии</h2>
        <p style="color: var(--fg-dim)">
          Файл: <b>{backupFile?.name}</b>. Введите мастер-пароль сейфа, которым защищена копия. Заметки, файлы и сейф из
          копии добавятся к тому, что уже есть на этом устройстве.
        </p>
        <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), restore())}>
          <input class="field" type="password" placeholder="Мастер-пароль" bind:value={password} autocomplete="current-password" />
          <button class="primary" disabled={busy || !password}>{busy ? "Восстановление…" : "Восстановить"}</button>
        </form>
        <button class="link self-center text-xs" onclick={() => ((mode = status.exists ? "unlock" : "create"), (error = null))}
          >Отмена</button
        >
      {/if}
      {#if error}<p class="text-red-500" role="alert">{error}</p>{/if}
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
    border-color: var(--color-accent);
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
    background: var(--color-accent);
    color: #2b1f00;
  }
  .primary:hover {
    background: var(--color-accent-strong);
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
  .link {
    color: var(--color-accent-strong);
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
    background: #e5484d;
  }
  .s2 {
    background: #f5b83d;
  }
  .s3,
  .s4 {
    background: #30a46c;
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
