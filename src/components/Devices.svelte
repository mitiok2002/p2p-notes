<script lang="ts">
  import { onMount } from "svelte";
  import QRCode from "qrcode";
  import { ChevronLeft, Copy, Laptop, QrCode, Smartphone, X, Check } from "@lucide/svelte";
  import { api, errorText, type AppInfo, type Device } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDate, t } from "../lib/i18n";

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
  let scanning = $state(false);
  let joinResult = $state<{ ok: boolean; text: string } | null>(null);
  let myName = $state("");

  const isAndroid = $derived(info?.platform === "android" || /android/i.test(navigator.userAgent));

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
    const tmr = setInterval(load, 5000);
    return () => clearInterval(tmr);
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
      joinResult = { ok: true, text: t("devices.connected", { host }) };
      code = "";
      load();
    } catch (e) {
      joinResult = { ok: false, text: errorText(e) };
    } finally {
      joining = false;
    }
  }

  async function scanQr() {
    scanning = true;
    joinResult = null;
    try {
      const scanned = await api.scanQr();
      const trimmed = scanned?.trim();
      if (trimmed) {
        code = trimmed;
        if (/^NP1-/i.test(trimmed)) {
          await join();
        }
      }
    } catch (e) {
      joinResult = { ok: false, text: errorText(e) };
    } finally {
      scanning = false;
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
    if (!(await confirmAction({ message: t("devices.disconnectConfirm", { name: d.name }), confirmLabel: t("common.delete"), danger: true }))) return;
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
      <button class="btn" onclick={onback} title={t("common.back")}><ChevronLeft size={20} /></button>
    {/if}
    <h1 class="text-base font-semibold">{t("devices.title")}</h1>
  </header>

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div
      class="mx-auto flex max-w-xl flex-col gap-6 px-5 pt-5 text-sm"
      style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
    >
      <section>
        <h2 class="label">{t("devices.thisDevice")}</h2>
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
        <h2 class="label">{t("devices.myDevices")}</h2>
        <ul class="card divide-y" style="--tw-divide-opacity: 1">
          {#each devices.filter((d) => !d.is_self) as d (d.id)}
            <li class="flex items-center gap-3 px-3 py-2.5" style="border-color: var(--border)">
              {#if isPhone(d.name)}<Smartphone size={18} />{:else}<Laptop size={18} />{/if}
              <div class="min-w-0 flex-1">
                <div class="truncate font-medium">{d.name}</div>
                <div class="text-xs" style="color: var(--fg-dim)">
                  <span class="dot" class:online={d.online}></span>
                  {d.online ? t("devices.online") : t("devices.offline")} · {t("devices.added", {
                    date: formatDate(d.added_at),
                  })}
                </div>
              </div>
              <button class="btn" title={t("devices.disconnect")} onclick={() => remove(d)}><X size={16} /></button>
            </li>
          {:else}
            <li class="px-3 py-4 text-center" style="color: var(--fg-dim)">
              {t("devices.onlyThis")}
            </li>
          {/each}
        </ul>
      </section>

      <section>
        <h2 class="label">{t("devices.addDevice")}</h2>
        <div class="card flex flex-col gap-3 p-4">
          <p style="color: var(--fg-dim)">{t("devices.inviteHint")}</p>
          {#if invite}
            <div class="flex flex-col items-center gap-3">
              {#if qr}<img src={qr} alt={t("devices.qrAlt")} class="rounded-lg bg-white p-1" width="220" height="220" />{/if}
              <code class="w-full rounded-md px-2 py-1.5 text-xs break-all" style="background: var(--bg-hover)"
                >{invite}</code
              >
              <div class="flex gap-2">
                <button class="primary" onclick={copy}>
                  {#if copied}<Check size={15} /> {t("common.copied")}{:else}<Copy size={15} /> {t("common.copy")}{/if}
                </button>
                <button class="secondary" onclick={makeInvite}>{t("devices.newCode")}</button>
              </div>
            </div>
          {:else}
            <button class="primary self-start" onclick={makeInvite}>{t("devices.showInvite")}</button>
          {/if}
        </div>
      </section>

      <section>
        <h2 class="label">{t("devices.connectTitle")}</h2>
        <div class="card flex flex-col gap-3 p-4">
          <textarea
            class="field min-h-16 font-mono text-xs"
            placeholder="NP1-…"
            bind:value={code}
            autocapitalize="characters"
            spellcheck="false"
          ></textarea>
          <div class="flex flex-wrap items-center gap-2">
            <button class="primary" disabled={joining || scanning || !code.trim()} onclick={join}>
              {joining ? t("devices.connecting") : t("devices.connectBtn")}
            </button>
            {#if isAndroid}
              <button type="button" class="secondary" disabled={joining || scanning} onclick={scanQr}>
                <QrCode size={16} />
                {scanning ? t("devices.scanningQr") : t("devices.scanQr")}
              </button>
            {/if}
          </div>
          {#if joinResult}
            <p style="color: {joinResult.ok ? 'var(--ok)' : 'var(--danger)'}">{joinResult.text}</p>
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
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--fg-dim);
    margin-right: 2px;
  }
  .dot.online {
    background: var(--ok);
  }
</style>
