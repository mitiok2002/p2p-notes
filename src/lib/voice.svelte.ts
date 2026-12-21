import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  api,
  errorText,
  onVoiceAutoStop,
  onVoiceDownloadProgress,
  onVoiceLevel,
  type VoiceDownloadProgress,
  type VoiceModelInfo,
  type VoiceResult,
  type VoiceRuleResult,
  type VoiceRulesConfig,
  type VoiceStartResult,
} from "./api";
import { toast } from "./editor";
import { t, todayIso } from "./i18n";
import { prefs } from "./prefs";

export type VoiceStatus = "idle" | "recording" | "transcribing";
export type VoiceTarget = "list" | "editor";
export type VoiceStartOrigin = "pointer" | "hotkey" | "dialog";

export type VoiceState = {
  status: VoiceStatus;
  target: VoiceTarget | null;
  vault: boolean;
  elapsedMs: number;
  levels: number[];
  models: VoiceModelInfo[];
  downloadProgress: Record<string, VoiceDownloadProgress>;
  downloadErrors: Record<string, string>;
  downloadSpeedBps: Record<string, number>;
  modelDialogOpen: boolean;
  modelDialogMode: "first-run" | "vault";
  capturingHotkey: boolean;
  startedFrom: VoiceStartOrigin | null;
  rulesConfig: VoiceRulesConfig | null;
};

const BAR_COUNT = 11;
const DEFAULT_LEVELS = Array<number>(BAR_COUNT).fill(0);

function normalizeVoiceLevel(raw: number): number {
  if (!Number.isFinite(raw) || raw <= 0.006) return 0;
  const scaled = (raw - 0.006) / 0.16;
  return Math.max(0, Math.min(1, Math.pow(scaled, 0.65)));
}

export const voiceState = $state<VoiceState>({
  status: "idle",
  target: null,
  vault: false,
  elapsedMs: 0,
  levels: [...DEFAULT_LEVELS],
  models: [],
  downloadProgress: {},
  downloadErrors: {},
  downloadSpeedBps: {},
  modelDialogOpen: false,
  modelDialogMode: "first-run",
  capturingHotkey: false,
  startedFrom: null,
  rulesConfig: null,
});

export type VoiceCompleteHandler = (res: VoiceResult) => void | Promise<void>;

let elapsedTimer: ReturnType<typeof setInterval> | null = null;
let recordStartedAt = 0;
let activeComplete: VoiceCompleteHandler | null = null;
let pendingAfterDownload: (() => void) | null = null;
let startEpoch = 0;
let isStarting = false;
let checkingModel = false;
let holdAbortedBeforeReady = false;
const speedSamples: Record<string, { t: number; bytes: number }[]> = {};

function stopElapsedTimer() {
  if (elapsedTimer !== null) {
    clearInterval(elapsedTimer);
    elapsedTimer = null;
  }
}

function resetVoiceSession() {
  stopElapsedTimer();
  voiceState.status = "idle";
  voiceState.target = null;
  voiceState.elapsedMs = 0;
  voiceState.levels = [...DEFAULT_LEVELS];
  voiceState.startedFrom = null;
  activeComplete = null;
}

export function activeVoiceModel(): VoiceModelInfo | null {
  return voiceState.models.find((m) => m.installed && m.active) ?? voiceState.models.find((m) => m.installed) ?? null;
}

export function activeVoiceModelShortName(): string {
  const m = activeVoiceModel();
  if (!m) return "GigaAM v3";
  if (m.id.startsWith("gigaam")) return "GigaAM v3";
  if (m.id.startsWith("parakeet")) return "Parakeet v3";
  return m.name;
}

export function hasInstalledVoiceModel(): boolean {
  return voiceState.models.some((m) => m.installed);
}

export async function refreshVoiceModels(): Promise<VoiceModelInfo[]> {
  try {
    const list = await api.voiceModels();
    voiceState.models = list;
    return list;
  } catch {
    return voiceState.models;
  }
}

export async function refreshVoiceRules(): Promise<VoiceRulesConfig | null> {
  try {
    const cfg = await api.voiceGetRules();
    voiceState.rulesConfig = cfg;
    return cfg;
  } catch {
    return voiceState.rulesConfig;
  }
}

