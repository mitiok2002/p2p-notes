import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, errorText, onUpdateProgress, type UpdateInfo, type UpdateProgress } from "./api";

export type UpdaterStatus =
  | "idle"
  | "checking"
  | "up-to-date"
  | "available"
  | "downloading"
  | "verifying"
  | "installing"
  | "permission-needed"
  | "error";

export type UpdaterState = {
  status: UpdaterStatus;
  available: UpdateInfo | null;
  progress: UpdateProgress | null;
  error: string | null;
  dismissedBanner: boolean;
  checkedAt: number | null;
};

export const updater = $state<UpdaterState>({
  status: "idle",
  available: null,
  progress: null,
  error: null,
  dismissedBanner: false,
  checkedAt: null,
});

function isBusy(status: UpdaterStatus): boolean {
  return (
    status === "checking" ||
    status === "downloading" ||
    status === "verifying" ||
    status === "installing"
  );
}

export async function checkForUpdate(silent = false) {
  if (isBusy(updater.status)) return;
  if (!silent) {
    updater.status = "checking";
    updater.error = null;
  }
  try {
    const info = await api.checkForUpdate();
    if (info) {
      if (updater.available?.version !== info.version || !silent) {
        updater.dismissedBanner = false;
      }
      updater.available = info;
      updater.status = "available";
      updater.error = null;
      updater.checkedAt = Date.now();
    } else {
      updater.available = null;
      updater.status = silent ? "idle" : "up-to-date";
      updater.error = null;
      updater.checkedAt = Date.now();
    }
  } catch (e) {
    if (silent) {
      updater.status = updater.available ? "available" : "idle";
    } else {
      updater.status = "error";
      updater.error = errorText(e);
    }
  }
}

export async function installUpdate() {
  if (isBusy(updater.status)) return;
  updater.status = "downloading";
  updater.progress = { phase: "downloading", downloadedBytes: 0, totalBytes: null };
  updater.error = null;
  try {
    const res = await api.installUpdate();
    if (res.needsInstallPermission) {
      updater.status = "permission-needed";
      updater.error = res.message ?? null;
    } else if (!res.started) {
      updater.status = "error";
      updater.error = res.message ?? null;
    } else if (/android/i.test(navigator.userAgent)) {
      // Android hands off to the system package installer; reset status so cancelling doesn't leave the UI stuck.
      updater.status = "available";
      updater.progress = null;
    }
  } catch (e) {
    updater.status = "error";
    updater.error = errorText(e);
  }
}

export function dismissUpdateBanner() {
  updater.dismissedBanner = true;
}

export function initUpdater(): () => void {
  let cleaned = false;
  let unlisten: UnlistenFn | null = null;

  onUpdateProgress((p) => {
    if (cleaned) return;
    updater.progress = p;
    if (p.phase === "downloading" || p.phase === "verifying" || p.phase === "installing") {
      updater.status = p.phase;
    }
  })
    .then((fn) => {
      if (cleaned) fn();
      else unlisten = fn;
    })
    .catch(() => {});

  const startupTimer = setTimeout(() => {
    checkForUpdate(true);
  }, 5000);
  const periodicTimer = setInterval(() => {
    checkForUpdate(true);
  }, 6 * 3600 * 1000);

  return () => {
    cleaned = true;
    clearTimeout(startupTimer);
    clearInterval(periodicTimer);
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  };
}
