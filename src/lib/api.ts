import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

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
};

export type Folder = { id: string; name: string; created_at: number };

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
};

export type AttachmentInfo = {
  hash: string;
  key: string;
  size: number;
  name: string;
  mime: string;
};

export type CoreEvent =
  | { type: "note_updated"; id: string; data: string }
  | { type: "notes_changed" }
  | { type: "devices_changed" }
  | { type: "blob_ready"; hash: string };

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
  listNotes: (folder: string | null, query: string | null, trash = false) =>
    invoke<NoteRow[]>("list_notes", { folder, query, trash }),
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
  createFolder: (name: string) => invoke<string>("create_folder", { name }),
  renameFolder: (id: string, name: string) => invoke("rename_folder", { id, name }),
  deleteFolder: (id: string) => invoke("delete_folder", { id }),
  devices: () => invoke<Device[]>("devices"),
  renameDevice: (name: string) => invoke("rename_device", { name }),
  removeDevice: (id: string) => invoke("remove_device", { id }),
  inviteCode: () => invoke<string>("invite_code"),
  join: (code: string) => invoke<string>("join", { code }),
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
};

export function onCoreEvent(cb: (e: CoreEvent) => void): Promise<UnlistenFn> {
  return listen<CoreEvent>("core-event", (e) => cb(e.payload));
}

export function b64ToBytes(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function formatSize(n: number): string {
  if (n < 1024) return `${n} Б`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} КБ`;
  if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} МБ`;
  return `${(n / 1024 / 1024 / 1024).toFixed(1)} ГБ`;
}

export function formatDate(ms: number): string {
  if (!ms) return "";
  const d = new Date(ms);
  const now = new Date();
  if (d.toDateString() === now.toDateString())
    return d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return "Вчера";
  return d.toLocaleDateString("ru-RU", {
    day: "numeric",
    month: "short",
    year: d.getFullYear() === now.getFullYear() ? undefined : "numeric",
  });
}

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export type View = { kind: "all" } | { kind: "folder"; id: string } | { kind: "trash" } | { kind: "devices" };
