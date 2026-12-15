export type ThemePref = "system" | "light" | "dark";
export type FontPref = "sans" | "serif" | "mono";
export type LangPref = "system" | "ru" | "en";

export type PrefsState = {
  theme: ThemePref;
  font: FontPref;
  lang: LangPref;
};

const STORAGE_KEY = "notes-p2p-prefs";

function loadStored(): PrefsState {
  const defaults: PrefsState = { theme: "system", font: "sans", lang: "system" };
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return defaults;
    const parsed = JSON.parse(raw) as Partial<PrefsState>;
    return {
      theme: parsed.theme === "light" || parsed.theme === "dark" || parsed.theme === "system" ? parsed.theme : "system",
      font: parsed.font === "sans" || parsed.font === "serif" || parsed.font === "mono" ? parsed.font : "sans",
      lang: parsed.lang === "ru" || parsed.lang === "en" || parsed.lang === "system" ? parsed.lang : "system",
    };
  } catch {
    return defaults;
  }
}

function saveStored(p: PrefsState) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify({ theme: p.theme, font: p.font, lang: p.lang }));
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
  root.dataset.theme = resolvedTheme();
  root.dataset.editorFont = prefs.font;
  root.lang = resolvedLang();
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
