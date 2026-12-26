<script lang="ts">
  import { onDestroy, onMount, tick as flushDom } from "svelte";
  import QRCode from "qrcode";
  import {
    Check,
    ChevronLeft,
    ChevronRight,
    ClipboardPaste,
    Copy,
    KeyRound,
    Laptop,
    Link2,
    Menu,
    Pencil,
    Plus,
    QrCode,
    RefreshCw,
    ScanLine,
    Smartphone,
    X,
  } from "@lucide/svelte";
  import { api, errorText, type AppInfo, type Device } from "../lib/api";
  import { confirmAction } from "../lib/confirm.svelte";
  import { formatDate, t } from "../lib/i18n";
  import { sheetSwipe } from "../lib/sheetSwipe";

  type PairingModal = null | "choice" | "qr" | "manual" | "connecting" | "success";
  const INVITE_TTL_SEC = 15 * 60;

  let {
    info,
    narrow,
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
  let myName = $state("");
  let editingName = $state(false);
  let nameSaved = $state(false);
  let showId = $state(false);
  let idCopied = $state(false);

  // Pairing modal state
  let modal = $state<PairingModal>(null);
  let dialogEl: HTMLDialogElement | undefined = $state();
  let manualInputEl: HTMLInputElement | undefined = $state();
  let nameInputEl: HTMLInputElement | undefined = $state();

  // QR invite state
  let invite = $state<string | null>(null);
  let qr = $state<string | null>(null);
  let inviteLoading = $state(false);
  let inviteError = $state<string | null>(null);
  let remainingSec = $state(INVITE_TTL_SEC);
  let inviteExpiresAt = 0;
  let copied = $state(false);
  let qrSeq = 0;
  let loadedOnce = false;
  let knownPeerAddedAt: Map<string, number> | null = null;

  // Join / scan state
  let code = $state("");
  let joining = $state(false);
  let scanning = $state(false);
  let joinError = $state<string | null>(null);
  let successPeer = $state("");

  // Timers & lifecycle
  let destroyed = false;
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let qrPollTimer: ReturnType<typeof setInterval> | null = null;
  let countdownTimer: ReturnType<typeof setInterval> | null = null;
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;
  let idCopiedTimer: ReturnType<typeof setTimeout> | null = null;
  let nameSavedTimer: ReturnType<typeof setTimeout> | null = null;
  let autoCloseTimer: ReturnType<typeof setTimeout> | null = null;

  const isAndroid = $derived(info?.platform === "android" || /android/i.test(navigator.userAgent));
  const peers = $derived(devices.filter((d) => !d.is_self));
  const onlineCount = $derived(peers.filter((d) => d.online).length);
  const me = $derived(devices.find((d) => d.is_self));
  const isPhone = (name: string) => /android|phone|oneplus|pixel|galaxy|телефон/i.test(name);
  const maskedInvite = $derived(invite ? `${invite.slice(0, 8)}…${invite.slice(-4)}` : "");
  const formattedTimer = $derived.by(() => {
    const s = Math.max(0, remainingSec);
    const mm = String(Math.floor(s / 60)).padStart(2, "0");
    const ss = String(s % 60).padStart(2, "0");
    return `${mm}:${ss}`;
  });

  function stopQrTimers() {
    if (qrPollTimer) {
      clearInterval(qrPollTimer);
      qrPollTimer = null;
    }
    if (countdownTimer) {
      clearInterval(countdownTimer);
      countdownTimer = null;
    }
  }

  function clearAutoClose() {
    if (autoCloseTimer) {
      clearTimeout(autoCloseTimer);
      autoCloseTimer = null;
    }
  }

  function closeModal() {
    if (modal === "connecting") return;
    stopQrTimers();
    clearAutoClose();
    qrSeq += 1;
    knownPeerAddedAt = null;
    modal = null;
  }

  function showSuccess(peerName: string) {
    stopQrTimers();
    clearAutoClose();
    knownPeerAddedAt = null;
    successPeer = peerName;
    modal = "success";
    autoCloseTimer = setTimeout(() => {
      if (!destroyed && modal === "success") {
        closeModal();
      }
    }, 2200);
  }

  function syncRemaining() {
    remainingSec = Math.max(0, Math.ceil((inviteExpiresAt - Date.now()) / 1000));
    if (remainingSec <= 0 && countdownTimer) {
      clearInterval(countdownTimer);
      countdownTimer = null;
    }
  }

  async function load() {
    try {
      const next = await api.devices();
      if (destroyed) return;
      loadedOnce = true;
      devices = next;
      const self = next.find((d) => d.is_self);
      if (self && !editingName) myName = self.name;

      // Auto-detect when a peer connects (or re-pairs) via our open QR invite
      if (modal === "qr") {
        if (knownPeerAddedAt === null) {
          knownPeerAddedAt = new Map(next.filter((d) => !d.is_self).map((d) => [d.id, d.added_at]));
        } else {
          const newcomer = next.find((d) => {
            if (d.is_self) return false;
            const prev = knownPeerAddedAt!.get(d.id);
            return prev === undefined || d.added_at > prev;
          });
          if (newcomer) {
            showSuccess(newcomer.name);
          }
        }
      }
    } catch (e) {
      onerror(e);
    }
  }

  $effect(() => {
    tick;
    load();
  });

  $effect(() => {
    const el = dialogEl;
    if (!el) return;
    const isOpen = modal !== null;
    el.setAttribute("closedby", modal === "connecting" ? "none" : "any");
    if (isOpen && !el.open) {
      el.showModal();
    } else if (!isOpen && el.open) {
      el.close();
    }
  });

  onMount(() => {
    // online dots are not pushed for every reconnect; poll gently while the page is open
    pollTimer = setInterval(() => {
      if (!document.hidden) load();
    }, 5000);
    const onVis = () => {
      if (!document.hidden) {
        if (modal === "qr" && inviteExpiresAt > 0) syncRemaining();
        load();
      }
    };
    document.addEventListener("visibilitychange", onVis);
    return () => {
      document.removeEventListener("visibilitychange", onVis);
    };
  });

  onDestroy(() => {
    destroyed = true;
    stopQrTimers();
    clearAutoClose();
    if (pollTimer) clearInterval(pollTimer);
    if (copiedTimer) clearTimeout(copiedTimer);
    if (idCopiedTimer) clearTimeout(idCopiedTimer);
    if (nameSavedTimer) clearTimeout(nameSavedTimer);
    if (dialogEl?.open) dialogEl.close();
  });

  function startQrTimers() {
    stopQrTimers();
    syncRemaining();
    countdownTimer = setInterval(() => {
      syncRemaining();
    }, 1000);
    qrPollTimer = setInterval(() => {
      if (!document.hidden && modal === "qr") load();
    }, 2000);
  }

  async function generateInvite() {
    const seq = ++qrSeq;
    inviteLoading = true;
    inviteError = null;
    copied = false;
    remainingSec = INVITE_TTL_SEC;
    try {
      const nextCode = await api.inviteCode();
      const nextQr = await QRCode.toDataURL(nextCode, {
        margin: 1,
        width: 240,
        errorCorrectionLevel: "M",
        color: { dark: "#142020", light: "#ffffff" },
      });
      if (destroyed || seq !== qrSeq) return;
      invite = nextCode;
      qr = nextQr;
      inviteExpiresAt = Date.now() + INVITE_TTL_SEC * 1000;
      startQrTimers();
    } catch (e) {
      if (destroyed || seq !== qrSeq) return;
      inviteError = errorText(e);
      stopQrTimers();
    } finally {
      if (seq === qrSeq) inviteLoading = false;
    }
  }

  function openChoice() {
    stopQrTimers();
    clearAutoClose();
    modal = "choice";
  }

  function openQr() {
    clearAutoClose();
    invite = null;
    qr = null;
    inviteExpiresAt = 0;
    knownPeerAddedAt = loadedOnce ? new Map(peers.map((d) => [d.id, d.added_at])) : null;
    modal = "qr";
    void generateInvite();
  }

  async function openManual(prefill?: string, err?: string | null) {
    stopQrTimers();
    clearAutoClose();
    if (prefill !== undefined) code = prefill;
    joinError = err ?? null;
    modal = "manual";
    await flushDom();
    manualInputEl?.focus();
  }

  async function copyInvite() {
    if (!invite) return;
    try {
      await navigator.clipboard.writeText(invite);
      copied = true;
      if (copiedTimer) clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = false), 1600);
    } catch (e) {
      onerror(e);
    }
  }

  async function copyId() {
    if (!info?.device_id) return;
    try {
      await navigator.clipboard.writeText(info.device_id);
      idCopied = true;
      if (idCopiedTimer) clearTimeout(idCopiedTimer);
      idCopiedTimer = setTimeout(() => (idCopied = false), 1600);
    } catch (e) {
      onerror(e);
    }
  }

  async function pasteFromClipboard() {
    try {
      const text = (await navigator.clipboard.readText())?.trim();
      if (text) {
        code = text;
        joinError = null;
        return;
      }
    } catch {
      // Clipboard read may be denied on some webviews; focus input so user can paste manually.
    }
    manualInputEl?.focus();
  }

  async function joinCode(raw: string) {
    const c = raw.trim();
    if (!c || joining) return;
    stopQrTimers();
    clearAutoClose();
    joining = true;
    joinError = null;
    modal = "connecting";
    try {
      const host = await api.join(c);
      if (destroyed) return;
      code = "";
      showSuccess(host);
      void load();
    } catch (e) {
      if (destroyed) return;
      code = c;
      joinError = errorText(e);
      modal = "manual";
    } finally {
      joining = false;
    }
  }

  async function scanQr() {
    if (joining || scanning) return;
    scanning = true;
    joinError = null;
    try {
      const scanned = await api.scanQr();
      if (destroyed) return;
      const trimmed = scanned?.trim();
      if (!trimmed) return;
      if (/^NP1-/i.test(trimmed)) {
        await joinCode(trimmed);
      } else {
        await openManual(trimmed, t("devices.invalidCode"));
      }
    } catch (e) {
      if (destroyed) return;
      await openManual(undefined, errorText(e));
    } finally {
      scanning = false;
    }
  }

  async function startEditName() {
    myName = me?.name ?? myName;
    editingName = true;
    await flushDom();
    nameInputEl?.focus();
    nameInputEl?.select();
  }

  function cancelEditName() {
    myName = me?.name ?? myName;
    editingName = false;
  }

  async function saveName() {
    const n = myName.trim();
    const current = me?.name ?? "";
    editingName = false;
    if (!n || n === current) {
      myName = current || n;
      return;
    }
    try {
      await api.renameDevice(n);
      nameSaved = true;
      if (nameSavedTimer) clearTimeout(nameSavedTimer);
      nameSavedTimer = setTimeout(() => (nameSaved = false), 2000);
      load();
    } catch (e) {
      myName = current;
      onerror(e);
    }
  }

  async function remove(d: Device) {
    if (
      !(await confirmAction({
        message: t("devices.disconnectConfirm", { name: d.name }),
        confirmLabel: t("common.delete"),
        danger: true,
      }))
    ) {
      return;
    }
    try {
      await api.removeDevice(d.id);
      load();
    } catch (e) {
      onerror(e);
    }
  }

  function handleBackdropClick(e: MouseEvent) {
    if (modal === "connecting" || !dialogEl?.open || e.target !== dialogEl) return;
    if (e.clientX === 0 && e.clientY === 0 && e.detail === 0) return;
    const rect = dialogEl.getBoundingClientRect();
    const inside =
      e.clientX >= rect.left &&
      e.clientX <= rect.right &&
      e.clientY >= rect.top &&
      e.clientY <= rect.bottom;
    if (!inside) closeModal();
  }
