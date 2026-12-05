// Dev-only in-memory backend so the UI can be opened in a plain browser (no Tauri).
// Loaded from main.ts only when running `vite` outside the Tauri webview.
import { mockIPC } from "@tauri-apps/api/mocks";
import { LoroDoc } from "loro-crdt";
import { emit } from "@tauri-apps/api/event";

const changed = () => setTimeout(() => emit("core-event", { type: "notes_changed" }), 0);

type Row = {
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
const notes = new Map<string, { row: Row; doc: LoroDoc }>();
const folders = [{ id: "f1", name: "Работа", created_at: Date.now() }];
const blobs = new Map<string, Uint8Array>();
let lastOpened = "";
// vault mock: password "password123"
const vault = { exists: false, unlocked: false, autolock_secs: 300 };
const vnotes = new Map<string, { row: Row; doc: LoroDoc }>();
let lastVault = "";
const vaultEvent = (type: string) => setTimeout(() => emit("core-event", { type }), 0);

function lines(v: any, out: string[]) {
  if (typeof v === "string") {
    out[out.length - 1] += v;
    return;
  }
  if (!v || typeof v !== "object") return;
  if (v.nodeName && v.nodeName !== "doc" && !["text"].includes(v.nodeName)) {
    if (["paragraph", "heading", "codeBlock"].includes(v.nodeName)) out.push("");
    if (v.nodeName === "attachment") out.push("📎 " + (v.attributes?.name ?? ""));
  }
  for (const c of v.children ?? []) lines(c, out);
}
function reindex(id: string) {
  const n = notes.get(id)!;
  const out: string[] = [];
  lines(n.doc.getMap("doc").toJSON(), out);
  const ls = out.map((s) => s.trim()).filter(Boolean);
  n.row.title = ls[0] ?? "";
  n.row.snippet = ls.slice(1).join(" ").slice(0, 120);
  n.row.has_attachments = JSON.stringify(n.doc.getMap("doc").toJSON()).includes('"attachment"');
  n.row.updated_at = Date.now();
}
function seed(title: string, body: string[], folder = "", pinned = false) {
  const id = crypto.randomUUID();
  const doc = new LoroDoc();
  notes.set(id, {
    doc,
    row: { id, folder_id: folder, title, snippet: body.join(" "), created_at: Date.now(), updated_at: Date.now() - 3600e3, pinned, deleted_at: null, has_attachments: false },
  });
}
seed("Список покупок", ["молоко", "хлеб", "яйца"], "", true);
seed("Идеи для проекта", ["синхронизация без сервера"], "f1");

mockIPC((cmd, args: any) => {
  switch (cmd) {
    case "app_info":
      return { device_id: "mockdevice0000", device_name: "Браузер (mock)", platform: "web", data_dir: "-" };
    case "list_notes": {
      let rows = [...notes.values()].map((n) => n.row);
      rows = rows.filter((r) => (args.trash ? r.deleted_at != null : r.deleted_at == null));
      if (args.folder) rows = rows.filter((r) => r.folder_id === args.folder);
      if (args.query) {
        const q = args.query.toLowerCase();
        rows = rows.filter((r) => (r.title + " " + r.snippet).toLowerCase().includes(q));
      }
      return rows.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at);
    }
    case "list_folders":
      return folders;
    case "create_note": {
      const id = crypto.randomUUID();
      notes.set(id, {
        doc: new LoroDoc(),
        row: { id, folder_id: args.folder, title: "", snippet: "", created_at: Date.now(), updated_at: Date.now(), pinned: false, deleted_at: null, has_attachments: false },
      });
      return id;
    }
    case "note_snapshot":
      lastOpened = args.id;
      return notes.get(args.id)!.doc.export({ mode: "snapshot" }).buffer;
    case "push_note_update": {
      const n = notes.get(lastOpened)!;
      n.doc.import(args instanceof Uint8Array ? args : new Uint8Array(args));
      reindex(lastOpened);
      changed();
      return null;
    }
    case "move_note":
      notes.get(args.id)!.row.folder_id = args.folder;
      return null;
    case "pin_note":
      notes.get(args.id)!.row.pinned = args.pinned;
      return null;
    case "delete_note":
      notes.get(args.id)!.row.deleted_at = Date.now();
      return null;
    case "restore_note":
      notes.get(args.id)!.row.deleted_at = null;
      return null;
    case "purge_note":
      notes.delete(args.id);
      return null;
    case "create_folder": {
      const id = crypto.randomUUID();
      folders.push({ id, name: args.name, created_at: Date.now() });
      return id;
    }
    case "rename_folder":
      folders.find((f) => f.id === args.id)!.name = args.name;
      return null;
    case "delete_folder":
      folders.splice(folders.findIndex((f) => f.id === args.id), 1);
      return null;
    case "devices":
      return [
        { id: "mockdevice0000", name: "Браузер (mock)", added_at: Date.now(), is_self: true, online: true },
        { id: "phone", name: "OnePlus 15", added_at: Date.now() - 86400e3, is_self: false, online: true },
      ];
    case "invite_code":
      return "NP1-MOCKCODEMOCKCODEMOCKCODEMOCKCODEMOCKCODEMOCKCODE";
    case "join":
      return "Mac";
    case "add_attachment": {
      const data = args instanceof Uint8Array ? args : new Uint8Array(args);
      const hash = crypto.randomUUID();
      blobs.set(hash, data);
      return { hash, key: "k", size: data.length, name: "file", mime: "image/png" };
    }
    case "read_attachment":
      return blobs.get(args.hash)!.buffer;
    case "has_attachment":
      return blobs.has(args.hash);
    case "vault_status":
      return { ...vault };
    case "vault_create":
      Object.assign(vault, { exists: true, unlocked: true });
      vaultEvent("vault_changed");
      return "abandon ability able about above absent absorb abstract absurd abuse access accident account accuse achieve acid acoustic acquire across act action actor actress actual";
    case "vault_unlock":
      if (args.password !== "password123") throw "Неверный мастер-пароль";
      vault.unlocked = true;
      vaultEvent("vault_changed");
      return null;
    case "vault_lock":
      vault.unlocked = false;
      vaultEvent("vault_locked");
      return null;
    case "vault_list": {
      if (!vault.unlocked) throw "Сейф закрыт";
      let rows = [...vnotes.values()].map((n) => n.row).filter((r) => (args.trash ? r.deleted_at != null : r.deleted_at == null));
      if (args.query) rows = rows.filter((r) => (r.title + " " + r.snippet).toLowerCase().includes(args.query.toLowerCase()));
      return rows.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at);
    }
    case "vault_create_note": {
      const id = crypto.randomUUID();
      vnotes.set(id, {
        doc: new LoroDoc(),
        row: { id, folder_id: "", title: "", snippet: "", created_at: Date.now(), updated_at: Date.now(), pinned: false, deleted_at: null, has_attachments: false },
      });
      return id;
    }
    case "vault_note_snapshot":
      lastVault = args.id;
      return vnotes.get(args.id)!.doc.export({ mode: "snapshot" }).buffer;
    case "vault_push_update": {
      const n = vnotes.get(lastVault)!;
      n.doc.import(args instanceof Uint8Array ? args : new Uint8Array(args));
      const out: string[] = [];
      lines(n.doc.getMap("doc").toJSON(), out);
      const ls = out.map((x) => x.trim()).filter(Boolean);
      n.row.title = ls[0] ?? "";
      n.row.snippet = ls.slice(1).join(" ").slice(0, 120);
      n.row.updated_at = Date.now();
      vaultEvent("vault_changed");
      return null;
    }
    case "vault_pin":
      vnotes.get(args.id)!.row.pinned = args.pinned;
      vaultEvent("vault_changed");
      return null;
    case "vault_delete":
      vnotes.get(args.id)!.row.deleted_at = Date.now();
      vaultEvent("vault_changed");
      return null;
    case "vault_restore":
      vnotes.get(args.id)!.row.deleted_at = null;
      vaultEvent("vault_changed");
      return null;
    case "vault_purge":
      vnotes.delete(args.id);
      vaultEvent("vault_changed");
      return null;
    case "bio_status":
      return { available: true, enabled: false, kind: "touch_id" };
    case "backup_settings":
      return { dir: null, last: Date.now() - 2 * 86400e3, auto_supported: true };
    case "copy_secret":
      return null;
    default:
      return null;
  }
}, { shouldMockEvents: true });
