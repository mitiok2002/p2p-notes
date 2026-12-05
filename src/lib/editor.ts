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
        await api.pushNoteUpdate(noteId, doc.export({ mode: "update", from: acked }));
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
