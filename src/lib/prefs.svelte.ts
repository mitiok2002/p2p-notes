export type ThemePref = "system" | "light" | "dark";
export type FontPref = "sans" | "serif" | "mono";
export type LangPref = "system" | "ru" | "en";
export type VoiceModePref = "hold" | "tap";

export type PrefsState = {
  theme: ThemePref;
  font: FontPref;
  lang: LangPref;
  voiceMode: VoiceModePref;
  voiceHotkey: string;
  voiceHotkeyGlobal: boolean;
  voiceAutoStop: boolean;
  voiceSaveAudio: boolean;
  moveCompletedTasks: boolean;
  hideCompletedByDefault: boolean;
  suggestTrashCompletedList: boolean;
};

const STORAGE_KEY = "notes-p2p-prefs";

function loadStored(): PrefsState {
  const defaults: PrefsState = {
    theme: "system",
    font: "sans",
    lang: "system",
    voiceMode: "hold",
    voiceHotkey: "Alt+Space",
    voiceHotkeyGlobal: false,
    voiceAutoStop: true,
    voiceSaveAudio: false,
    moveCompletedTasks: true,
    hideCompletedByDefault: false,
    suggestTrashCompletedList: true,
  };
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return defaults;
    const parsed = JSON.parse(raw) as Partial<PrefsState>;
    return {
      theme: parsed.theme === "light" || parsed.theme === "dark" || parsed.theme === "system" ? parsed.theme : "system",
      font: parsed.font === "sans" || parsed.font === "serif" || parsed.font === "mono" ? parsed.font : "sans",
      lang: parsed.lang === "ru" || parsed.lang === "en" || parsed.lang === "system" ? parsed.lang : "system",
      voiceMode: parsed.voiceMode === "hold" || parsed.voiceMode === "tap" ? parsed.voiceMode : "hold",
      voiceHotkey: typeof parsed.voiceHotkey === "string" && parsed.voiceHotkey.trim() ? parsed.voiceHotkey : "Alt+Space",
      voiceHotkeyGlobal: typeof parsed.voiceHotkeyGlobal === "boolean" ? parsed.voiceHotkeyGlobal : false,
      voiceAutoStop: typeof parsed.voiceAutoStop === "boolean" ? parsed.voiceAutoStop : true,
      voiceSaveAudio: typeof parsed.voiceSaveAudio === "boolean" ? parsed.voiceSaveAudio : false,
      moveCompletedTasks: typeof parsed.moveCompletedTasks === "boolean" ? parsed.moveCompletedTasks : true,
      hideCompletedByDefault: typeof parsed.hideCompletedByDefault === "boolean" ? parsed.hideCompletedByDefault : false,
      suggestTrashCompletedList:
        typeof parsed.suggestTrashCompletedList === "boolean" ? parsed.suggestTrashCompletedList : true,
    };
  } catch {
    return defaults;
  }
}

function saveStored(p: PrefsState) {
  try {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        theme: p.theme,
        font: p.font,
        lang: p.lang,
        voiceMode: p.voiceMode,
        voiceHotkey: p.voiceHotkey,
        voiceHotkeyGlobal: p.voiceHotkeyGlobal,
        voiceAutoStop: p.voiceAutoStop,
        voiceSaveAudio: p.voiceSaveAudio,
        moveCompletedTasks: p.moveCompletedTasks,
        hideCompletedByDefault: p.hideCompletedByDefault,
        suggestTrashCompletedList: p.suggestTrashCompletedList,
      }),
    );
  } catch {
    // ignore storage quota / private mode errors
  }
}

export const prefs = $state<PrefsState>(loadStored());

let systemDark = $state(
  typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)").matches : false,
);

export function resolvedTheme(): "light" | "dark" {
  return prefs.theme === "system" ? (systemDark ? "dark" : "light") : prefs.theme;
}

export function resolvedLang(): "ru" | "en" {
  if (prefs.lang !== "system") return prefs.lang;
  if (typeof navigator !== "undefined") {
    return (navigator.language || "en").toLowerCase().startsWith("ru") ? "ru" : "en";
  }
  return "en";
}

export function applyPrefs() {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const resolved = resolvedTheme();
  root.dataset.theme = resolved;
  root.dataset.editorFont = prefs.font;
  root.lang = resolvedLang();
  const resolvedLight = resolved === "light";
  (window as { NotesNative?: { setLightSystemBars?: (light: boolean) => void } })
    .NotesNative?.setLightSystemBars?.(resolvedLight);
  window.dispatchEvent(new CustomEvent("notes-prefs-changed"));
}

export function setTheme(theme: ThemePref) {
  prefs.theme = theme;
  saveStored(prefs);
  applyPrefs();
}

export function setFont(font: FontPref) {
  prefs.font = font;
  saveStored(prefs);
  applyPrefs();
}

export function setLang(lang: LangPref) {
  prefs.lang = lang;
  saveStored(prefs);
  applyPrefs();
}

export function setVoiceMode(mode: VoiceModePref) {
  prefs.voiceMode = mode;
  saveStored(prefs);
}

export function setVoiceHotkey(hotkey: string) {
  prefs.voiceHotkey = hotkey.trim() || "Alt+Space";
  saveStored(prefs);
}

export function setVoiceHotkeyGlobal(on: boolean) {
  prefs.voiceHotkeyGlobal = on;
  saveStored(prefs);
}

export function setVoiceAutoStop(on: boolean) {
  prefs.voiceAutoStop = on;
  saveStored(prefs);
}

export function setVoiceSaveAudio(on: boolean) {
  prefs.voiceSaveAudio = on;
  saveStored(prefs);
}

export function setMoveCompletedTasks(on: boolean) {
  prefs.moveCompletedTasks = on;
  saveStored(prefs);
}

export function setHideCompletedByDefault(on: boolean) {
  prefs.hideCompletedByDefault = on;
  saveStored(prefs);
}

export function setSuggestTrashCompletedList(on: boolean) {
  prefs.suggestTrashCompletedList = on;
  saveStored(prefs);
}

let initialized = false;
export function initPrefs() {
  if (initialized || typeof window === "undefined") {
    applyPrefs();
    return;
  }
  initialized = true;
  applyPrefs();
  if (window.matchMedia) {
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (e: MediaQueryListEvent) => {
      systemDark = e.matches;
      applyPrefs();
    };
    mq.addEventListener("change", onChange);
  }
}
