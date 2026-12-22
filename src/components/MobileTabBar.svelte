<script lang="ts">
  import { onDestroy } from "svelte";
  import { CheckSquare, FileText, Lock, LockOpen, Mic, Plus } from "@lucide/svelte";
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
  const activeTabIdx = $derived(isVaultActive ? 2 : isTasksActive ? 1 : isNotesActive ? 0 : -1);
  const taskBadge = $derived(openTasksCount > 99 ? "99+" : String(openTasksCount));

  const voiceBusy = $derived(voiceState.status === "transcribing");
  const isVoiceShown = $derived(
    voiceActive || (voiceState.target === "list" && voiceState.status !== "idle"),
  );

  // Single FAB: short tap = onnew(), long press (~580ms with shrinking ring) = voice recording
  const GRACE_MS = 80;
  const HOLD_THRESHOLD_MS = 580;
  let fabHolding = $state(false);
  let ringShrinking = $state(false);
  let graceTimer: ReturnType<typeof setTimeout> | null = null;
  let holdTimer: ReturnType<typeof setTimeout> | null = null;
  let activePointerId: number | null = null;
  let usedHoldVoice = false;
  let suppressNextClick = false;

  function clearHoldTimers() {
    if (graceTimer !== null) {
      clearTimeout(graceTimer);
      graceTimer = null;
    }
    if (holdTimer !== null) {
      clearTimeout(holdTimer);
      holdTimer = null;
    }
    ringShrinking = false;
  }

  onDestroy(() => {
    clearHoldTimers();
  });

  function onFabPointerDown(e: PointerEvent) {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    if (voiceBusy || voiceState.status !== "idle") return;
    activePointerId = e.pointerId;
    usedHoldVoice = false;
    suppressNextClick = false;
    fabHolding = true;

    const btn = e.currentTarget as HTMLElement | null;
    try {
      btn?.setPointerCapture?.(e.pointerId);
    } catch {
      // ignore pointer capture failures
    }

    if (!onvoice) return;
    clearHoldTimers();
    graceTimer = setTimeout(() => {
      graceTimer = null;
      if (activePointerId !== e.pointerId) return;
      ringShrinking = true;
    }, GRACE_MS);
    holdTimer = setTimeout(() => {
      holdTimer = null;
      if (activePointerId !== e.pointerId) return;
      usedHoldVoice = true;
      suppressNextClick = true;
      fabHolding = false;
      ringShrinking = false;
      try {
        navigator.vibrate?.(20);
      } catch {
        // ignore vibration unsupported
      }
      void startRecording("list", inVault, (res) => onvoice?.(res), { from: "dialog" });
    }, HOLD_THRESHOLD_MS);
  }

  function onFabPointerUp(e: PointerEvent) {
    if (activePointerId !== null && e.pointerId !== activePointerId) return;
    clearHoldTimers();
    activePointerId = null;

    if (usedHoldVoice) {
      usedHoldVoice = false;
      fabHolding = false;
      return;
    }
    fabHolding = false;
  }

  function onFabPointerCancel(e: PointerEvent) {
    if (activePointerId !== null && e.pointerId !== activePointerId) return;
    clearHoldTimers();
    activePointerId = null;

    if (usedHoldVoice) {
      usedHoldVoice = false;
      fabHolding = false;
      return;
    }
    fabHolding = false;
  }

  function onFabClick() {
    if (suppressNextClick) {
      suppressNextClick = false;
      return;
    }
    onnew?.();
  }
</script>

<div
  class="dock-scrim pointer-events-none fixed inset-x-0 bottom-0 z-20"
  aria-hidden="true"
></div>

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
        class="np-frost-pill dock-pill pointer-events-auto rounded-full p-1.5"
        aria-label={t("app.name")}
      >
        <div class="dock-track" style="--tab-count: 3; --active-idx: {activeTabIdx};">
          <div class="dock-indicator" class:hidden={activeTabIdx < 0} aria-hidden="true"></div>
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
        </div>
      </nav>

      {#if showFab}
        <div class="pointer-events-auto relative shrink-0">
          <div class="hold-ring" class:shrinking={ringShrinking} aria-hidden="true"></div>
          <button
            type="button"
            class="np-fab-btn relative"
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
          {#if onvoice}
            <span class="mic-corner-badge" aria-hidden="true">
              <Mic size={11} strokeWidth={2.5} />
            </span>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .dock-scrim {
    height: calc(92px + var(--safe-bottom));
    background: linear-gradient(
      to top,
      var(--bg-list) 0%,
      color-mix(in srgb, var(--bg-list) 82%, transparent) 55%,
      transparent 100%
    );
  }
  .dock-pill {
    background: color-mix(in srgb, var(--bg-card) 92%, transparent);
    backdrop-filter: blur(20px) saturate(160%);
    -webkit-backdrop-filter: blur(20px) saturate(160%);
  }
  .dock-track {
    position: relative;
    display: grid;
    grid-template-columns: repeat(var(--tab-count, 3), minmax(0, 1fr));
    align-items: center;
  }
  .dock-indicator {
    position: absolute;
    inset-block: 0;
    left: 0;
    width: calc(100% / var(--tab-count, 3));
    border-radius: 9999px;
    background: var(--accent-soft);
    transform: translate3d(calc(var(--active-idx, 0) * 100%), 0, 0);
    transition: transform 220ms var(--ease-out), opacity 160ms var(--ease-out);
    pointer-events: none;
  }
  .dock-indicator.hidden {
    opacity: 0;
  }
  .dock-btn {
    position: relative;
    z-index: 1;
    min-width: 0;
    height: 44px;
    padding: 0 14px;
    border-radius: 9999px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 2px;
    color: var(--fg-dim);
    transition: color 140ms var(--ease-out), transform 140ms var(--ease-out);
    white-space: nowrap;
    touch-action: manipulation;
  }
  .dock-btn:active {
    transform: scale(0.95);
  }
  .dock-btn.active {
    color: var(--accent-strong);
    font-weight: 600;
  }
  @media (max-width: 355px) {
    .dock-btn {
      padding: 0 10px;
    }
  }
  .hold-ring {
    position: absolute;
    inset: 0;
    border-radius: 9999px;
    border: 3px solid var(--accent);
    pointer-events: none;
    opacity: 0;
    transform: scale(1.68);
  }
  .hold-ring.shrinking {
    animation: fabShrinkToEdge 500ms linear forwards;
  }
  @keyframes fabShrinkToEdge {
    0% {
      transform: scale(1.68);
      opacity: 0.28;
    }
    70% {
      opacity: 0.88;
    }
    100% {
      transform: scale(1);
      opacity: 1;
    }
  }
  @keyframes fabHoldPulseReduced {
    0% {
      opacity: 0.25;
    }
    100% {
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dock-indicator {
      transition: none;
    }
    .hold-ring {
      transform: scale(1);
    }
    .hold-ring.shrinking {
      animation: fabHoldPulseReduced 500ms linear forwards;
    }
  }
  .mic-corner-badge {
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 22px;
    height: 22px;
    border-radius: 9999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: var(--bg-card);
    color: var(--accent-strong);
    border: 2px solid var(--bg-list);
    box-shadow: 0 2px 6px rgba(15, 45, 45, 0.2);
    pointer-events: none;
  }
</style>
