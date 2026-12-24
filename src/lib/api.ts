import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { formatDate, formatSize } from "./i18n";

export { formatDate, formatSize };

export type PdfMatch = { name: string; excerpt: string };

export type NoteRow = {
  id: string;
  folder_id: string;
  title: string;
  snippet: string;
  created_at: number;
  updated_at: number;
  pinned: boolean;
  deleted_at: number | null;
  has_attachments: boolean;
  has_pdf: boolean;
  tags: string[];
  thumb_hash: string | null;
  thumb_key: string | null;
  thumb_mime: string | null;
  pdf_match: PdfMatch | null;
  source: string;
};

export type Folder = {
  id: string;
  name: string;
  parent_id: string;
  created_at: number;
  color?: string | null;
  icon?: string | null;
};

export type TagCount = { tag: string; count: number };

export type QuickTask = {
  id: string;
  text: string;
  due: string | null;
  done: boolean;
  created_at: number;
  updated_at: number;
};

export type NoteCheckItem = {
  item_idx: number;
  text: string;
  checked: boolean;
  due: string | null;
};

export type NoteChecklist = {
  note_id: string;
  note_title: string;
  folder_id: string;
  updated_at: number;
  items: NoteCheckItem[];
};

export type Device = {
  id: string;
  name: string;
  added_at: number;
  is_self: boolean;
  online: boolean;
};

export type AppInfo = {
  device_id: string;
  device_name: string;
  platform: string;
  data_dir: string;
  version: string;
};

export type UpdateInfo = { version: string; notes: string | null; pubDate: string | null };
export type UpdateProgress = { phase: string; downloadedBytes: number; totalBytes: number | null };
export type InstallUpdateResult = { started: boolean; needsInstallPermission: boolean; message: string | null };

export type AttachmentInfo = {
  hash: string;
  key: string;
  size: number;
  name: string;
  mime: string;
};

export type VoiceModelInfo = {
  id: string;
  name: string;
  description: string;
  languages: string;
  size_bytes: number;
  disk_bytes: number;
  recommended: boolean;
  installed: boolean;
  active: boolean;
  downloading: boolean;
};

export type VoiceDownloadProgress = {
  id: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  phase: "downloading" | "verifying" | "extracting" | "done" | "error";
  error: string | null;
};

export type RuleAction = "checklist" | "tasks" | "note";

export type AppendMode = "always_new" | "append_matching" | "append_last";

export type VoiceRule = {
  id: string;
  name: string;
  enabled: boolean;
  builtin: boolean;
  triggers: string[];
  action: RuleAction;
  append_mode: AppendMode;
  default_title: string | null;
  target_folder: string | null;
  tags: string[];
  keep_raw: boolean;
};

export type VoiceRulesConfig = {
  version: number;
  enabled: boolean;
  clean_fillers: boolean;
  convert_numbers: boolean;
  keep_raw_transcript: boolean;
  rules: VoiceRule[];
};

export type ParsedTaskItem = { text: string; due: string | null };

export type VoiceRuleResult = {
  rule_id: string | null;
  rule_name: string | null;
  action: RuleAction | null;
  append_mode: AppendMode;
  title: string | null;
  paragraphs: string[];
  items: ParsedTaskItem[];
  target_folder: string | null;
  tags: string[];
  raw_text: string;
  cleaned_text: string;
  keep_raw: boolean;
};

export type VoiceResult = {
  text: string;
  duration_ms: number;
  model_id: string;
  attachment: AttachmentInfo | null;
  structured?: VoiceRuleResult | null;
};

export type VoiceStartResult = { permission_prompted: boolean };

export type VaultStatus = { exists: boolean; unlocked: boolean; autolock_secs: number };
export type BioStatus = { available: boolean; enabled: boolean; kind: "touch_id" | "fingerprint" | "" };
export type BgSyncStatus = { supported: boolean; enabled: boolean };
export type PickedFile = { path: string; name: string; origin: string };
export type BackupStats = { docs: number; vault_packets: number; blobs: number; bytes: number };
export type ImportStats = { notes: number; secrets: number; skipped: number };
export type BackupSettings = { dir: string | null; last: number | null; auto_supported: boolean };