export async function saveVoiceRules(config: VoiceRulesConfig): Promise<VoiceRulesConfig | null> {
  try {
    const saved = await api.voiceSaveRules(config);
    voiceState.rulesConfig = saved;
    return saved;
  } catch (e) {
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
    return null;
  }
}

export async function resetVoiceRules(): Promise<VoiceRulesConfig | null> {
  try {
    const cfg = await api.voiceResetRules();
    voiceState.rulesConfig = cfg;
    return cfg;
  } catch (e) {
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
    return null;
  }
}

export async function testVoiceRules(text: string): Promise<VoiceRuleResult | null> {
  try {
    return await api.voiceTestRules(text, todayIso());
  } catch (e) {
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
    return null;
  }
}

export function openVoiceModelDialog(mode: "first-run" | "vault" = "first-run") {
  voiceState.modelDialogMode = mode;
  voiceState.modelDialogOpen = true;
}

export function closeVoiceModelDialog() {
  voiceState.modelDialogOpen = false;
  pendingAfterDownload = null;
}

export function runPendingAfterDownload() {
  const fn = pendingAfterDownload;
  pendingAfterDownload = null;
  voiceState.modelDialogOpen = false;
  if (fn) fn();
}

export function clearDownloadError(id: string) {
  if (!(id in voiceState.downloadErrors)) return;
  const next = { ...voiceState.downloadErrors };
  delete next[id];
  voiceState.downloadErrors = next;
}

export function clearDownloadSpeed(id: string) {
  delete speedSamples[id];
  if (!(id in voiceState.downloadSpeedBps)) return;
  const next = { ...voiceState.downloadSpeedBps };
  delete next[id];
  voiceState.downloadSpeedBps = next;
}

function recordDownloadSpeed(id: string, bytes: number) {
  if (!Number.isFinite(bytes) || bytes <= 0) return;
  const now = Date.now();
  const samples = speedSamples[id] ?? (speedSamples[id] = []);
  samples.push({ t: now, bytes });
  const cutoff = now - 2800;
  while (samples.length > 2 && samples[0].t < cutoff) {
    samples.shift();
  }
  const first = samples[0];
  const last = samples[samples.length - 1];
  if (first && last && last.t - first.t >= 400 && last.bytes >= first.bytes) {
    const bps = Math.round(((last.bytes - first.bytes) * 1000) / (last.t - first.t));
    voiceState.downloadSpeedBps = { ...voiceState.downloadSpeedBps, [id]: bps };
  }
}

export async function downloadVoiceModel(id: string) {
  clearDownloadError(id);
  clearDownloadSpeed(id);
  try {
    voiceState.downloadProgress = {
      ...voiceState.downloadProgress,
      [id]: {
        id,
        downloaded_bytes: 0,
        total_bytes: voiceState.models.find((m) => m.id === id)?.size_bytes ?? null,
        phase: "downloading",
        error: null,
      },
    };
    voiceState.models = voiceState.models.map((m) => (m.id === id ? { ...m, downloading: true } : m));
    await api.voiceDownloadModel(id);
  } catch (e) {
    voiceState.downloadErrors = { ...voiceState.downloadErrors, [id]: errorText(e) };
    clearDownloadProgress(id);
    clearDownloadSpeed(id);
    voiceState.models = voiceState.models.map((m) => (m.id === id ? { ...m, downloading: false } : m));
    if (!document.querySelector("dialog[open]")) {
      window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
    }
  }
}

function clearDownloadProgress(id: string) {
  if (!(id in voiceState.downloadProgress)) return;
  const next = { ...voiceState.downloadProgress };
  delete next[id];
  voiceState.downloadProgress = next;
}

export async function cancelVoiceDownload(id: string) {
  clearDownloadError(id);
  clearDownloadSpeed(id);
  try {
    await api.voiceCancelDownload(id);
  } catch (e) {
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
  } finally {
    clearDownloadProgress(id);
    await refreshVoiceModels();
  }
}

export async function deleteVoiceModel(id: string) {
  clearDownloadError(id);
  clearDownloadSpeed(id);
  try {
    await api.voiceDeleteModel(id);
    clearDownloadProgress(id);
    await refreshVoiceModels();
  } catch (e) {
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
  }
}

