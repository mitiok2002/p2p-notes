<script lang="ts">
  import { onMount } from "svelte";
  import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { AlertCircle, Check, Lock, Square, X } from "@lucide/svelte";
  import { t } from "../lib/i18n";
  import { initPrefs } from "../lib/prefs";

  type VoiceHudStatePayload = {
    status: "idle" | "recording" | "transcribing" | "done" | "error";
    elapsedMs?: number;
    vault?: boolean;
    mode?: "hold" | "tap";
    message?: string;
  };

  const BAR_COUNT = 11;
  const DEFAULT_LEVELS = Array<number>(BAR_COUNT).fill(0);

  let status = $state<VoiceHudStatePayload["status"]>("idle");
  let vault = $state(false);
  let elapsedMs = $state(0);
  let message = $state("");
  let levels = $state<number[]>([...DEFAULT_LEVELS]);

  function normalizeVoiceLevel(raw: number): number {
    if (!Number.isFinite(raw) || raw <= 0.006) return 0;
    const scaled = (raw - 0.006) / 0.16;
    return Math.max(0, Math.min(1, Math.pow(scaled, 0.65)));
  }

  function formatDuration(ms: number): string {
    const totalSec = Math.max(0, Math.floor(ms / 1000));
    const m = String(Math.floor(totalSec / 60)).padStart(2, "0");
    const s = String(totalSec % 60).padStart(2, "0");
    return `${m}:${s}`;
  }

  function sendAction(action: "stop" | "cancel") {
    void emitTo("main", "voice-hud-action", { action }).catch(() => {});
  }

  onMount(() => {
    initPrefs();

    const html = document.documentElement;
    const body = document.body;
    const appEl = document.getElementById("app");
    const prevHtmlBg = html.style.background;
    const prevBodyBg = body.style.background;
    const prevAppBg = appEl?.style.background ?? "";
    html.style.background = "transparent";
    body.style.background = "transparent";
    if (appEl) appEl.style.background = "transparent";

    let cleaned = false;
    const unlisteners: UnlistenFn[] = [];

    const setup = async () => {
      try {
        const unState = await listen<VoiceHudStatePayload>("voice-hud-state", (e) => {
          const p = e.payload;
          if (!p || !p.status) return;
          const prevStatus = status;
          status = p.status;
          if (typeof p.vault === "boolean") vault = p.vault;
          if (typeof p.elapsedMs === "number") elapsedMs = p.elapsedMs;
          if (typeof p.message === "string") message = p.message;
          else if (p.status !== "done" && p.status !== "error") message = "";
          if (p.status === "idle") {
            levels = [...DEFAULT_LEVELS];
            elapsedMs = 0;
          } else if (p.status === "recording" && prevStatus !== "recording") {
            levels = [...DEFAULT_LEVELS];
          }
        });
        if (cleaned) unState();
        else unlisteners.push(unState);

        const unLevel = await listen<{ level: number }>("voice-level", (e) => {
          if (status !== "recording") return;
          const val = normalizeVoiceLevel(e.payload?.level ?? 0);
          levels = [val, ...levels.slice(0, BAR_COUNT - 1)];
        });
        if (cleaned) unLevel();
        else unlisteners.push(unLevel);

        void emitTo("main", "voice-hud-ready", {}).catch(() => {});
      } catch {
        // plain-browser preview without Tauri internals
      }
    };
    void setup();

    return () => {
      cleaned = true;
      for (const un of unlisteners) un();
      html.style.background = prevHtmlBg;
      body.style.background = prevBodyBg;
      if (appEl) appEl.style.background = prevAppBg;
    };
  });

  const barCount = $derived(vault ? 9 : 11);
  const bars = $derived(levels.slice(0, barCount));
  const elapsedLabel = $derived(formatDuration(elapsedMs));
</script>