export type CoreEvent =
  | { type: "note_updated"; id: string; data: string }
  | { type: "notes_changed" }
  | { type: "tasks_changed" }
  | { type: "devices_changed" }
  | { type: "blob_ready"; hash: string }
  | { type: "vault_note_updated"; id: string; data: string }
  | { type: "vault_changed" }
  | { type: "vault_locked" };

/**
 * True while a system screen (file picker, save dialog) is in front: the app is hidden then,
 * but that must not lock the vault.
 */
export let externalUi = false;
export async function withExternalUi<T>(f: () => Promise<T>): Promise<T> {
  externalUi = true;
  try {
    return await f();
  } finally {
    // the webview reports "visible" a moment after the picker closes
    setTimeout(() => (externalUi = false), 1500);
  }
}

const bytes = (b: ArrayBuffer | number[]) =>
  b instanceof ArrayBuffer ? new Uint8Array(b) : new Uint8Array(b);

// Android's IPC bridge cannot carry raw binary request bodies; send base64 in JSON there.
const RAW_IPC = !/android/i.test(navigator.userAgent);

function bytesToB64(data: Uint8Array): string {
  let s = "";
  for (let i = 0; i < data.length; i += 0x8000) s += String.fromCharCode(...data.subarray(i, i + 0x8000));
  return btoa(s);
}

const binary = (data: Uint8Array) => (RAW_IPC ? data : { b64: bytesToB64(data) });

