// TipTap editor bound to a Loro document through loro-prosemirror.
// The JS LoroDoc is the editing copy; every local change is sent to the Rust core as a Loro
// update, and updates from other devices are imported back into it.

import { Editor, Extension, Node, mergeAttributes } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { TaskItem, TaskList } from "@tiptap/extension-list";
import { Placeholder } from "@tiptap/extensions";
import { LoroDoc } from "loro-crdt";
import { LoroSyncPlugin, LoroUndoPlugin, redo, undo } from "loro-prosemirror";
import { api, formatSize, type AttachmentInfo } from "./api";

export const MAX_ATTACHMENT = 500 * 1024 * 1024;

type BlobWaiters = Map<string, Set<() => void>>;
const blobWaiters: BlobWaiters = new Map();

/** Called when the core reports that an attachment finished downloading. */
export function notifyBlobReady(hash: string) {
  blobWaiters.get(hash)?.forEach((f) => f());
  blobWaiters.delete(hash);
}

function waitBlob(hash: string, f: () => void) {
  if (!blobWaiters.has(hash)) blobWaiters.set(hash, new Set());
  blobWaiters.get(hash)!.add(f);
  return () => blobWaiters.get(hash)?.delete(f);
}

const isMobile = () => /android|iphone|ipad/i.test(navigator.userAgent);

