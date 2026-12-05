<script lang="ts">
  import { onMount } from "svelte";
  import { ChevronLeft } from "@lucide/svelte";
  import {
    api,
    errorText,
    formatDate,
    formatSize,
    passwordScore,
    type BackupSettings,
    type BioStatus,
    type PickedFile,
    type VaultStatus,
  } from "../lib/api";

  let {
    status,
    narrow,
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
  let msg = $state<Record<string, { ok: boolean; text: string }>>({});
  let busy = $state<string | null>(null);
  let imported = $state<PickedFile | null>(null);
  let restoreFile = $state<PickedFile | null>(null);
  let restorePw = $state("");

  const autolockOptions = [
    [60, "1 минута"],
    [300, "5 минут"],
    [900, "15 минут"],
    [3600, "1 час"],
  ] as const;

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
      if (newPw !== newPw2) throw "Новые пароли не совпадают";
      if (passwordScore(newPw) < 2 && !confirm("Новый пароль слабый. Всё равно использовать?")) return;
      await api.vaultChangePassword(oldPw, newPw);
      oldPw = newPw = newPw2 = "";
      return "Пароль изменён на всех устройствах. Сами заметки не перешифровывались — это не нужно.";
    });

  const toggleBio = () =>
    act("bio", async () => {
      if (bio?.enabled) {
        await api.bioDisable();
        return "Вход по биометрии выключен";
      }
      await api.bioEnable();
      return "Готово: сейф можно открывать без пароля на этом устройстве";
    });

  const importBw = () =>
    act("bw", async () => {
      const f = await api.pickFile("bitwarden");
      if (!f) return;
      const s = await api.importBitwarden(f);
      imported = f;
      onchanged();
      return `Импортировано записей: ${s.notes}, секретных полей: ${s.secrets}${s.skipped ? `, пропущено удалённых: ${s.skipped}` : ""}.`;
    });

  const deleteExport = () =>
    act("bw", async () => {
      await api.deletePicked(imported!);
      imported = null;
      return "Файл экспорта удалён. Проверьте ещё «Загрузки» и корзину.";
    });

  const backupNow = () =>
    act("backup", async () => {
      const where = await api.backupNow();
      return where ? `Копия сохранена: ${where}` : undefined;
    });

  const chooseDir = (clear: boolean) =>
    act("backup", async () => {
      const d = await api.setBackupDir(clear);
      return clear ? "Автоматические копии выключены" : d ? `Копии будут раз в неделю в папке ${d}` : undefined;
    });

  const pickRestore = () =>
    act("restore", async () => {
      restoreFile = await api.pickFile("backup");
    });

  const restore = () =>
    act("restore", async () => {
      const s = await api.restoreBackup(restoreFile!, restorePw);
      restoreFile = null;
      restorePw = "";
      onchanged();
      return `Восстановлено: документов ${s.docs}, записей сейфа ${s.vault_packets}, файлов ${s.blobs} (${formatSize(s.bytes)}).`;
    });
</script>