</script>

{#snippet statusPill()}
  <span
    class="status-pill"
    class:online={onlineCount > 0}
  >
    <span class="dot" class:online={onlineCount > 0} aria-hidden="true"></span>
    {onlineCount > 0 ? t("devices.onlineCount", { n: onlineCount }) : t("devices.offline")}
  </span>
{/snippet}

{#snippet modalBody()}
  {#if modal === "choice"}
    <div class="mb-3.5 flex items-center justify-between gap-2">
      <h4 id="pairing-dialog-title" class="text-base font-semibold">{t("devices.addDevice")}</h4>
      {#if !narrow}
        <button
          type="button"
          class="icon-btn"
          aria-label={t("common.close")}
          title={t("common.close")}
          onclick={closeModal}
        >
          <X size={16} />
        </button>
      {/if}
    </div>
    <div class="flex flex-col gap-2">
      {#if isAndroid}
        <button type="button" class="choice-card highlighted" disabled={joining || scanning} onclick={() => { closeModal(); void scanQr(); }}>
          <span class="choice-icon accent"><ScanLine size={18} /></span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-semibold">{t("devices.scanQrFull")}</span>
            <span class="block text-xs" style="color: var(--fg-dim)">{t("devices.scanQrHint")}</span>
          </span>
          <ChevronRight size={16} style="color: var(--accent)" />
        </button>
        <button type="button" class="choice-card" onclick={openQr}>
          <span class="choice-icon"><QrCode size={18} /></span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-semibold">{t("devices.showPhoneQr")}</span>
            <span class="block text-xs" style="color: var(--fg-dim)">{t("devices.showPhoneQrHint")}</span>
          </span>
          <ChevronRight size={16} style="color: var(--fg-dim)" />
        </button>
        <button type="button" class="choice-card" onclick={() => void openManual()}>
          <span class="choice-icon"><KeyRound size={18} /></span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-semibold">{t("devices.enterCode")}</span>
            <span class="block text-xs" style="color: var(--fg-dim)">{t("devices.enterCodeHint")}</span>
          </span>
          <ChevronRight size={16} style="color: var(--fg-dim)" />
        </button>
      {:else}
        <button type="button" class="choice-card highlighted" onclick={openQr}>
          <span class="choice-icon accent"><QrCode size={18} /></span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-semibold">{t("devices.showQr")}</span>
            <span class="block text-xs" style="color: var(--fg-dim)">{t("devices.showQrHint")}</span>
          </span>
          <ChevronRight size={16} style="color: var(--accent)" />
        </button>
        <button type="button" class="choice-card" onclick={() => void openManual()}>
          <span class="choice-icon"><KeyRound size={18} /></span>
          <span class="min-w-0 flex-1">
            <span class="block text-sm font-semibold">{t("devices.enterCode")}</span>
            <span class="block text-xs" style="color: var(--fg-dim)">{t("devices.enterCodeDesktopHint")}</span>
          </span>
          <ChevronRight size={16} style="color: var(--fg-dim)" />
        </button>
      {/if}
    </div>
  {:else if modal === "qr"}
    <div class="mb-3 flex items-center justify-between gap-2">
      <h4 id="pairing-dialog-title" class="text-base font-semibold">
        {isAndroid ? t("devices.showPhoneQrShort") : t("devices.addDevice")}
      </h4>
      {#if !narrow}
        <button
          type="button"
          class="icon-btn"
          aria-label={t("common.close")}
          title={t("common.close")}
          onclick={closeModal}
        >
          <X size={16} />
        </button>
      {/if}
    </div>

    <ol class="mb-3.5 space-y-1 text-xs leading-relaxed" style="color: var(--fg-dim)">
      <li><span class="font-semibold" style="color: var(--fg)">1.</span> {t("devices.qrStep1")}</li>
      <li><span class="font-semibold" style="color: var(--fg)">2.</span> {t("devices.qrStep2")}</li>
    </ol>

    <div class="qr-box">
      {#if inviteLoading && !qr}
        <div class="flex h-[200px] w-[200px] items-center justify-center">
          <div class="spinner" aria-label={t("common.loading")}></div>
        </div>
      {:else if inviteError}
        <div class="flex flex-col items-center gap-3 px-3 py-6 text-center">
          <p class="text-xs" style="color: var(--danger)">{inviteError}</p>
          <button type="button" class="secondary text-xs" onclick={() => void generateInvite()}>
            <RefreshCw size={14} />
            <span>{t("devices.newCode")}</span>
          </button>
        </div>
      {:else if qr}
        <div class="rounded-2xl bg-white p-2.5 shadow-sm" class:opacity-35={remainingSec <= 0}>
          <img src={qr} alt={t("devices.qrAlt")} class="block rounded-lg" width="196" height="196" />
        </div>
      {/if}
    </div>

    {#if !inviteError}
      <div class="mt-3 flex items-center justify-center">
        {#if remainingSec > 0}
          <div class="waiting-pill" role="status">
            <span class="pulse-dot" aria-hidden="true"></span>
            <span>{t("devices.qrWaiting")}</span>
            <span class="opacity-50">·</span>
            <span class="font-mono tabular-nums">{formattedTimer}</span>
          </div>
        {:else}
          <button type="button" class="expired-pill" onclick={() => void generateInvite()}>
            <span>{t("devices.qrExpired")}</span>
            <span>·</span>
            <span class="inline-flex items-center gap-1 font-semibold">
              <RefreshCw size={12} />
              {t("devices.newCode")}
            </span>
          </button>
        {/if}
      </div>

      {#if invite}
        <div class="code-row mt-3">
          <code class="min-w-0 flex-1 truncate font-mono text-xs" style="color: var(--fg-dim)">{maskedInvite}</code>
          <button
            type="button"
            class="copy-pill"
            class:copied
            disabled={inviteLoading}
            onclick={copyInvite}
          >
            {#if copied}<Check size={13} /><span>{t("common.copied")}</span>{:else}<Copy size={13} /><span>{t("common.copy")}</span>{/if}
          </button>
          <button
            type="button"
            class="icon-btn"
            disabled={inviteLoading}
            title={t("devices.newCode")}
            aria-label={t("devices.newCode")}
            onclick={() => void generateInvite()}
          >
            <RefreshCw size={14} class={inviteLoading ? "spin" : ""} />
          </button>
        </div>
        <p class="mt-2 text-center text-xs" style="color: var(--fg-dim)">
          {t("devices.qrTextHint")}
        </p>
      {/if}
    {/if}
  {:else if modal === "manual"}
    <div class="mb-3 flex items-center justify-between gap-2">
      <h4 id="pairing-dialog-title" class="text-base font-semibold">{t("devices.enterCode")}</h4>
      {#if !narrow}
        <button
          type="button"
          class="icon-btn"
          aria-label={t("common.close")}
          title={t("common.close")}
          onclick={closeModal}
        >
          <X size={16} />
        </button>
      {/if}
    </div>
    <p class="mb-3 text-xs leading-relaxed" style="color: var(--fg-dim)">
      {t("devices.enterCodePrompt")}
    </p>
    <form
      class="flex flex-col gap-3"
      onsubmit={(e) => {
        e.preventDefault();
        void joinCode(code);
      }}
    >
      <div class="flex gap-2">
        <input
          bind:this={manualInputEl}
          class="field min-w-0 flex-1 font-mono text-xs"
          type="text"
          placeholder="NP1-…"
          aria-label={t("devices.enterCode")}
          bind:value={code}
          autocomplete="off"
          autocorrect="off"
          autocapitalize="none"
          spellcheck="false"
        />
        <button type="button" class="soft-btn shrink-0" onclick={() => void pasteFromClipboard()}>
          <ClipboardPaste size={14} />
          <span>{t("devices.paste")}</span>
        </button>
      </div>
      {#if joinError}
        <p class="rounded-lg px-3 py-2 text-xs" role="alert" style="background: var(--danger-soft); color: var(--danger-soft-fg)">
          {joinError}
        </p>
      {/if}
      <button type="submit" class="primary w-full justify-center py-2.5 text-sm" disabled={joining || !code.trim()}>
        {t("devices.connectBtn")}
      </button>
    </form>
  {:else if modal === "connecting"}
    <div class="flex flex-col items-center gap-3 py-8 text-center" role="status">
      <div class="spinner lg"></div>
      <div id="pairing-dialog-title" class="text-sm font-semibold">{t("devices.connecting")}</div>
      <div class="text-xs" style="color: var(--fg-dim)">{t("devices.connectingDesc")}</div>
    </div>
  {:else if modal === "success"}
    <div class="flex flex-col items-center gap-3 py-6 text-center" role="status">
      <div class="success-circle">
        <Check size={28} strokeWidth={2.5} />
      </div>
      <div class="space-y-1">
        <div id="pairing-dialog-title" class="text-base font-semibold">
          {t("devices.connectedTitle", { host: successPeer })}
        </div>
        <div class="text-xs" style="color: var(--fg-dim)">{t("devices.connectedDesc")}</div>
      </div>
      <button type="button" class="primary mt-2 px-6 py-2 text-sm" onclick={closeModal}>
        {t("common.done")}
      </button>
    </div>
  {/if}
{/snippet}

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
      {#if peers.length > 0}
        <button type="button" class="add-pill ml-auto" onclick={openChoice}>
          <Plus size={14} />
          <span>{t("devices.add")}</span>
        </button>
      {/if}
    </div>
  {:else}
    <header class="flex h-12 shrink-0 items-center gap-2.5 border-b px-3.5" style="border-color: var(--border)">
      {#if showDrawerToggle}
        <button
          type="button"
          class="icon-btn"
          aria-label={t("nav.folders")}
          title={t("nav.folders")}
          onclick={() => onopenDrawer?.()}
        >
          <Menu size={18} />
        </button>
      {/if}
      <h1 class="text-base font-semibold">{t("devices.title")}</h1>
      {#if peers.length > 0}
        {@render statusPill()}
        <button type="button" class="add-pill ml-auto" onclick={openChoice}>
          <Plus size={14} />
          <span>{t("devices.add")}</span>
        </button>
      {/if}
    </header>
  {/if}

  <div class="min-h-0 flex-1 overflow-y-auto">
    <div
      class="mx-auto flex min-h-full max-w-xl flex-col {embedded ? 'px-4 pt-4' : 'px-5 pt-5'} text-sm"
      style="padding-bottom: calc(1.25rem + var(--safe-bottom))"
    >
      {#if peers.length === 0}
        <!-- Empty state: one platform-smart primary action -->
        <div class="flex flex-col gap-3">
          <div class="card flex flex-col items-center gap-4 px-5 py-7 text-center sm:px-6 sm:py-8">
            <div class="hero-icon">
              <Link2 size={26} strokeWidth={1.9} />
            </div>
            <div class="max-w-sm space-y-1.5">
              <h2 class="text-base font-semibold">
                {isAndroid ? t("devices.emptyTitle") : t("devices.emptyTitleDesktop")}
              </h2>
              <p class="text-xs leading-relaxed" style="color: var(--fg-dim)">
                {t("devices.emptyDesc")}
              </p>
            </div>

            {#if isAndroid}
              <button
                type="button"
                class="primary hero-cta w-full"
                disabled={joining || scanning}
                onclick={() => void scanQr()}
              >
                <ScanLine size={20} />
                <span class="min-w-0 text-left">
                  <span class="block text-sm font-semibold leading-tight">
                    {scanning ? t("devices.scanningQr") : t("devices.scanQrFull")}
                  </span>
                  <span class="block text-xs opacity-85">{t("devices.scanQrHint")}</span>
                </span>
              </button>
            {:else}
              <div class="flex w-full max-w-xs flex-col gap-2">
                <button type="button" class="primary w-full justify-center py-3 text-sm" onclick={openQr}>
                  <QrCode size={18} />
                  <span>{t("devices.showQr")}</span>
                </button>
                <button type="button" class="secondary w-full justify-center py-2.5 text-xs" onclick={() => void openManual()}>
                  <KeyRound size={15} />
                  <span>{t("devices.enterCodeOther")}</span>
                </button>
              </div>
            {/if}
          </div>

          {#if isAndroid}
            <div class="grid grid-cols-2 gap-2.5">
              <button type="button" class="tile-btn" onclick={openQr}>
                <QrCode size={18} style="color: var(--accent)" />
                <span class="text-xs font-medium leading-tight">{t("devices.showPhoneQr")}</span>
              </button>
              <button type="button" class="tile-btn" onclick={() => void openManual()}>
                <KeyRound size={18} style="color: var(--fg-dim)" />
                <span class="text-xs font-medium leading-tight">{t("devices.enterCode")}</span>
              </button>
            </div>
          {/if}
        </div>
      {:else}
        <!-- Paired devices list -->
        <div class="flex flex-col gap-3">
          {#if embedded}
            <div class="flex items-center justify-between px-1">
              <span class="section-label">{t("devices.connectedSection")}</span>
              {@render statusPill()}
            </div>
          {/if}

          <ul class="card divide-y">
            {#each peers as d (d.id)}
              <li class="flex items-center gap-3 px-3.5 py-3" style="border-color: var(--border)">
                <span class="device-tile">
                  {#if isPhone(d.name)}<Smartphone size={18} />{:else}<Laptop size={18} />{/if}
                </span>
                <div class="min-w-0 flex-1">
                  <div class="truncate text-sm font-medium">{d.name}</div>
                  <div class="mt-0.5 flex items-center gap-1.5 text-xs" style="color: var(--fg-dim)">
                    <span class="dot" class:online={d.online} aria-hidden="true"></span>
                    <span>{d.online ? t("devices.online") : t("devices.offline")}</span>
                    <span>·</span>
                    <span>{t("devices.added", { date: formatDate(d.added_at) })}</span>
                  </div>
                </div>
                <button
                  type="button"
                  class="icon-btn disconnect-btn"
                  title={t("devices.disconnectNamed", { name: d.name })}
                  aria-label={t("devices.disconnectNamed", { name: d.name })}
                  onclick={() => remove(d)}
                >
                  <X size={16} />
                </button>
              </li>
            {/each}
          </ul>

          {#if isAndroid}
            <button
              type="button"
              class="secondary w-full justify-center py-2.5 text-xs font-semibold"
              disabled={joining || scanning}
              onclick={() => void scanQr()}
            >
              <ScanLine size={16} />
              <span>{scanning ? t("devices.scanningQr") : t("devices.scanQrAnother")}</span>
            </button>
          {:else}
            <p class="px-1 text-xs" style="color: var(--fg-dim)">
              {t("devices.syncAutoHint")}
            </p>
          {/if}
        </div>
      {/if}

      <!-- Compact bottom "This device" card -->
      <div class="mt-auto pt-5">
        <div class="card px-3.5 py-2.5">
          <div class="flex items-center gap-2">
            <span class="shrink-0 text-xs font-medium" style="color: var(--fg-dim)">{t("devices.thisDevice")}</span>
            {#if editingName}
              <input
                bind:this={nameInputEl}
                class="field min-w-0 flex-1 !py-1 text-xs font-medium"
                aria-label={t("devices.thisDevice")}
                bind:value={myName}
                onblur={() => void saveName()}
                onkeydown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    (e.target as HTMLInputElement).blur();
                  } else if (e.key === "Escape") {
                    e.preventDefault();
                    cancelEditName();
                  }
                }}
              />
              <button
                type="button"
                class="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md"
                style="background: var(--accent-soft); color: var(--accent)"
                aria-label={t("common.save")}
                title={t("common.save")}
                onmousedown={(e) => e.preventDefault()}
                onclick={() => void saveName()}
              >
                <Check size={14} />
              </button>
            {:else}
              <span class="min-w-0 flex-1 truncate text-right text-xs font-semibold">
                {myName || me?.name || ""}
              </span>
              {#if nameSaved}
                <span class="shrink-0 text-xs font-medium" role="status" style="color: var(--ok)">
                  {t("devices.saved")}
                </span>
              {/if}
              <button
                type="button"
                class="icon-btn shrink-0"
                aria-label={t("devices.rename")}
                title={t("devices.rename")}
                onclick={() => void startEditName()}
              >
                <Pencil size={13} />
              </button>
            {/if}
            {#if info}
              <button
                type="button"
                class="id-toggle shrink-0"
                class:active={showId}
                aria-expanded={showId}
                onclick={() => (showId = !showId)}
              >
                {t("devices.idToggle")}
              </button>
            {/if}
          </div>

          {#if showId && info}
            <div class="mt-2 space-y-1.5 border-t pt-2" style="border-color: var(--border)">
              <div class="flex items-center gap-2">
                <code class="min-w-0 flex-1 truncate rounded-md px-2 py-1 font-mono text-xs" style="background: var(--bg-hover); color: var(--fg-dim)">
                  {info.device_id}
                </code>
                <button
                  type="button"
                  class="copy-pill shrink-0"
                  class:copied={idCopied}
                  aria-label={t("devices.copyId")}
                  title={t("devices.copyId")}
                  onclick={copyId}
                >
                  {#if idCopied}<Check size={13} /><span>{t("common.copied")}</span>{:else}<Copy size={13} /><span>{t("common.copy")}</span>{/if}
                </button>
              </div>
              <p class="text-xs" style="color: var(--fg-dim)">
                {t("devices.idHint")}
              </p>
            </div>
          {/if}
        </div>
      </div>
    </div>
  </div>
</div>

{#if narrow}
  <dialog
    bind:this={dialogEl}
    class="np-dialog np-dialog-sheet"
    aria-labelledby="pairing-dialog-title"
    use:sheetSwipe={() => {
      if (modal !== "connecting") closeModal();
    }}
    oncancel={(e) => {
      e.preventDefault();
      if (modal !== "connecting") closeModal();
    }}
    onclose={() => {
      if (!destroyed && modal !== null && modal !== "connecting") closeModal();
    }}
    onclick={handleBackdropClick}
  >
    <div class="flex justify-center pt-2.5 pb-1">
      <span class="h-1 w-10 rounded-full opacity-35" style="background: var(--fg-dim);" aria-hidden="true"></span>
    </div>
    <div class="px-5 pt-2" style="padding-bottom: calc(1.5rem + var(--safe-bottom))">
      {@render modalBody()}
    </div>
  </dialog>
{:else}
  <dialog
    bind:this={dialogEl}
    class="np-dialog"
    style="max-width: 400px;"
    aria-labelledby="pairing-dialog-title"
    oncancel={(e) => {
      e.preventDefault();
      if (modal !== "connecting") closeModal();
    }}
    onclose={() => {
      if (!destroyed && modal !== null && modal !== "connecting") closeModal();
    }}
    onclick={handleBackdropClick}
  >
    <div class="p-5">
      {@render modalBody()}
    </div>
  </dialog>
{/if}

<style>
  .section-label {
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--fg-dim);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .card {
    border: 1px solid var(--border);
    border-radius: 14px;
    background: var(--bg-elevated);
  }
  .card > li + li {
    border-top: 1px solid var(--border);
  }
  .hero-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 3.5rem;
    height: 3.5rem;
    border-radius: 16px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .device-tile {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2.5rem;
    height: 2.5rem;
    flex-shrink: 0;
    border-radius: 12px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .field {
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 0.55rem 0.75rem;
    background: var(--bg);
    outline: none;
  }
  .field:focus {
    border-color: var(--accent);
  }
  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 1.85rem;
    height: 1.85rem;
    border-radius: 8px;
    color: var(--fg-dim);
    transition: background 140ms ease, color 140ms ease;
  }
  .icon-btn:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg);
  }
  .icon-btn:disabled {
    opacity: 0.45;
  }
  .disconnect-btn {
    min-width: 32px;
    min-height: 32px;
  }
  @media (pointer: coarse) {
    .disconnect-btn {
      min-width: 40px;
      min-height: 40px;
    }
  }
  .primary,
  .secondary,
  .soft-btn {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    border-radius: 12px;
    padding: 0.55rem 0.95rem;
    font-weight: 600;
    transition: background 140ms ease, opacity 140ms ease, transform 120ms ease;
  }
  .primary {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .primary:hover:not(:disabled) {
    background: var(--accent-strong);
  }
  .primary:disabled {
    opacity: 0.5;
  }
  .hero-cta {
    justify-content: center;
    gap: 0.65rem;
    padding: 0.85rem 1rem;
    border-radius: 14px;
  }
  .secondary {
    border: 1px solid var(--border);
    background: var(--bg-elevated);
    color: var(--fg);
  }
  .secondary:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .secondary:disabled {
    opacity: 0.45;
  }
  .soft-btn {
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 0.78rem;
    padding: 0.45rem 0.75rem;
    border-radius: 10px;
  }
  .soft-btn:hover:not(:disabled) {
    opacity: 0.88;
  }
  .tile-btn {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.4rem;
    border: 1px solid var(--border);
    border-radius: 14px;
    background: var(--bg-elevated);
    padding: 0.85rem 0.65rem;
    text-align: center;
    transition: background 140ms ease;
  }
  .tile-btn:hover {
    background: var(--bg-hover);
  }
  .add-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    border-radius: 9999px;
    padding: 0.3rem 0.72rem;
    font-size: 0.76rem;
    font-weight: 600;
    background: var(--accent-soft);
    color: var(--accent);
    transition: opacity 140ms ease;
  }
  .add-pill:hover {
    opacity: 0.85;
  }
  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    border-radius: 9999px;
    padding: 0.16rem 0.58rem;
    font-size: 0.72rem;
    font-weight: 550;
    background: var(--bg-hover);
    color: var(--fg-dim);
  }
  .status-pill.online {
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--fg-dim);
  }
  .dot.online {
    background: var(--ok);
  }
  .id-toggle {
    padding: 0.22rem 0.48rem;
    border-radius: 6px;
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--fg-dim);
    transition: background 140ms ease, color 140ms ease;
  }
  .id-toggle:hover {
    background: var(--bg-hover);
  }
  .id-toggle.active {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .choice-card {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 0.75rem;
    text-align: left;
    background: var(--bg-elevated);
    transition: background 140ms ease, border-color 140ms ease;
  }
  .choice-card:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .choice-card.highlighted {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 30%, transparent);
  }
  .choice-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2.5rem;
    height: 2.5rem;
    flex-shrink: 0;
    border-radius: 12px;
    background: var(--bg-hover);
    color: var(--fg);
  }
  .choice-icon.accent {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .qr-box {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 220px;
    border: 1px solid var(--border);
    border-radius: 16px;
    background: var(--bg-list);
    padding: 0.75rem;
  }
  .waiting-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.45rem;
    border-radius: 9999px;
    padding: 0.3rem 0.75rem;
    font-size: 0.75rem;
    font-weight: 550;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .expired-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    border-radius: 9999px;
    padding: 0.3rem 0.75rem;
    font-size: 0.75rem;
    background: var(--warn-soft);
    color: var(--warn-soft-fg);
  }
  .pulse-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--accent);
    animation: np-pulse 1.6s ease-in-out infinite;
  }
  .code-row {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    border: 1px solid var(--border);
    border-radius: 12px;
    background: var(--bg-list);
    padding: 0.45rem 0.5rem 0.45rem 0.7rem;
  }
  .copy-pill {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    border-radius: 8px;
    padding: 0.3rem 0.6rem;
    font-size: 0.74rem;
    font-weight: 600;
    background: var(--accent-soft);
    color: var(--accent);
    transition: opacity 140ms ease;
  }
  .copy-pill:hover:not(:disabled) {
    opacity: 0.85;
  }
  .copy-pill.copied {
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .success-circle {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 3.5rem;
    height: 3.5rem;
    border-radius: 9999px;
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .spinner {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    border: 2.5px solid var(--accent-soft);
    border-top-color: var(--accent);
    animation: np-spin 0.75s linear infinite;
  }
  .spinner.lg {
    width: 38px;
    height: 38px;
    border-width: 3px;
  }
  :global(.spin) {
    animation: np-spin 0.75s linear infinite;
  }
  @keyframes np-spin {
    to {
      transform: rotate(360deg);
    }
  }
  @keyframes np-pulse {
    0%,
    100% {
      opacity: 1;
      transform: scale(1);
    }
    50% {
      opacity: 0.4;
      transform: scale(0.8);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .pulse-dot {
      animation: none;
    }
  }
</style>
