<script lang="ts">
  import { onMount } from "svelte";
  import QRCode from "qrcode";
  import { ChevronLeft, Copy, Laptop, Smartphone, X, Check } from "@lucide/svelte";
  import { api, errorText, formatDate, type AppInfo, type Device } from "../lib/api";

  let {
    info,
    narrow,
    tick,
    onback,
    onerror,
  }: {
    info: AppInfo | null;
    narrow: boolean;
    tick: number;
    onback: () => void;
    onerror: (e: unknown) => void;
  } = $props();

  let devices = $state<Device[]>([]);
  let invite = $state<string | null>(null);
  let qr = $state<string | null>(null);
  let copied = $state(false);
  let code = $state("");
  let joining = $state(false);
  let joinResult = $state<{ ok: boolean; text: string } | null>(null);
  let myName = $state("");

  async function load() {
    try {
      devices = await api.devices();
      const me = devices.find((d) => d.is_self);
      if (me && !myName) myName = me.name;
    } catch (e) {
      onerror(e);
    }
  }
  $effect(() => {
    tick;
    load();
  });
  onMount(() => {
    // online dots are not pushed for every reconnect; poll gently while the page is open
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  });

  async function makeInvite() {
    try {
      invite = await api.inviteCode();
      qr = await QRCode.toDataURL(invite, { margin: 1, width: 220, errorCorrectionLevel: "M" });
    } catch (e) {
      onerror(e);
    }
  }

  async function copy() {
    if (!invite) return;
    await navigator.clipboard.writeText(invite);
    copied = true;
    setTimeout(() => (copied = false), 1500);
  }

  async function join() {
    const c = code.trim();
    if (!c) return;
    joining = true;
    joinResult = null;
    try {
      const host = await api.join(c);
      joinResult = { ok: true, text: `Готово: подключено к «${host}». Заметки начнут синхронизироваться.` };
      code = "";
      load();
    } catch (e) {
      joinResult = { ok: false, text: errorText(e) };
    } finally {
      joining = false;
    }
  }

  async function saveName() {
    const n = myName.trim();
    const me = devices.find((d) => d.is_self);
    if (!n || n === me?.name) return;
    try {
      await api.renameDevice(n);
      load();
    } catch (e) {
      onerror(e);
    }
  }

  async function remove(d: Device) {
    if (!confirm(`Отключить «${d.name}»? Это устройство перестанет получать заметки.`)) return;
    try {
      await api.removeDevice(d.id);
      load();
    } catch (e) {
      onerror(e);
    }
  }

  const isPhone = (name: string) => /android|phone|oneplus|pixel|galaxy|телефон/i.test(name);
</script>

<div class="safe-top flex h-full min-h-0 flex-col">
  <header class="flex items-center gap-2 border-b px-3 py-2.5" style="border-color: var(--border)">
    {#if narrow}
      <button class="btn" onclick={onback} title="Назад"><ChevronLeft size={20} /></button>
    {/if}
    <h1 class="text-base font-semibold">Устройства</h1>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div class="mx-auto flex max-w-xl flex-col gap-6 px-5 py-5 text-sm">
      <section>
        <h2 class="label">Это устройство</h2>
        <input
          class="field w-full"
          bind:value={myName}
          onblur={saveName}
          onkeydown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        />
        {#if info}
          <p class="mt-1 text-xs break-all" style="color: var(--fg-dim)">ID: {info.device_id}</p>
        {/if}
      </section>

      <section>
        <h2 class="label">Мои устройства</h2>
        <ul class="card divide-y" style="--tw-divide-opacity: 1">
          {#each devices.filter((d) => !d.is_self) as d (d.id)}
            <li class="flex items-center gap-3 px-3 py-2.5" style="border-color: var(--border)">
              {#if isPhone(d.name)}<Smartphone size={18} />{:else}<Laptop size={18} />{/if}
              <div class="min-w-0 flex-1">
                <div class="truncate font-medium">{d.name}</div>
                <div class="text-xs" style="color: var(--fg-dim)">
                  <span class="dot" class:online={d.online}></span>
                  {d.online ? "в сети" : "не в сети"} · добавлено {formatDate(d.added_at)}
                </div>
              </div>
              <button class="btn" title="Отключить устройство" onclick={() => remove(d)}><X size={16} /></button>
            </li>
          {:else}
            <li class="px-3 py-4 text-center" style="color: var(--fg-dim)">
              Пока только это устройство. Добавьте второе ниже.
            </li>
          {/each}
        </ul>
      </section>

      <section>
        <h2 class="label">Добавить устройство</h2>
        <div class="card flex flex-col gap-3 p-4">
          <p style="color: var(--fg-dim)">
            На этом устройстве создайте код, на новом — вставьте его в поле «Подключиться». Код одноразовый и
            действует 15 минут.
          </p>
          {#if invite}
            <div class="flex flex-col items-center gap-3">
              {#if qr}<img src={qr} alt="QR-код приглашения" class="rounded-lg bg-white p-1" width="220" height="220" />{/if}
              <code class="w-full rounded-md px-2 py-1.5 text-xs break-all" style="background: var(--bg-hover)"
                >{invite}</code
              >
              <div class="flex gap-2">
                <button class="primary" onclick={copy}>
                  {#if copied}<Check size={15} /> Скопировано{:else}<Copy size={15} /> Копировать{/if}
                </button>
                <button class="secondary" onclick={makeInvite}>Новый код</button>
              </div>
            </div>
          {:else}
            <button class="primary self-start" onclick={makeInvite}>Показать код приглашения</button>
          {/if}
        </div>
      </section>

      <section>
        <h2 class="label">Подключиться к другому устройству</h2>
        <div class="card flex flex-col gap-3 p-4">
          <textarea
            class="field min-h-16 font-mono text-xs"
            placeholder="NP1-…"
            bind:value={code}
            autocapitalize="characters"
            spellcheck="false"
          ></textarea>
          <button class="primary self-start" disabled={joining || !code.trim()} onclick={join}>
            {joining ? "Подключение…" : "Подключиться"}
          </button>
          {#if joinResult}
            <p class={joinResult.ok ? "text-green-600" : "text-red-500"}>{joinResult.text}</p>
          {/if}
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
  .card {
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg-list);
  }
  .card > li + li {
    border-top: 1px solid var(--border);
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
  .secondary {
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
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: #9a9a9e;
    margin-right: 2px;
  }
  .dot.online {
    background: #34c759;
  }
</style>