{#snippet note(key: string)}
  {#if msg[key]}<p class={msg[key].ok ? "text-green-600" : "text-red-500"}>{msg[key].text}</p>{/if}
{/snippet}

<div class="safe-top flex h-full min-h-0 flex-col">
  <header class="flex items-center gap-2 border-b px-3 py-2.5" style="border-color: var(--border)">
    <button class="btn" onclick={onback} title="Назад"><ChevronLeft size={20} /></button>
    <h1 class="text-base font-semibold">Настройки сейфа</h1>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="mx-auto flex max-w-xl flex-col gap-6 px-5 py-5 text-sm">
      <section>
        <h2 class="label">Блокировка</h2>
        <div class="card flex flex-col gap-3 p-4">
          <label class="flex items-center justify-between gap-3">
            <span>Закрывать сейф после бездействия</span>
            <select
              class="field"
              value={status.autolock_secs}
              onchange={(e) =>
                act("lock", async () => {
                  await api.vaultSetAutolock(Number((e.target as HTMLSelectElement).value));
                  onchanged();
                })}
            >
              {#each autolockOptions as [v, t]}<option value={v}>{t}</option>{/each}
            </select>
          </label>
          <p class="dim">Сейф также закрывается, когда приложение сворачивается.</p>
          {#if bio?.available}
            <label class="flex items-center justify-between gap-3">
              <span>{bio.kind === "touch_id" ? "Открывать по Touch ID" : "Открывать по отпечатку"}</span>
              <input type="checkbox" checked={bio.enabled} disabled={busy === "bio"} onchange={toggleBio} />
            </label>
            <p class="dim">Ключ сейфа хранится на этом устройстве под защитой биометрии. Мастер-пароль по-прежнему работает.</p>
          {/if}
          {@render note("bio")}
          {@render note("lock")}
        </div>
      </section>

      <section>
        <h2 class="label">Мастер-пароль</h2>
        <form class="card flex flex-col gap-3 p-4" onsubmit={(e) => (e.preventDefault(), changePassword())}>
          <input class="field" type="password" placeholder="Текущий пароль" bind:value={oldPw} autocomplete="current-password" />
          <input class="field" type="password" placeholder="Новый пароль" bind:value={newPw} autocomplete="new-password" />
          <input class="field" type="password" placeholder="Новый пароль ещё раз" bind:value={newPw2} autocomplete="new-password" />
          <button class="primary self-start" disabled={busy === "pw" || !oldPw || newPw.length < 8}>
            {busy === "pw" ? "Смена…" : "Сменить пароль"}
          </button>
          {@render note("pw")}
        </form>
      </section>

      <section>
        <h2 class="label">Импорт из Bitwarden</h2>
        <div class="card flex flex-col gap-3 p-4">
          <p class="dim">
            В Bitwarden: Инструменты → Экспорт хранилища → формат «.json» (без шифрования). Каждая запись станет
            заметкой сейфа, пароли, TOTP и скрытые поля — секретными полями.
          </p>
          <button class="primary self-start" disabled={busy === "bw"} onclick={importBw}>
            {busy === "bw" ? "Импорт…" : "Выбрать файл экспорта"}
          </button>
          {@render note("bw")}
          {#if imported}
            <div class="warn">
              Файл экспорта не зашифрован — его лучше удалить.
              <button class="danger" onclick={deleteExport}>Удалить «{imported.name}»</button>
            </div>
          {/if}
        </div>
      </section>

      <section>
        <h2 class="label">Резервная копия</h2>
        <div class="card flex flex-col gap-3 p-4">
          <p class="dim">
            Все заметки, файлы и сейф в одном файле, зашифрованном вашим мастер-паролем. Без пароля (или ключа
            восстановления) файл не открыть.
          </p>
          {#if backup?.last}<p>Последняя копия: {formatDate(backup.last)}</p>{/if}
          <div class="flex flex-wrap gap-2">
            <button class="primary" disabled={busy === "backup"} onclick={backupNow}>
              {busy === "backup" ? "Сохранение…" : "Сохранить копию…"}
            </button>
            {#if backup?.auto_supported}
              {#if backup.dir}
                <button class="secondary" onclick={() => chooseDir(true)}>Выключить еженедельные</button>
              {:else}
                <button class="secondary" onclick={() => chooseDir(false)}>Еженедельно в папку…</button>
              {/if}
            {/if}
          </div>
          {#if backup?.dir}<p class="dim">Каждую неделю в «{backup.dir}», хранятся 6 последних.</p>{/if}
          {@render note("backup")}
        </div>
      </section>

      <section>
        <h2 class="label">Восстановить из копии</h2>
        <div class="card flex flex-col gap-3 p-4">
          {#if restoreFile}
            <p>Файл: <b>{restoreFile.name}</b></p>
            <form class="flex flex-col gap-3" onsubmit={(e) => (e.preventDefault(), restore())}>
              <input class="field" type="password" placeholder="Мастер-пароль копии" bind:value={restorePw} />
              <div class="flex gap-2">
                <button class="primary" disabled={busy === "restore" || !restorePw}>
                  {busy === "restore" ? "Восстановление…" : "Восстановить"}
                </button>
                <button type="button" class="secondary" onclick={() => (restoreFile = null)}>Отмена</button>
              </div>
            </form>
          {:else}
            <p class="dim">Данные из копии добавятся к текущим; ничего не удаляется.</p>
            <button class="secondary self-start" onclick={pickRestore}>Выбрать файл копии…</button>
          {/if}
          {@render note("restore")}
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
    border-color: var(--color-accent);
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
    background: var(--color-accent);
    color: #2b1f00;
  }
  .primary:hover {
    background: var(--color-accent-strong);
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
  .danger {
    margin-top: 0.4rem;
    background: #e5484d;
    color: white;
  }
  .warn {
    border-radius: 8px;
    padding: 0.6rem 0.75rem;
    background: rgba(229, 72, 77, 0.1);
  }
</style>