export async function selectVoiceModel(id: string) {
  try {
    await api.voiceSelectModel(id);
    await refreshVoiceModels();
  } catch (e) {
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
  }
}

export async function ensureModelOrPrompt(vault: boolean, onReady?: () => void): Promise<boolean> {
  const list = await refreshVoiceModels();
  if (list.some((m) => m.installed)) return true;
  pendingAfterDownload = onReady ?? null;
  openVoiceModelDialog(vault ? "vault" : "first-run");
  return false;
}

export async function startRecording(
  target: VoiceTarget,
  vault: boolean,
  onComplete: VoiceCompleteHandler,
  opts?: { from?: VoiceStartOrigin },
): Promise<boolean> {
  if (voiceState.status !== "idle" || isStarting) return false;
  isStarting = true;
  checkingModel = true;
  holdAbortedBeforeReady = false;
  const epoch = ++startEpoch;

  try {
    const ok = await ensureModelOrPrompt(vault, () => {
      void startRecording(target, vault, onComplete, { from: "dialog" });
    });
    checkingModel = false;
    if (!ok || epoch !== startEpoch || holdAbortedBeforeReady) {
      return false;
    }

    const startRes: VoiceStartResult = await api.voiceStart(vault, prefs.voiceAutoStop);
    const prompted = Boolean(startRes?.permission_prompted);
    if (epoch !== startEpoch || (!prompted && holdAbortedBeforeReady)) {
      await api.voiceCancel().catch(() => {});
      resetVoiceSession();
      return false;
    }

    activeComplete = onComplete;
    recordStartedAt = Date.now();
    voiceState.status = "recording";
    voiceState.target = target;
    voiceState.vault = vault;
    voiceState.elapsedMs = 0;
    voiceState.levels = [...DEFAULT_LEVELS];
    voiceState.startedFrom = prompted ? "dialog" : (opts?.from ?? "pointer");

    stopElapsedTimer();
    elapsedTimer = setInterval(() => {
      if (voiceState.status === "recording") {
        voiceState.elapsedMs = Date.now() - recordStartedAt;
      }
    }, 100);

    return true;
  } catch (e) {
    checkingModel = false;
    const msg = errorText(e);
    resetVoiceSession();
    if (msg.includes("NO_LOCAL_MODEL")) {
      await refreshVoiceModels();
      pendingAfterDownload = () => {
        void startRecording(target, vault, onComplete, { from: "dialog" });
      };
      openVoiceModelDialog(vault ? "vault" : "first-run");
    } else {
      window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
    }
    return false;
  } finally {
    checkingModel = false;
    isStarting = false;
  }
}

export async function stopRecording(): Promise<void> {
  if (voiceState.status !== "recording") return;
  const handler = activeComplete;
  const isVault = voiceState.vault;
  const elapsed = Date.now() - recordStartedAt;

  stopElapsedTimer();
  voiceState.status = "transcribing";

  try {
    const res = await api.voiceStop(prefs.voiceSaveAudio, isVault, todayIso());
    resetVoiceSession();
    if (res.text.trim() || res.attachment) {
      if (handler) await handler(res);
    } else if (elapsed < 350) {
      toast(t("voice.holdTooShort"));
    } else {
      toast(t("voice.noSpeechDetected"));
    }
  } catch (e) {
    resetVoiceSession();
    window.dispatchEvent(new CustomEvent("notes-error", { detail: e }));
  }
}

export async function cancelRecording(): Promise<void> {
  if (isStarting) {
    holdAbortedBeforeReady = true;
    startEpoch++;
  }
  if (voiceState.status === "idle") return;
  resetVoiceSession();
  try {
    await api.voiceCancel();
  } catch {
    // ignore cancel errors
  }
}