export const api = {
  info: () => invoke<AppInfo>("app_info"),
  listNotes: (
    folder: string | null,
    query: string | null,
    trash = false,
    includeSubfolders = true,
    tag: string | null = null,
  ) => invoke<NoteRow[]>("list_notes", { folder, query, trash, includeSubfolders, tag }),
  listFolders: () => invoke<Folder[]>("list_folders"),
  createNote: (folder: string) => invoke<string>("create_note", { folder }),
  noteSnapshot: async (id: string) => bytes(await invoke<ArrayBuffer>("note_snapshot", { id })),
  pushNoteUpdate: (id: string, data: Uint8Array) =>
    invoke("push_note_update", binary(data), { headers: { "x-note-id": id } }),
  moveNote: (id: string, folder: string) => invoke("move_note", { id, folder }),
  pinNote: (id: string, pinned: boolean) => invoke("pin_note", { id, pinned }),
  deleteNote: (id: string) => invoke("delete_note", { id }),
  restoreNote: (id: string) => invoke("restore_note", { id }),
  purgeNote: (id: string) => invoke("purge_note", { id }),
  createFolder: (name: string, parentId = "", color?: string | null, icon?: string | null) =>
    invoke<string>("create_folder", {
      name,
      parentId,
      color: color ?? null,
      icon: icon ?? null,
    }),
  updateFolder: (
    id: string,
    patch: { name?: string; color?: string | null; icon?: string | null },
  ) =>
    invoke("update_folder", {
      id,
      name: patch.name,
      color: patch.color === undefined ? undefined : patch.color,
      clearColor: patch.color === null,
      icon: patch.icon === undefined ? undefined : patch.icon,
      clearIcon: patch.icon === null,
    }),
  renameFolder: (id: string, name: string) => invoke("rename_folder", { id, name }),
  moveFolder: (id: string, parentId: string) => invoke("move_folder", { id, parentId }),
  deleteFolder: (id: string) => invoke("delete_folder", { id }),
  listTags: () => invoke<TagCount[]>("list_tags", {}),
  addNoteTag: (id: string, tag: string, vault = false) => invoke("add_note_tag", { id, tag, vault }),
  removeNoteTag: (id: string, tag: string, vault = false) => invoke("remove_note_tag", { id, tag, vault }),
  moveNoteToVault: (id: string) => invoke<string>("move_note_to_vault", { id }),

  listQuickTasks: () => invoke<QuickTask[]>("list_quick_tasks"),
  createQuickTask: (text: string, due: string | null = null) =>
    invoke<string>("create_quick_task", { text, due }),
  updateQuickTask: (
    id: string,
    patch: { text?: string | null; due?: string | null; clearDue?: boolean; done?: boolean | null },
  ) =>
    invoke("update_quick_task", {
      id,
      text: patch.text ?? null,
      due: patch.due ?? null,
      clearDue: patch.clearDue ?? false,
      done: patch.done ?? null,
    }),
  deleteQuickTask: (id: string) => invoke("delete_quick_task", { id }),
  clearCompletedQuickTasks: (scope: "all" | "today" | "upcoming" | "inbox", today: string) =>
    invoke<number>("clear_completed_quick_tasks", { scope, today }),
  listNoteChecklists: () => invoke<NoteChecklist[]>("list_note_checklists"),
  toggleNoteCheckItem: (noteId: string, itemIdx: number) =>
    invoke("toggle_note_check_item", { noteId, itemIdx }),
  setNoteCheckDue: (noteId: string, itemIdx: number, due: string | null) =>
    invoke("set_note_check_due", { noteId, itemIdx, due }),
  addNoteCheckItem: (noteId: string, text: string, due: string | null = null) =>
    invoke("add_note_check_item", { noteId, text, due }),
  clearNoteCompletedItems: (noteId: string) =>
    invoke<number>("clear_note_completed_items", { noteId }),
  createNoteList: (title: string, folder = "") =>
    invoke<string>("create_note_list", { title, folder }),

  pdfTextPreview: (hash: string) => invoke<string | null>("pdf_text_preview", { hash }),

  devices: () => invoke<Device[]>("devices"),
  syncNetworkChanged: () => invoke<void>("sync_network_changed"),
  renameDevice: (name: string) => invoke("rename_device", { name }),
  removeDevice: (id: string) => invoke("remove_device", { id }),
  inviteCode: () => invoke<string>("invite_code"),
  join: (code: string) => invoke<string>("join", { code }),
  scanQr: () => withExternalUi(() => invoke<string | null>("scan_qr")),
  saveTextFile: (name: string, content: string, mime = "text/html") =>
    withExternalUi(() => invoke<string | null>("save_text_file", { name, content, mime })),
  addAttachment: (data: Uint8Array, name: string, mime: string) =>
    invoke<AttachmentInfo>("add_attachment", binary(data), {
      headers: { "x-name": encodeURIComponent(name), "x-mime": encodeURIComponent(mime) },
    }),
  readAttachment: async (hash: string, key: string) =>
    bytes(await invoke<ArrayBuffer>("read_attachment", { hash, key })),
  hasAttachment: (hash: string) => invoke<boolean>("has_attachment", { hash }),
  wantAttachment: (hash: string) => invoke("want_attachment", { hash }),
  openAttachment: (hash: string, key: string, name: string) =>
    invoke("open_attachment", { hash, key, name }),
  dragAttachment: (hash: string, key: string, name: string) =>
    invoke<void>("drag_attachment", { hash, key, name }),

  vaultStatus: () => invoke<VaultStatus>("vault_status"),
  vaultCreate: (password: string, words: 12 | 24 = 12) => invoke<string>("vault_create", { password, words }),
  vaultUnlock: (password: string) => invoke("vault_unlock", { password }),
  vaultUnlockRecovery: (words: string, password: string) => invoke("vault_unlock_recovery", { words, password }),
  vaultChangePassword: (old: string, nw: string) => invoke("vault_change_password", { old, new: nw }),
  vaultRegenerateRecovery: (password: string, words: 12 | 24 = 12) =>
    invoke<string>("vault_regenerate_recovery", { password, words }),
  vaultLock: () => invoke("vault_lock"),
  vaultTouch: () => invoke("vault_touch"),
  vaultSetAutolock: (secs: number) => invoke("vault_set_autolock", { secs }),
  vaultList: (query: string | null, trash = false) => invoke<NoteRow[]>("vault_list", { query, trash }),
  vaultCreateNote: () => invoke<string>("vault_create_note"),
  vaultNoteSnapshot: async (id: string) => bytes(await invoke<ArrayBuffer>("vault_note_snapshot", { id })),
  vaultPushUpdate: (id: string, data: Uint8Array) =>
    invoke("vault_push_update", binary(data), { headers: { "x-note-id": id } }),
  vaultPin: (id: string, pinned: boolean) => invoke("vault_pin", { id, pinned }),
  vaultDelete: (id: string) => invoke("vault_delete", { id }),
  vaultRestore: (id: string) => invoke("vault_restore", { id }),
  vaultPurge: (id: string) => invoke("vault_purge", { id }),
  bioStatus: () => invoke<BioStatus>("bio_status"),
  bioEnable: () => invoke("bio_enable"),
  bioUnlock: () => invoke("bio_unlock"),
  bioDisable: () => invoke("bio_disable"),
  bgSyncStatus: () => invoke<BgSyncStatus>("bg_sync_status"),
  setBgSync: (enabled: boolean, title: string, text: string) =>
    invoke<void>("set_bg_sync", { enabled, title, text }),
  copySecret: (text: string) => invoke("copy_secret", { text }),
  pickFile: (kind: "backup" | "bitwarden") => withExternalUi(() => invoke<PickedFile | null>("pick_file", { kind })),
  deletePicked: (file: PickedFile) => invoke("delete_picked", { file }),
  importBitwarden: (file: PickedFile) => invoke<ImportStats>("import_bitwarden", { file }),
  restoreBackup: (file: PickedFile, password: string) => invoke<BackupStats>("restore_backup", { file, password }),
  backupNow: () => withExternalUi(() => invoke<string | null>("backup_now")),
  backupSettings: () => invoke<BackupSettings>("backup_settings"),
  setBackupDir: (clear: boolean) => invoke<string | null>("set_backup_dir", { clear }),
  setScreenProtected: (on: boolean) => invoke("set_screen_protected", { on }),
  checkForUpdate: () => invoke<UpdateInfo | null>("check_for_update"),
  installUpdate: () => withExternalUi(() => invoke<InstallUpdateResult>("install_update")),

  voiceModels: () => invoke<VoiceModelInfo[]>("voice_models"),
  voiceDownloadModel: (id: string) => invoke("voice_download_model", { id }),
  voiceCancelDownload: (id: string) => invoke("voice_cancel_download", { id }),
  voiceDeleteModel: (id: string) => invoke("voice_delete_model", { id }),
  voiceSelectModel: (id: string) => invoke("voice_select_model", { id }),
  voiceStart: (vault: boolean, autoStop: boolean) =>
    withExternalUi(() => invoke<VoiceStartResult>("voice_start", { vault, autoStop })),
  voiceStop: (saveAudio: boolean, vault: boolean, todayIso?: string) =>
    invoke<VoiceResult>("voice_stop", { saveAudio, vault, todayIso: todayIso ?? null }),
  voiceCancel: () => invoke("voice_cancel", {}),
  voiceGetRules: () => invoke<VoiceRulesConfig>("voice_get_rules"),
  voiceSaveRules: (config: VoiceRulesConfig) => invoke<VoiceRulesConfig>("voice_save_rules", { config }),
  voiceResetRules: () => invoke<VoiceRulesConfig>("voice_reset_rules"),
  voiceTestRules: (text: string, todayIso?: string) =>
    invoke<VoiceRuleResult>("voice_test_rules", { text, todayIso: todayIso ?? null }),
  setNoteSource: (id: string, source: string, vault = false) =>
    invoke("set_note_source", { id, source, vault }),
  setGlobalVoiceHotkey: (enabled: boolean, shortcut: string) =>
    invoke("set_global_voice_hotkey", { enabled, shortcut }),
  showVoiceHud: () => invoke("show_voice_hud"),
  hideVoiceHud: () => invoke("hide_voice_hud"),
};

