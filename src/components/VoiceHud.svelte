<script lang="ts">
  import { Lock, Square, X } from "@lucide/svelte";
  import { t } from "../lib/i18n";
  import { prefs } from "../lib/prefs";
  import {
    activeVoiceModelShortName,
    cancelRecording,
    formatVoiceDuration,
    stopRecording,
    voiceState,
  } from "../lib/voice.svelte";

  let {
    variant: _variant = "floating",
    narrow = false,
  }: {
    variant?: "floating" | "docked";
    narrow?: boolean;
  } = $props();

  const isRecording = $derived(voiceState.status === "recording");
  const isTranscribing = $derived(voiceState.status === "transcribing");
  const showStopButton = $derived(
    isRecording && (narrow || prefs.voiceMode === "tap" || voiceState.startedFrom === "dialog"),
  );
  const barCount = $derived(narrow ? 6 : voiceState.vault ? 9 : 11);
  const bars = $derived(voiceState.levels.slice(0, barCount));
  const elapsedLabel = $derived(formatVoiceDuration(voiceState.elapsedMs));
</script>

{#if isRecording || isTranscribing}
  <div
    class="voice-pill"
    class:compact-pad={isTranscribing}
    class:narrow-pill={narrow}
    class:np-frost-pill={narrow}
    role="status"
    aria-live="polite"
    aria-label={isRecording ? t("voice.recording") : t("voice.transcribing")}
  >
    {#key voiceState.status}
      <div class="voice-phase">
        {#if isRecording}
          {#if voiceState.vault && !narrow}
            <span class="vault-lock-chip">
              <Lock size={11} />
              <span>{t("voice.vaultOfflineShort")}</span>
            </span>
          {:else if voiceState.vault && narrow}
            <span class="vault-lock-icon" aria-label={t("voice.vaultOfflineShort")} title={t("voice.vaultOfflineShort")}>
              <Lock size={12} />
            </span>
          {/if}

          <span class="rec-dot" aria-hidden="true"></span>

          <div class="wave-bars" class:narrow-bars={narrow} aria-hidden="true">
            {#each bars as lvl, idx (idx)}
              {@const minScale = narrow ? 0.2 : 0.18}
              {@const scaleY = lvl < 0.08 ? minScale : Number((minScale + lvl * (1 - minScale)).toFixed(3))}
              <span
                class="wave-bar"
                style="transform: scaleY({scaleY}); opacity: {lvl < 0.08 ? 0.55 : Math.min(1, 0.72 + lvl * 0.28).toFixed(3)}"
              ></span>
            {/each}
          </div>

          {#if narrow}
            <span class="narrow-timer tabular-nums">{elapsedLabel}</span>
          {/if}

          <div class="pill-actions">
            {#if narrow}
              <button
                type="button"
                class="narrow-cancel-btn"
                aria-label={t("voice.cancel")}
                title={t("voice.cancel")}
                onpointerdown={(e) => e.stopPropagation()}
                onclick={() => cancelRecording()}
              >
                {t("common.cancel")}
              </button>
              {#if showStopButton}
                <button
                  type="button"
                  class="narrow-stop-btn"
                  aria-label={t("voice.stop")}
                  title={t("voice.stop")}
                  onpointerdown={(e) => e.stopPropagation()}
                  onclick={() => stopRecording()}
                >
                  {t("common.done")}
                </button>
              {/if}
            {:else}
              <button
                type="button"
                class="pill-btn-cancel"
                aria-label={t("voice.cancel")}
                title={t("voice.cancel")}
                onpointerdown={(e) => e.stopPropagation()}
                onclick={() => cancelRecording()}
              >
                <X size={13} />
              </button>
              {#if showStopButton}
                <button
                  type="button"
                  class="pill-btn-stop"
                  aria-label={t("voice.stop")}
                  title={t("voice.stop")}
                  onpointerdown={(e) => e.stopPropagation()}
                  onclick={() => stopRecording()}
                >
                  <Square size={10} fill="currentColor" />
                </button>
              {/if}
            {/if}
          </div>
        {:else}
          {#if voiceState.vault}
            <span class={narrow ? "vault-lock-icon" : "vault-lock-chip"}>
              <Lock size={11} />
              {#if !narrow}
                <span>{t("voice.vaultOfflineShort")}</span>
              {/if}
            </span>
          {/if}
          <span class="spin-ring" aria-hidden="true"></span>
          <span class="truncate text-xs font-semibold whitespace-nowrap">{t("voice.transcribing")}</span>
          <span class="truncate text-xs whitespace-nowrap" style="color: var(--fg-dim)">· {activeVoiceModelShortName()}</span>
        {/if}
      </div>
    {/key}
  </div>
{/if}

<style>
  .voice-pill {
    display: inline-flex;
    align-items: center;
    gap: 12px;
    height: 44px;
    padding: 0 8px 0 14px;
    border-radius: 9999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    box-shadow: 0 12px 32px rgba(15, 32, 32, 0.14), 0 2px 8px rgba(15, 32, 32, 0.06);
    color: var(--fg);
    user-select: none;
    -webkit-user-select: none;
    max-width: calc(100vw - 24px);
    opacity: 1;
    transform: translate3d(0, 0, 0) scale(1);
    transition: opacity 180ms var(--ease-out), transform 180ms var(--ease-out);
  }
  @starting-style {
    .voice-pill {
      opacity: 0;
      transform: translate3d(0, 6px, 0) scale(0.97);
    }
  }
  .voice-phase {
    display: inline-flex;
    align-items: center;
    gap: inherit;
    flex: 1 1 auto;
    min-width: 0;
    justify-content: inherit;
    opacity: 1;
    filter: blur(0);
    transition: opacity 150ms var(--ease-out), filter 150ms var(--ease-out);
  }
  @starting-style {
    .voice-phase {
      opacity: 0;
      filter: blur(2px);
    }
  }
  :global([data-theme="dark"]) .voice-pill:not(.narrow-pill) {
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.55), 0 2px 10px rgba(0, 0, 0, 0.35);
  }
  .voice-pill.compact-pad {
    padding-right: 14px;
  }
  .voice-pill.narrow-pill {
    width: 100%;
    max-width: 358px;
    height: 56px;
    padding: 0 10px 0 16px;
    gap: 9px;
    border-color: var(--accent-soft);
    background: var(--np-bg-frost);
    box-shadow: var(--np-pill-shadow);
  }
  .voice-pill.narrow-pill.compact-pad {
    justify-content: center;
    padding-right: 16px;
  }

  .rec-dot {
    width: 9px;
    height: 9px;
    border-radius: 9999px;
    background: var(--danger);
    box-shadow: 0 0 0 3px var(--danger-soft);
    flex-shrink: 0;
    animation: recPulse 1.35s var(--ease-in-out) infinite;
  }
  .narrow-pill .rec-dot {
    width: 10px;
    height: 10px;
  }

  @keyframes recPulse {
    0%,
    100% {
      transform: scale(1);
      opacity: 1;
    }
    50% {
      transform: scale(1.18);
      opacity: 0.72;
    }
  }
  @keyframes recFade {
    0%,
    100% {
      opacity: 1;
    }
    50% {
      opacity: 0.45;
    }
  }

  .wave-bars {
    display: inline-flex;
    align-items: center;
    gap: 3.5px;
    height: 22px;
    flex-shrink: 0;
  }
  .wave-bars.narrow-bars {
    gap: 3px;
    height: 20px;
  }
  .wave-bar {
    width: 3.5px;
    height: 22px;
    border-radius: 9999px;
    background: var(--accent);
    transform-origin: center;
    transition: transform 60ms linear, opacity 120ms var(--ease-out);
  }
  .narrow-bars .wave-bar {
    width: 3px;
    height: 20px;
  }

  .narrow-timer {
    flex: 1;
    min-width: 0;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--fg);
    white-space: nowrap;
  }

  .pill-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .narrow-cancel-btn {
    padding: 6px 10px;
    border-radius: 9999px;
    font-size: 12px;
    font-weight: 500;
    color: var(--fg-dim);
    white-space: nowrap;
    touch-action: manipulation;
    transition: transform 140ms var(--ease-out), background 140ms var(--ease-out), color 140ms var(--ease-out);
  }
  .narrow-cancel-btn:active {
    transform: scale(0.97);
    background: var(--bg-hover);
    color: var(--fg);
  }
  .narrow-stop-btn {
    padding: 6px 13px;
    border-radius: 9999px;
    font-size: 12px;
    font-weight: 600;
    background: var(--accent);
    color: var(--accent-fg);
    white-space: nowrap;
    touch-action: manipulation;
    transition: transform 140ms var(--ease-out);
  }
  .narrow-stop-btn:active {
    transform: scale(0.97);
  }

  .pill-btn-cancel {
    width: 28px;
    height: 28px;
    border-radius: 9999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform 140ms var(--ease-out), background 120ms var(--ease-out), color 120ms var(--ease-out);
  }
  .pill-btn-cancel:hover {
    color: var(--fg);
  }
  .pill-btn-cancel:active {
    transform: scale(0.95);
  }

  .pill-btn-stop {
    width: 28px;
    height: 28px;
    border-radius: 9999px;
    background: var(--accent);
    color: var(--accent-fg);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform 140ms var(--ease-out), background 120ms var(--ease-out);
  }
  .pill-btn-stop:hover {
    background: var(--accent-strong);
  }
  .pill-btn-stop:active {
    transform: scale(0.95);
  }

  .vault-lock-chip {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    padding: 2px 7px;
    border-radius: 9999px;
    background: rgba(21, 128, 61, 0.12);
    color: var(--ok);
    font-size: 11px;
    font-weight: 600;
    flex-shrink: 0;
    white-space: nowrap;
  }
  .vault-lock-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 9999px;
    background: rgba(21, 128, 61, 0.12);
    color: var(--ok);
    flex-shrink: 0;
  }
  :global([data-theme="dark"]) .vault-lock-chip,
  :global([data-theme="dark"]) .vault-lock-icon {
    background: rgba(74, 222, 128, 0.16);
  }

  .spin-ring {
    width: 15px;
    height: 15px;
    border-radius: 9999px;
    border: 2px solid var(--accent-soft);
    border-top-color: var(--accent);
    animation: spin 0.75s linear infinite;
    flex-shrink: 0;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .voice-pill {
      transition: opacity 140ms var(--ease-out);
    }
    .voice-phase {
      transition: opacity 140ms var(--ease-out);
    }
    @starting-style {
      .voice-pill {
        opacity: 0;
        transform: translate3d(0, 0, 0) scale(1);
      }
      .voice-phase {
        opacity: 0;
        filter: none;
      }
    }
    .rec-dot {
      animation: recFade 1.8s ease-in-out infinite;
    }
    .wave-bar {
      transition: opacity 120ms var(--ease-out);
    }
    .spin-ring {
      animation-duration: 1.4s;
    }
  }
</style>