export function createHoldTapHandlers(
  getTarget: () => VoiceTarget,
  getVault: () => boolean,
  onComplete: VoiceCompleteHandler,
) {
  let holdDownAt = 0;
  let holding = false;

  const onpointerdown = (e: PointerEvent) => {
    if (prefs.voiceMode !== "hold") return;
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.preventDefault();
    if (voiceState.status !== "idle" || isStarting) return;

    holding = true;
    holdDownAt = Date.now();
    try {
      (e.currentTarget as HTMLElement | null)?.setPointerCapture?.(e.pointerId);
    } catch {
      // ignore pointer capture failures
    }
    void startRecording(getTarget(), getVault(), onComplete, { from: "pointer" }).then((started) => {
      if (!started) holding = false;
    });
  };

  const releaseHold = (kind: "pointerup" | "pointercancel") => {
    if (!holding) return;
    holding = false;
    const heldMs = Date.now() - holdDownAt;
    if (checkingModel) return;
    if (isStarting) {
      if (kind === "pointercancel") return;
      holdAbortedBeforeReady = true;
      if (heldMs < 250) toast(t("voice.holdTooShort"));
      return;
    }
    if (voiceState.status !== "recording") return;
    if (voiceState.startedFrom === "dialog") return;
    if (kind === "pointercancel") {
      if (Date.now() - recordStartedAt >= 350) {
        void stopRecording();
      } else {
        void cancelRecording();
      }
      return;
    }
    if (heldMs < 250) {
      void cancelRecording();
      toast(t("voice.holdTooShort"));
    } else {
      void stopRecording();
    }
  };

  const onpointerup = () => {
    if (prefs.voiceMode === "hold") releaseHold("pointerup");
  };

  const onpointercancel = () => {
    if (prefs.voiceMode === "hold") releaseHold("pointercancel");
  };

  const oncontextmenu = (e: Event) => {
    e.preventDefault();
  };

  const onclick = (e: MouseEvent) => {
    // In hold mode, ignore normal pointer clicks (handled by pointerdown/up),
    // but allow keyboard activation (detail === 0) using toggle semantics.
    if (prefs.voiceMode === "hold" && e.detail > 0) return;
    if (voiceState.status === "idle") {
      void startRecording(getTarget(), getVault(), onComplete, {
        from: prefs.voiceMode === "hold" ? "dialog" : "pointer",
      });
    } else if (voiceState.status === "recording") {
      void stopRecording();
    }
  };

  return {
    onpointerdown,
    onpointerup,
    onpointercancel,
    oncontextmenu,
    onclick,
  };
}

export function initVoice(): () => void {
  let cleaned = false;
  const unlisteners: UnlistenFn[] = [];

  void refreshVoiceModels();
  void refreshVoiceRules();

  onVoiceLevel((level) => {
    if (cleaned || voiceState.status !== "recording") return;
    const val = normalizeVoiceLevel(level);
    voiceState.levels = [val, ...voiceState.levels.slice(0, BAR_COUNT - 1)];
  })
    .then((fn) => {
      if (cleaned) fn();
      else unlisteners.push(fn);
    })
    .catch(() => {});

  onVoiceAutoStop(() => {
    if (cleaned || voiceState.status !== "recording") return;
    void stopRecording();
  })
    .then((fn) => {
      if (cleaned) fn();
      else unlisteners.push(fn);
    })
    .catch(() => {});

  onVoiceDownloadProgress((p) => {
    if (cleaned) return;
    voiceState.downloadProgress = { ...voiceState.downloadProgress, [p.id]: p };
    if (p.phase === "downloading") {
      if (p.downloaded_bytes > 0) recordDownloadSpeed(p.id, p.downloaded_bytes);
    } else if (p.phase === "done") {
      clearDownloadError(p.id);
      clearDownloadSpeed(p.id);
      void refreshVoiceModels().then(() => {
        clearDownloadProgress(p.id);
        if (voiceState.modelDialogOpen && pendingAfterDownload) {
          runPendingAfterDownload();
        }
      });
    } else if (p.phase === "error") {
      if (p.error) {
        voiceState.downloadErrors = { ...voiceState.downloadErrors, [p.id]: p.error };
      } else if (!(p.id in voiceState.downloadErrors)) {
        voiceState.downloadErrors = { ...voiceState.downloadErrors, [p.id]: t("voice.downloadFailed") };
      }
      clearDownloadSpeed(p.id);
      clearDownloadProgress(p.id);
      void refreshVoiceModels();
    }
  })
    .then((fn) => {
      if (cleaned) fn();
      else unlisteners.push(fn);
    })
    .catch(() => {});

  return () => {
    cleaned = true;
    stopElapsedTimer();
    for (const fn of unlisteners) fn();
  };
}