/** Note operations, for regular notes or for the vault. */
export type NoteOps = {
  snapshot: (id: string) => Promise<Uint8Array>;
  push: (id: string, data: Uint8Array) => Promise<unknown>;
  pin: (id: string, pinned: boolean) => Promise<unknown>;
  remove: (id: string) => Promise<unknown>;
  restore: (id: string) => Promise<unknown>;
  purge: (id: string) => Promise<unknown>;
};

export const noteOps: NoteOps = {
  snapshot: api.noteSnapshot,
  push: api.pushNoteUpdate,
  pin: api.pinNote,
  remove: api.deleteNote,
  restore: api.restoreNote,
  purge: api.purgeNote,
};

export const vaultOps: NoteOps = {
  snapshot: api.vaultNoteSnapshot,
  push: api.vaultPushUpdate,
  pin: api.vaultPin,
  remove: api.vaultDelete,
  restore: api.vaultRestore,
  purge: api.vaultPurge,
};

export function onCoreEvent(cb: (e: CoreEvent) => void): Promise<UnlistenFn> {
  return listen<CoreEvent>("core-event", (e) => cb(e.payload));
}

export async function onVoiceLevel(cb: (level: number) => void): Promise<UnlistenFn> {
  const onDom = (e: Event) => {
    const detail = (e as CustomEvent<{ level?: number }>).detail;
    cb(detail?.level ?? 0);
  };
  window.addEventListener("notes-voice-level", onDom);
  try {
    const unlistenTauri = await listen<{ level: number }>("voice-level", (e) => cb(e.payload?.level ?? 0));
    return () => {
      unlistenTauri();
      window.removeEventListener("notes-voice-level", onDom);
    };
  } catch (err) {
    window.removeEventListener("notes-voice-level", onDom);
    throw err;
  }
}