const Attachment = Node.create({
  name: "attachment",
  group: "block",
  atom: true,
  draggable: true,
  addAttributes() {
    return {
      hash: { default: "" },
      key: { default: "" },
      name: { default: "" },
      mime: { default: "" },
      size: { default: 0 },
    };
  },
  parseHTML() {
    return [{ tag: "div[data-attachment]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes, { "data-attachment": "" })];
  },
  addNodeView() {
    return ({ node }) => {
      const a = node.attrs as AttachmentInfo;
      const dom = document.createElement("div");
      dom.className = "attachment";
      dom.contentEditable = "false";
      let url: string | null = null;
      let cancelWait: (() => void) | null = null;
      const isImage = a.mime?.startsWith("image/");

      const renderCard = (state: "ready" | "missing" | "loading") => {
        dom.innerHTML = "";
        const card = document.createElement("div");
        card.className = "attachment-card";
        const icon = document.createElement("div");
        icon.className = "attachment-icon";
        icon.textContent = (a.name.split(".").pop() || "файл").slice(0, 4).toUpperCase();
        const meta = document.createElement("div");
        meta.className = "attachment-meta";
        const name = document.createElement("div");
        name.className = "attachment-name";
        name.textContent = a.name || "Файл";
        const sub = document.createElement("div");
        sub.className = "attachment-sub";
        sub.textContent =
          formatSize(a.size) +
          (state === "missing" ? " · нет на этом устройстве" : state === "loading" ? " · загружается…" : "");
        meta.append(name, sub);
        card.append(icon, meta);
        const btn = document.createElement("button");
        btn.className = "attachment-btn";
        if (state === "ready") {
          btn.textContent = isMobile() ? "Сохранить" : "Открыть";
          btn.onclick = async (e) => {
            e.preventDefault();
            try {
              if (isMobile()) await saveToDevice(a);
              else await api.openAttachment(a.hash, a.key, a.name);
            } catch (err) {
              alert(String(err));
            }
          };
        } else if (state === "missing") {
          btn.textContent = "Скачать";
          btn.onclick = (e) => {
            e.preventDefault();
            api.wantAttachment(a.hash);
            renderCard("loading");
            listenReady();
          };
        }
        if (state !== "loading") card.append(btn);
        dom.append(card);
      };

      const listenReady = () => {
        cancelWait?.();
        cancelWait = waitBlob(a.hash, () => load());
      };

      const load = async () => {
        const have = await api.hasAttachment(a.hash);
        if (!have) {
          // small files are fetched automatically; big ones wait for a tap
          if (a.size <= 5 * 1024 * 1024) {
            api.wantAttachment(a.hash);
            renderCard("loading");
          } else renderCard("missing");
          listenReady();
          return;
        }
        if (isImage) {
          try {
            const data = await api.readAttachment(a.hash, a.key);
            if (url) URL.revokeObjectURL(url);
            url = URL.createObjectURL(new Blob([data as BlobPart], { type: a.mime }));
            dom.innerHTML = "";
            const img = document.createElement("img");
            img.src = url;
            img.alt = a.name;
            img.className = "attachment-image";
            dom.append(img);
          } catch {
            renderCard("missing");
          }
        } else renderCard("ready");
      };

      renderCard("loading");
      load();
      return {
        dom,
        ignoreMutation: () => true,
        stopEvent: (e: Event) => e.type === "click" || e.type === "mousedown",
        destroy() {
          cancelWait?.();
          if (url) URL.revokeObjectURL(url);
        },
      };
    };
  },
});

/** Shows a short message at the bottom of the window (App.svelte listens). */
export function toast(text: string) {
  window.dispatchEvent(new CustomEvent("notes-toast", { detail: text }));
}

function generatePassword(len = 20): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789-_!@#%*+=?";
  const out: string[] = [];
  const buf = new Uint32Array(len * 2);
  while (out.length < len) {
    crypto.getRandomValues(buf);
    for (const v of buf) {
      // rejection sampling keeps the distribution uniform
      if (v < Math.floor(0x1_0000_0000 / chars.length) * chars.length && out.length < len) out.push(chars[v % chars.length]);
    }
  }
  return out.join("");
}

const icon = (paths: string) =>
  `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;
const ICONS = {
  eye: icon('<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>'),
  eyeOff: icon('<path d="M3 3l18 18"/><path d="M10.6 5.1A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3.2 4.1M6.6 6.6A17 17 0 0 0 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/>'),
  copy: icon('<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>'),
  edit: icon('<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>'),
  dice: icon('<rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1"/><circle cx="15.5" cy="15.5" r="1"/><circle cx="15.5" cy="8.5" r="1"/><circle cx="8.5" cy="15.5" r="1"/>'),
};

/** A secret field: label + hidden value, with show / copy / edit. Lives in vault notes. */
const Secret = Node.create({
  name: "secret",
  group: "block",
  atom: true,
  addAttributes() {
    return { label: { default: "" }, value: { default: "" } };
  },
  parseHTML() {
    return [{ tag: "div[data-secret]" }];
  },
  renderHTML({ HTMLAttributes }) {
    // never put the value into HTML (copy/paste, drag): only the label
    return ["div", mergeAttributes({ "data-secret": "", "data-label": HTMLAttributes.label ?? "" })];
  },
  addNodeView() {
    return ({ node, editor, getPos }) => {
      let attrs = { ...(node.attrs as { label: string; value: string }) };
      let revealed = false;
      let editing = !attrs.value && !attrs.label && editor.isEditable;
      const dom = document.createElement("div");
      dom.className = "secret";
      dom.contentEditable = "false";

      const save = (label: string, value: string) => {
        const pos = typeof getPos === "function" ? getPos() : undefined;
        if (pos === undefined) return;
        editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { label, value }));
      };
      const button = (svg: string, title: string, onClick: () => void) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "secret-btn";
        b.title = title;
        b.innerHTML = svg;
        b.onclick = (e) => {
          e.preventDefault();
          onClick();
        };
        return b;
      };

      const render = () => {
        dom.innerHTML = "";
        if (editing) {
          dom.classList.add("editing");
          const label = document.createElement("input");
          label.className = "secret-input secret-label-input";
          label.placeholder = "Название (например, Пароль)";
          label.value = attrs.label;
          const value = document.createElement("input");
          value.className = "secret-input";
          value.type = revealed ? "text" : "password";
          value.placeholder = "Значение";
          value.value = attrs.value;
          value.autocomplete = "off";
          value.spellcheck = false;
          const done = document.createElement("button");
          done.type = "button";
          done.className = "secret-done";
          done.textContent = "Готово";
          const commit = () => {
            editing = false;
            revealed = false;
            attrs = { label: label.value.trim() || "Секрет", value: value.value };
            save(attrs.label, attrs.value);
            render();
          };
          done.onclick = (e) => {
            e.preventDefault();
            commit();
          };
          for (const inp of [label, value])
            inp.onkeydown = (e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                commit();
              }
              if (e.key === "Escape") {
                editing = false;
                render();
              }
            };
          const row = document.createElement("div");
          row.className = "secret-row";
          row.append(
            value,
            button(revealed ? ICONS.eyeOff : ICONS.eye, revealed ? "Скрыть" : "Показать", () => {
              revealed = !revealed;
              value.type = revealed ? "text" : "password";
            }),
            button(ICONS.dice, "Сгенерировать пароль", () => {
              value.value = generatePassword();
              revealed = true;
              value.type = "text";
            }),
          );
          dom.append(label, row, done);
          setTimeout(() => (attrs.label ? value : label).focus(), 0);
          return;
        }
        dom.classList.remove("editing");
        const label = document.createElement("div");
        label.className = "secret-label";
        label.textContent = attrs.label || "Секрет";
        const value = document.createElement("div");
        value.className = "secret-value";
        value.textContent = revealed ? attrs.value : attrs.value ? "••••••••••" : "—";
        if (revealed) value.classList.add("revealed");
        const actions = document.createElement("div");
        actions.className = "secret-actions";
        actions.append(
          button(revealed ? ICONS.eyeOff : ICONS.eye, revealed ? "Скрыть" : "Показать", () => {
            revealed = !revealed;
            render();
          }),
          button(ICONS.copy, "Скопировать", async () => {
            try {
              await api.copySecret(attrs.value);
              toast("Скопировано. Буфер обмена очистится через 30 секунд");
            } catch (e) {
              toast(String(e));
            }
          }),
        );
        if (editor.isEditable)
          actions.append(
            button(ICONS.edit, "Изменить", () => {
              editing = true;
              render();
            }),
          );
        const text = document.createElement("div");
        text.className = "secret-text";
        text.append(label, value);
        dom.append(text, actions);
      };
      render();
      return {
        dom,
        ignoreMutation: () => true,
        stopEvent: (e: Event) => dom.contains(e.target as globalThis.Node) && e.type !== "dragstart",
        update(n) {
          if (n.type.name !== "secret") return false;
          attrs = { ...(n.attrs as { label: string; value: string }) };
          if (!editing) render();
          return true;
        },
        destroy() {
          revealed = false;
        },
      };
    };
  },
});

export function insertSecret(editor: Editor) {
  editor.chain().focus().insertContent({ type: "secret", attrs: { label: "", value: "" } }).run();
}

/** Mobile WebViews cannot open files in other apps here; offer a download instead. */
async function saveToDevice(a: AttachmentInfo) {
  const data = await api.readAttachment(a.hash, a.key);
  const url = URL.createObjectURL(new Blob([data as BlobPart], { type: a.mime || "application/octet-stream" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = a.name || "file";
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

export async function addFiles(editor: Editor, files: FileList | File[], pos?: number) {
  for (const file of Array.from(files)) {
    if (file.size > MAX_ATTACHMENT) {
      alert(`«${file.name}» больше 500 МБ — такие файлы пока не поддерживаются.`);
      continue;
    }
    const data = new Uint8Array(await file.arrayBuffer());
    const info = await api.addAttachment(data, file.name, file.type || "application/octet-stream");
    const content = { type: "attachment", attrs: info };
    if (pos !== undefined) editor.chain().insertContentAt(pos, content).run();
    else editor.chain().focus().insertContent(content).run();
  }
}

export type NoteSession = {
  editor: Editor;
  doc: LoroDoc;
  importRemote: (data: Uint8Array) => void;
  destroy: () => void;
};

export function openNote(
  element: HTMLElement,
  noteId: string,
  snapshot: Uint8Array,
  onError: (e: unknown) => void,
  push: (id: string, data: Uint8Array) => Promise<unknown> = api.pushNoteUpdate,
): NoteSession {
  const doc = new LoroDoc();
  if (snapshot.length) doc.import(snapshot);
  // Local edits go to the core one request at a time. Each request carries everything since the
  // last version the core accepted, so a failed request is repaired by the next one.
  let acked = doc.oplogVersion();
  let sending = false;
  let dirty = false;
  const flush = async () => {
    if (sending) {
      dirty = true;
      return;
    }
    sending = true;
    try {
      do {
        dirty = false;
        const vv = doc.oplogVersion();
        await push(noteId, doc.export({ mode: "update", from: acked }));
        acked = vv;
      } while (dirty);
    } catch (e) {
      onError(e);
    } finally {
      sending = false;
    }
  };
  const unsubscribe = doc.subscribeLocalUpdates(() => void flush());

  const LoroBinding = Extension.create({
    name: "loro",
    addProseMirrorPlugins() {
      return [LoroSyncPlugin({ doc: doc as any }), LoroUndoPlugin({ doc })];
    },
    addKeyboardShortcuts() {
      return {
        "Mod-z": () => undo(this.editor.state, this.editor.view.dispatch),
        "Mod-Shift-z": () => redo(this.editor.state, this.editor.view.dispatch),
        "Mod-y": () => redo(this.editor.state, this.editor.view.dispatch),
      };
    },
  });

  let editor: Editor;
  editor = new Editor({
    element,
    extensions: [
      StarterKit.configure({ undoRedo: false, link: { openOnClick: false, autolink: true } }),
      TaskList,
      TaskItem.configure({ nested: true }),
      Placeholder.configure({ placeholder: "Начните писать…" }),
      Attachment,
      Secret,
      LoroBinding,
    ],
    editorProps: {
      attributes: { class: "note-editor", spellcheck: "true" },
      handleDrop(view, event) {
        const files = event.dataTransfer?.files;
        if (!files?.length) return false;
        event.preventDefault();
        const pos = view.posAtCoords({ left: event.clientX, top: event.clientY })?.pos;
        addFiles(editor, files, pos).catch(onError);
        return true;
      },
      handlePaste(_view, event) {
        const files = event.clipboardData?.files;
        if (!files?.length) return false;
        event.preventDefault();
        addFiles(editor, files).catch(onError);
        return true;
      },
    },
  });

  return {
    editor,
    doc,
    importRemote: (data) => {
      try {
        doc.import(data);
      } catch (e) {
        onError(e);
      }
    },
    destroy: () => {
      unsubscribe();
      editor.destroy();
    },
  };
}

export const editorUndo = (e: Editor) => undo(e.state, e.view.dispatch);
export const editorRedo = (e: Editor) => redo(e.state, e.view.dispatch);
