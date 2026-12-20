<script lang="ts">
  import { onDestroy } from "svelte";
  import { CheckSquare, FileText, Lock, LockOpen, Plus } from "@lucide/svelte";
  import type { View, VoiceResult } from "../lib/api";
  import { t } from "../lib/i18n";
  import {
    startRecording,
    voiceState,
  } from "../lib/voice.svelte";
  import VoiceHud from "./VoiceHud.svelte";

  let {
    view,
    openTasksCount = 0,
    vaultOpen = false,
    showFab = true,
    voiceActive = false,
    onselect,
    onnew,
    onvoice,
  }: {
    view: View;
    openTasksCount?: number;
    vaultOpen?: boolean;
    showFab?: boolean;
    voiceActive?: boolean;
    onselect: (v: View) => void;
    onnew?: () => void;
    onvoice?: (result: VoiceResult) => void | Promise<void>;
  } = $props();

  const isNotesActive = $derived(
    view.kind === "all" || view.kind === "folder" || view.kind === "trash",
  );
  const isTasksActive = $derived(view.kind === "tasks");
  const isVaultActive = $derived(view.kind === "vault");
  const inVault = $derived(view.kind === "vault");
  const taskBadge = $derived(openTasksCount > 99 ? "99+" : String(openTasksCount));

  const voiceBusy = $derived(voiceState.status === "transcribing");
  const isVoiceShown = $derived(
    voiceActive || (voiceState.target === "list" && voiceState.status !== "idle"),
  );

  // Single FAB: short tap = onnew(), long press (~380ms) = voice recording
  const HOLD_THRESHOLD_MS = 380;
  let fabHolding = $state(false);
  let holdTimer: ReturnType<typeof setTimeout> | null = null;
  let activePointerId: number | null = null;
  let usedHoldVoice = false;

  function clearHoldTimer() {
    if (holdTimer !== null) {
      clearTimeout(holdTimer);
      holdTimer = null;
    }
  }

  onDestroy(() => {
    clearHoldTimer();
  });

  function onFabPointerDown(e: PointerEvent) {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    if (voiceBusy || voiceState.status !== "idle") return;
    activePointerId = e.pointerId;
    usedHoldVoice = false;
    fabHolding = false;

    const btn = e.currentTarget as HTMLElement | null;
    try {
      btn?.setPointerCapture?.(e.pointerId);
    } catch {
      // ignore pointer capture failures
    }

    if (!onvoice) return;
    clearHoldTimer();
    holdTimer = setTimeout(() => {
      holdTimer = null;
      if (activePointerId !== e.pointerId) return;
      usedHoldVoice = true;
      fabHolding = true;
      void startRecording("list", inVault, (res) => onvoice?.(res), { from: "dialog" });
    }, HOLD_THRESHOLD_MS);
  }

  function onFabPointerUp(e: PointerEvent) {
    if (activePointerId !== null && e.pointerId !== activePointerId) return;
    clearHoldTimer();
    activePointerId = null;

    if (usedHoldVoice) {
      usedHoldVoice = false;
      fabHolding = false;
      return;
    }
    fabHolding = false;
    onnew?.();
  }

  function onFabPointerCancel(e: PointerEvent) {
    if (activePointerId !== null && e.pointerId !== activePointerId) return;
    clearHoldTimer();
    activePointerId = null;

    if (usedHoldVoice) {
      usedHoldVoice = false;
      fabHolding = false;
      return;
    }
    fabHolding = false;
  }

  function onFabClick(e: MouseEvent) {
    // Allow keyboard activation (detail === 0); pointer taps are handled in onFabPointerUp
    if (e.detail === 0) onnew?.();
  }
</script>

<div
  class="pointer-events-none fixed inset-x-4 z-30 flex items-center justify-center"
  style="bottom: calc(16px + var(--safe-bottom));"
>
  {#if isVoiceShown}
    <div class="pointer-events-auto flex w-full justify-center">
      <VoiceHud narrow={true} />
    </div>
  {:else}
    <div class="flex w-full items-center justify-between gap-3">
      <nav
        class="np-frost-pill pointer-events-auto flex items-center gap-1 rounded-full p-1.5"
        aria-label={t("app.name")}
      >
        <button
          type="button"
          class="dock-btn"
          class:active={isNotesActive}
          aria-current={isNotesActive ? "page" : undefined}
          onclick={() => onselect({ kind: "all" })}
        >
          <FileText size={18} strokeWidth={isNotesActive ? 2.2 : 1.9} />
          <span class="text-[11.5px] leading-none font-medium">{t("nav.notes")}</span>
        </button>

        <button
          type="button"
          class="dock-btn"
          class:active={isTasksActive}
          aria-current={isTasksActive ? "page" : undefined}
          onclick={() => onselect({ kind: "tasks" })}
        >
          <span class="relative inline-flex items-center justify-center">
            <CheckSquare size={18} strokeWidth={isTasksActive ? 2.2 : 1.9} />
            {#if openTasksCount > 0}
              <span
                class="absolute -top-1.5 -right-3 flex h-3.5 min-w-3.5 items-center justify-center rounded-full px-1 text-[9.5px] leading-none font-semibold tabular-nums"
                style="background: var(--accent); color: var(--accent-fg);"
              >
                {taskBadge}
              </span>
            {/if}
          </span>
          <span class="text-[11.5px] leading-none font-medium">{t("sidebar.tasks")}</span>
        </button>

        <button
          type="button"
          class="dock-btn"
          class:active={isVaultActive}
          aria-current={isVaultActive ? "page" : undefined}
          onclick={() => onselect({ kind: "vault" })}
        >
          {#if vaultOpen}
            <LockOpen size={18} strokeWidth={isVaultActive ? 2.2 : 1.9} />
          {:else}
            <Lock size={18} strokeWidth={isVaultActive ? 2.2 : 1.9} />
          {/if}
          <span class="text-[11.5px] leading-none font-medium">{t("sidebar.vault")}</span>
        </button>
      </nav>

      {#if showFab}
        <div class="pointer-events-auto relative shrink-0">
          {#if fabHolding}
            <div
              class="np-voice-pulse pointer-events-none absolute -inset-1.5 rounded-full"
              style="border: 2px solid var(--accent);"
              aria-hidden="true"
            ></div>
          {/if}
          <button
            type="button"
            class="np-fab-btn"
            class:holding={fabHolding}
            disabled={voiceBusy}
            aria-label={t("nav.newNote")}
            title={t("nav.newNote")}
            onpointerdown={onFabPointerDown}
            onpointerup={onFabPointerUp}
            onpointercancel={onFabPointerCancel}
            oncontextmenu={(e) => e.preventDefault()}
            onclick={onFabClick}
          >
            <Plus size={26} strokeWidth={2.4} />
          </button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .dock-btn {
    height: 44px;
    padding: 0 15px;
    border-radius: 9999px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    color: var(--fg-dim);
    transition: background 0.14s ease, color 0.14s ease, transform 0.1s ease;
    white-space: nowrap;
    touch-action: manipulation;
  }
  .dock-btn:active {
    transform: scale(0.95);
  }
  .dock-btn.active {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
  @media (max-width: 355px) {
    .dock-btn {
      padding: 0 11px;
    }
  }
</style>