export async function onVoiceAutoStop(cb: () => void): Promise<UnlistenFn> {
  const onDom = () => cb();
  window.addEventListener("notes-voice-autostop", onDom);
  try {
    const unlistenTauri = await listen("voice-autostop", () => cb());
    return () => {
      unlistenTauri();
      window.removeEventListener("notes-voice-autostop", onDom);
    };
  } catch (err) {
    window.removeEventListener("notes-voice-autostop", onDom);
    throw err;
  }
}

export function onVoiceDownloadProgress(cb: (p: VoiceDownloadProgress) => void): Promise<UnlistenFn> {
  return listen<VoiceDownloadProgress>("voice-download-progress", (e) => cb(e.payload));
}

export async function onUpdateProgress(cb: (p: UpdateProgress) => void): Promise<UnlistenFn> {
  const onDom = (e: Event) => {
    const detail = (e as CustomEvent<UpdateProgress>).detail;
    if (detail) cb(detail);
  };
  window.addEventListener("notes-update-progress", onDom);
  try {
    const unlistenTauri = await listen<UpdateProgress>("update-progress", (e) => cb(e.payload));
    return () => {
      unlistenTauri();
      window.removeEventListener("notes-update-progress", onDom);
    };
  } catch (err) {
    window.removeEventListener("notes-update-progress", onDom);
    throw err;
  }
}

export function b64ToBytes(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export type View =
  | { kind: "all" }
  | { kind: "folder"; id: string }
  | { kind: "tasks" }
  | { kind: "trash" }
  | { kind: "devices" }
  | { kind: "vault" };

/** Rough password strength, 0–4 (length and character variety; no dictionary). */
export function passwordScore(p: string): number {
  if (p.length < 8) return 0;
  let pool = 0;
  if (/[a-zа-яё]/.test(p)) pool += 26;
  if (/[A-ZА-ЯЁ]/.test(p)) pool += 26;
  if (/[0-9]/.test(p)) pool += 10;
  if (/[^a-zA-Zа-яА-ЯёЁ0-9]/.test(p)) pool += 20;
  const unique = new Set(p).size;
  const bits = Math.min(p.length, unique * 2) * Math.log2(Math.max(pool, 2));
  return bits < 40 ? 1 : bits < 60 ? 2 : bits < 80 ? 3 : 4;
}