<div class="hud-root">
  {#if status !== "idle"}
    <div
      class="voice-pill"
      class:compact-pad={status !== "recording"}
      role={status === "error" ? "alert" : "status"}
      aria-live={status === "error" ? "assertive" : "polite"}
      aria-label={status === "recording"
        ? t("voice.recording")
        : status === "transcribing"
          ? t("voice.transcribing")
          : undefined}
    >
      {#key status}
        <div class="voice-phase">
          {#if status === "recording"}
            {#if vault}
              <span class="vault-lock-chip">
                <Lock size={11} />
                <span>{t("voice.vaultOfflineShort")}</span>
              </span>
            {/if}

            <span class="rec-dot" aria-hidden="true"></span>

            <div class="wave-bars" aria-hidden="true">
              {#each bars as lvl, idx (idx)}
                {@const scaleY = lvl < 0.08 ? 0.18 : Number((0.18 + lvl * 0.82).toFixed(3))}
                <span
                  class="wave-bar"
                  style="transform: scaleY({scaleY}); opacity: {lvl < 0.08 ? 0.55 : Math.min(1, 0.72 + lvl * 0.28).toFixed(3)}"
                ></span>
              {/each}
            </div>

            <span class="elapsed tabular-nums">{elapsedLabel}</span>

            <div class="pill-actions">
              <button
                type="button"
                class="pill-btn-cancel"
                aria-label={t("voice.cancel")}
                title={t("voice.cancel")}
                onclick={() => sendAction("cancel")}
              >
                <X size={13} />
              </button>
              <button
                type="button"
                class="pill-btn-stop"
                aria-label={t("voice.stop")}
                title={t("voice.stop")}
                onclick={() => sendAction("stop")}
              >
                <Square size={10} fill="currentColor" />
              </button>
            </div>
          {:else if status === "transcribing"}
            {#if vault}
              <span class="vault-lock-chip">
                <Lock size={11} />
                <span>{t("voice.vaultOfflineShort")}</span>
              </span>
            {/if}
            <span class="spin-ring" aria-hidden="true"></span>
            <span class="pill-label">{t("voice.transcribing")}</span>
          {:else if status === "done"}
            <span class="status-icon ok" aria-hidden="true">
              <Check size={13} strokeWidth={2.5} />
            </span>
            <span class="pill-label">{message || t("voice.hudSaved")}</span>
          {:else if status === "error"}
            <span class="status-icon err" aria-hidden="true">
              <AlertCircle size={13} strokeWidth={2.2} />
            </span>
            <span class="pill-label">{message || t("voice.noSpeechDetected")}</span>
          {/if}
        </div>
      {/key}
    </div>
  {/if}
</div>

<style>
  .hud-root {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    padding: 8px;
    box-sizing: border-box;
    overflow: hidden;
  }

  .voice-pill {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    height: 44px;
    padding: 0 8px 0 14px;
    border-radius: 9999px;
    background: var(--bg-elevated);
    border: 1px solid var(--border);
    box-shadow: 0 12px 32px rgba(15, 32, 32, 0.16), 0 2px 8px rgba(15, 32, 32, 0.08);
    color: var(--fg);
    user-select: none;
    -webkit-user-select: none;
    max-width: calc(100vw - 16px);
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
  :global([data-theme="dark"]) .voice-pill {
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.58), 0 2px 10px rgba(0, 0, 0, 0.35);
  }
  .voice-pill.compact-pad {
    padding-right: 14px;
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
  .wave-bar {
    width: 3.5px;
    height: 22px;
    border-radius: 9999px;
    background: var(--accent);
    transform-origin: center;
    transition: transform 60ms linear, opacity 120ms var(--ease-out);
  }

  .elapsed {
    font-size: 12px;
    font-weight: 600;
    color: var(--fg-dim);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .pill-actions {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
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

  .pill-label {
    font-size: 12.5px;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 240px;
  }

  .status-icon {
    width: 20px;
    height: 20px;
    border-radius: 9999px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .status-icon.ok {
    background: rgba(21, 128, 61, 0.14);
    color: var(--ok);
  }
  :global([data-theme="dark"]) .status-icon.ok {
    background: rgba(74, 222, 128, 0.18);
  }
  .status-icon.err {
    background: var(--danger-soft);
    color: var(--danger);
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
  :global([data-theme="dark"]) .vault-lock-chip {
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