// ------------------------------------------------------------------------------ Formatting & Hotkeys

export function formatVoiceDuration(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const m = String(Math.floor(totalSec / 60)).padStart(2, "0");
  const s = String(totalSec % 60).padStart(2, "0");
  return `${m}:${s}`;
}

export function formatAudioClock(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return "0:00";
  const whole = Math.floor(sec);
  const m = Math.floor(whole / 60);
  const s = String(whole % 60).padStart(2, "0");
  return `${m}:${s}`;
}

export function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  return /mac/i.test(navigator.platform || navigator.userAgent);
}

export function formatHotkeyDisplay(hotkey: string): string {
  const mac = isMacPlatform();
  const parts = hotkey
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  return parts
    .map((p) => {
      const low = p.toLowerCase();
      if (low === "meta" || low === "cmd" || low === "super") return mac ? "⌘" : "Win";
      if (low === "alt" || low === "option") return mac ? "⌥" : "Alt";
      if (low === "ctrl" || low === "control") return mac ? "⌃" : "Ctrl";
      if (low === "shift") return mac ? "⇧" : "Shift";
      if (low === "space") return "Space";
      return p.length === 1 ? p.toUpperCase() : p;
    })
    .join(mac ? " " : "+");
}

function normalizeMainKeyFromEvent(e: KeyboardEvent): string | null {
  if (["Shift", "Control", "Alt", "Meta"].includes(e.key)) return null;
  if (e.code === "Space") return "Space";
  if (e.code.startsWith("Key") && e.code.length === 4) return e.code.slice(3).toUpperCase();
  if (e.code.startsWith("Digit") && e.code.length === 6) return e.code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(e.code)) return e.code;
  if (e.key === " ") return "Space";
  if (e.key.length === 1) return e.key.toUpperCase();
  return e.key;
}

export function eventToHotkeyString(e: KeyboardEvent): string | null {
  const key = normalizeMainKeyFromEvent(e);
  if (!key) return null;
  const parts: string[] = [];
  if (e.metaKey) parts.push("Meta");
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (parts.length === 0 && !/^F([1-9]|1[0-2])$/.test(key)) {
    // Require at least one modifier for non-function keys so regular typing isn't captured
    return null;
  }
  parts.push(key);
  return parts.join("+");
}

export function matchesHotkey(e: KeyboardEvent, hotkey: string): boolean {
  const parts = hotkey
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length === 0) return false;
  let needMeta = false;
  let needCtrl = false;
  let needAlt = false;
  let needShift = false;
  let mainKey = "";
  for (const p of parts) {
    const low = p.toLowerCase();
    if (low === "meta" || low === "cmd" || low === "super") needMeta = true;
    else if (low === "ctrl" || low === "control") needCtrl = true;
    else if (low === "alt" || low === "option") needAlt = true;
    else if (low === "shift") needShift = true;
    else mainKey = low;
  }
  if (!mainKey) return false;
  if (e.metaKey !== needMeta || e.ctrlKey !== needCtrl || e.altKey !== needAlt || e.shiftKey !== needShift) {
    return false;
  }
  const evKey = normalizeMainKeyFromEvent(e)?.toLowerCase();
  return evKey === mainKey;
}

export function isHotkeyReleased(e: KeyboardEvent, hotkey: string): boolean {
  const parts = hotkey
    .split("+")
    .map((p) => p.trim().toLowerCase())
    .filter(Boolean);
  const mainKey = parts.find((p) => !["meta", "cmd", "super", "ctrl", "control", "alt", "option", "shift"].includes(p));
  const evKey = normalizeMainKeyFromEvent(e)?.toLowerCase();
  if (evKey && mainKey && evKey === mainKey) return true;
  if (parts.includes("alt") || parts.includes("option")) {
    if (e.key === "Alt") return true;
  }
  if (parts.includes("meta") || parts.includes("cmd") || parts.includes("super")) {
    if (e.key === "Meta") return true;
  }
  if (parts.includes("ctrl") || parts.includes("control")) {
    if (e.key === "Control") return true;
  }
  if (parts.includes("shift")) {
    if (e.key === "Shift") return true;
  }
  return false;
}
