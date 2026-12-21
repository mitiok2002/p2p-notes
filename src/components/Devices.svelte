<script lang="ts">
  import { onMount } from "svelte";
  import QRCode from "qrcode";
  import { Check, ChevronLeft, Copy, Laptop, Menu, QrCode, Smartphone, X } from "@lucide/svelte";
  import { api, errorText, type AppInfo, type Device } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDate, t } from "../lib/i18n";

  let {
    info,
    narrow: _narrow,
    showDrawerToggle = false,
    embedded = false,
    tick,
    onopenDrawer,
    onback,
    onerror,
  }: {
    info: AppInfo | null;
    narrow: boolean;
    showDrawerToggle?: boolean;
    embedded?: boolean;
    tick: number;
    onopenDrawer?: () => void;
    onback?: () => void;
    onerror: (e: unknown) => void;
  } = $props();

  let devices = $state<Device[]>([]);
  let invite = $state<string | null>(null);
  let qr = $state<string | null>(null);
  let copied = $state(false);
  let idCopied = $state(false);
  let code = $state("");
  let joining = $state(false);
  let scanning = $state(false);
  let joinResult = $state<{ ok: boolean; text: string } | null>(null);
  let myName = $state("");
  let nameSaved = $state(false);
  let nameSavedTimer: ReturnType<typeof setTimeout> | null = null;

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
    const tmr = setInterval(() => {
      if (!document.hidden) load();
    }, 5000);
    const onVis = () => {
      if (!document.hidden) load();
    };
    document.addEventListener("visibilitychange", onVis);
    return () => {
      clearInterval(tmr);
      document.removeEventListener("visibilitychange", onVis);
      if (nameSavedTimer) clearTimeout(nameSavedTimer);
    };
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
    try {
      await navigator.clipboard.writeText(invite);
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch (e) {
      onerror(e);
    }
  }

  async function copyId() {
    if (!info?.device_id) return;
    try {
      await navigator.clipboard.writeText(info.device_id);
      idCopied = true;
      setTimeout(() => (idCopied = false), 1500);
    } catch (e) {
      onerror(e);
    }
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
      nameSaved = true;
      if (nameSavedTimer) clearTimeout(nameSavedTimer);
      nameSavedTimer = setTimeout(() => (nameSaved = false), 2000);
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

<div class="flex h-full min-h-0 flex-col {embedded ? '' : 'safe-top'}">
  {#if embedded}
    <div class="flex shrink-0 items-center gap-2 border-b px-4 py-3" style="border-color: var(--border); background: var(--bg-elevated);">
      <button
        type="button"
        class="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full"
        style="background: var(--bg-hover); color: var(--fg);"
        aria-label={t("common.back")}
        title={t("common.back")}
        onclick={() => onback?.()}
      >
        <ChevronLeft size={18} />
      </button>
      <h3 class="text-base font-semibold">{t("devices.title")}</h3>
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
      <h1 class="text-base font-semibold">{t("devices.title")}</h1>
    </header>
  {/if}

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div
      class="mx-auto flex max-w-xl flex-col gap-6 {embedded ? 'px-4 pt-4' : 'px-5 pt-5'} text-sm"
      style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
    >
      <section>
        <div class="mb-1.5 flex items-center justify-between gap-2">
          <h2 class="label !mb-0">{t("devices.thisDevice")}</h2>
          {#if nameSaved}
            <span class="text-xs font-medium" role="status" style="color: var(--ok)">{t("devices.saved")}</span>
          {/if}
        </div>
        <input
          class="field w-full"
          aria-label={t("devices.thisDevice")}
          bind:value={myName}
          onblur={saveName}
          onkeydown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        />
        {#if info}
          <div class="mt-1.5 flex items-center gap-1.5 text-xs" style="color: var(--fg-dim)">
            <span>ID:</span>
            <code class="min-w-0 flex-1 font-mono break-all">{info.device_id}</code>
            <button
              type="button"
              class="btn shrink-0"
              aria-label={t("devices.copyId")}
              title={t("devices.copyId")}
              onclick={copyId}
            >
              {#if idCopied}<Check size={14} style="color: var(--ok)" />{:else}<Copy size={14} />{/if}
            </button>
          </div>
        {/if}
      </section>

      <section>
        <h2 class="label">{t("devices.myDevices")}</h2>
        <ul class="card divide-y">
          {#each devices.filter((d) => !d.is_self) as d (d.id)}
            <li class="flex items-center gap-3 px-3 py-2.5" style="border-color: var(--border)">
              {#if isPhone(d.name)}<Smartphone size={18} />{:else}<Laptop size={18} />{/if}
              <div class="min-w-0 flex-1">
                <div class="truncate font-medium">{d.name}</div>
                <div class="text-xs" style="color: var(--fg-dim)">
                  <span class="dot" class:online={d.online} aria-hidden="true"></span>
                  {d.online ? t("devices.online") : t("devices.offline")} · {t("devices.added", {
                    date: formatDate(d.added_at),
                  })}
                </div>
              </div>
              <button
                type="button"
                class="btn disconnect-btn"
                title={t("devices.disconnectNamed", { name: d.name })}
                aria-label={t("devices.disconnectNamed", { name: d.name })}
                onclick={() => remove(d)}
              >
                <X size={16} />
              </button>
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
                <button type="button" class="primary" onclick={copy}>
                  {#if copied}<Check size={15} /> {t("common.copied")}{:else}<Copy size={15} /> {t("common.copy")}{/if}
                </button>
                <button type="button" class="secondary" onclick={makeInvite}>{t("devices.newCode")}</button>
              </div>
            </div>
          {:else}
            <button type="button" class="primary self-start" onclick={makeInvite}>{t("devices.showInvite")}</button>
          {/if}
        </div>
      </section>

      <section>
        <h2 class="label">{t("devices.connectTitle")}</h2>
        <div class="card flex flex-col gap-3 p-4">
          <textarea
            class="field min-h-16 font-mono text-xs"
            placeholder="NP1-…"
            aria-label={t("devices.connectTitle")}
            bind:value={code}
            autocomplete="off"
            autocorrect="off"
            autocapitalize="none"
            spellcheck="false"
          ></textarea>
          <div class="flex flex-wrap items-center gap-2">
            <button type="button" class="primary" disabled={joining || scanning || !code.trim()} onclick={join}>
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
            <p role={joinResult.ok ? "status" : "alert"} style="color: {joinResult.ok ? 'var(--ok)' : 'var(--danger)'}">
              {joinResult.text}
            </p>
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
  .secondary:disabled {
    opacity: 0.45;
  }
  .disconnect-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 32px;
    min-height: 32px;
  }
  @media (pointer: coarse) {
    .disconnect-btn {
      min-width: 40px;
      min-height: 40px;
    }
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
