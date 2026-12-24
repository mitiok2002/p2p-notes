// TipTap editor bound to a Loro document through loro-prosemirror.
// The JS LoroDoc is the editing copy; every local change is sent to the Rust core as a Loro
// update, and updates from other devices are imported back into it.

import { Editor, Extension, Node, getRenderedAttributes, mergeAttributes } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import CodeBlock from "@tiptap/extension-code-block";
import { TaskItem, TaskList, type TaskItemOptions } from "@tiptap/extension-list";
import { Placeholder } from "@tiptap/extensions";
import type { Node as PMNode } from "@tiptap/pm/model";
import { NodeSelection, Plugin, PluginKey, Selection, type Transaction } from "@tiptap/pm/state";
import { canJoin } from "@tiptap/pm/transform";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { openUrl } from "@tauri-apps/plugin-opener";
import { LoroDoc } from "loro-crdt";
import { LoroSyncPlugin, LoroUndoPlugin, canRedo, canUndo, loroSyncPluginKey, redo, undo } from "loro-prosemirror";
import { api, type AttachmentInfo, type ParsedTaskItem, type VoiceResult } from "./api";
import { buildMiniCalendarDom } from "./calendar";
import { formatDueDate, formatSize, t, todayIso } from "./i18n";
import { prefs } from "./prefs";

export const MAX_ATTACHMENT = 500 * 1024 * 1024;
const FLUSH_DEBOUNCE_MS = 250;
const FLUSH_MAX_WAIT_MS = 1200;

type BlobWaiters = Map<string, Set<() => void>>;
const blobWaiters: BlobWaiters = new Map();

/** Called when the core reports that an attachment finished downloading. */
export function notifyBlobReady(hash: string) {
  blobWaiters.get(hash)?.forEach((f) => f());
  blobWaiters.delete(hash);
  window.dispatchEvent(new CustomEvent("notes-blob-ready", { detail: hash }));
}

function waitBlob(hash: string, f: () => void) {
  if (!blobWaiters.has(hash)) blobWaiters.set(hash, new Set());
  blobWaiters.get(hash)!.add(f);
  return () => blobWaiters.get(hash)?.delete(f);
}

const isMobile = () => /android|iphone|ipad/i.test(navigator.userAgent);

/** Shows a short message at the bottom of the window (App.svelte listens). */
export function toast(text: string) {
  window.dispatchEvent(new CustomEvent("notes-toast", { detail: text }));
}

export async function openExternalUrl(url: string) {
  const trimmed = url.trim();
  if (!trimmed) return;
  const normalized = /^(https?:|mailto:|tel:)/i.test(trimmed) ? trimmed : `https://${trimmed}`;
  try {
    await openUrl(normalized);
  } catch {
    window.open(normalized, "_blank", "noopener,noreferrer");
  }
}

const icon = (paths: string, size = 15) =>
  `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;
const ICONS = {
  eye: icon('<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>'),
  eyeOff: icon(
    '<path d="M3 3l18 18"/><path d="M10.6 5.1A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3.2 4.1M6.6 6.6A17 17 0 0 0 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/>',
  ),
  copy: icon(
    '<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
  ),
  edit: icon('<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>'),
  dice: icon(
    '<rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8.5" cy="8.5" r="1"/><circle cx="15.5" cy="15.5" r="1"/><circle cx="15.5" cy="8.5" r="1"/><circle cx="8.5" cy="15.5" r="1"/>',
  ),
  calendar: icon(
    '<rect x="3" y="4" width="18" height="18" rx="2"/><line x1="16" y1="2" x2="16" y2="6"/><line x1="8" y1="2" x2="8" y2="6"/><line x1="3" y1="10" x2="21" y2="10"/>',
    12,
  ),
  externalLink: icon(
    '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
    16,
  ),
  download: icon(
    '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/>',
    16,
  ),
  trash: icon(
    '<polyline points="3 6 5 6 21 6"/><path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/><path d="M10 11v6"/><path d="M14 11v6"/><path d="M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2"/>',
    16,
  ),
  play: '<svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor"><polygon points="6 3 20 12 6 21 6 3"/></svg>',
  pause: '<svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="4" width="4" height="16"/><rect x="14" y="4" width="4" height="16"/></svg>',
};

function formatAudioTime(sec: number): string {
  if (!Number.isFinite(sec) || sec < 0) return "0:00";
  const whole = Math.floor(sec);
  const m = Math.floor(whole / 60);
  const s = String(whole % 60).padStart(2, "0");
  return `${m}:${s}`;
}

// ------------------------------------------------------------------------------ Attachment

const Attachment = Node.create<{ isVault: boolean }>({
  name: "attachment",
  group: "block",
  atom: true,
  draggable: true,
  addOptions() {
    return { isVault: false };
  },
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
    const isVault = this.options.isVault;
    return ({ node, getPos, editor }) => {
      let currentNode = node;
      const a = node.attrs as AttachmentInfo;
      const dom = document.createElement("div");
      dom.className = "attachment";
      dom.contentEditable = "false";
      let url: string | null = null;
      let audioEl: HTMLAudioElement | null = null;
      let cancelWait: (() => void) | null = null;
      let pdfOpen = false;
      let pdfTextCache: string | null | undefined = undefined;
      let pdfLoading = false;
      let currentState: "ready" | "missing" | "loading" = "loading";
      let destroyed = false;
      let imageWrapEl: HTMLDivElement | null = null;
      let imageOpenBtn: HTMLButtonElement | null = null;
      let imageDelBtn: HTMLButtonElement | null = null;
      let onDocClick: ((e: MouseEvent) => void) | null = null;

      const isImage = a.mime?.startsWith("image/");
      const isAudio = a.mime?.startsWith("audio/");
      const isPdf = !isVault && (a.mime === "application/pdf" || a.name?.toLowerCase().endsWith(".pdf"));

      const cleanupAudio = () => {
        if (audioEl) {
          audioEl.pause();
          audioEl.removeAttribute("src");
          audioEl.load();
          audioEl = null;
        }
      };

      const renderAudioCard = () => {
        if (!audioEl) return;
        currentState = "ready";
        dom.replaceChildren();

        const card = document.createElement("div");
        card.className = "audio-card";

        const playBtn = document.createElement("button");
        playBtn.type = "button";
        playBtn.className = "audio-play-btn";
        playBtn.setAttribute("aria-label", t("voice.audioPlay"));
        playBtn.innerHTML = ICONS.play;

        const mid = document.createElement("div");
        mid.className = "audio-mid";

        const titleRow = document.createElement("div");
        titleRow.className = "audio-title-row";
        const nameEl = document.createElement("span");
        nameEl.className = "audio-name";
        nameEl.textContent = a.name || t("editor.fileDefault");
        const timeEl = document.createElement("span");
        timeEl.className = "audio-time";
        timeEl.textContent = "0:00 / 0:00";
        titleRow.append(nameEl, timeEl);

        const track = document.createElement("div");
        track.className = "audio-track";
        track.setAttribute("role", "slider");
        track.tabIndex = 0;
        track.setAttribute("aria-label", t("voice.audioSeek"));
        track.setAttribute("aria-valuemin", "0");
        track.setAttribute("aria-valuemax", "100");
        track.setAttribute("aria-valuenow", "0");
        const fill = document.createElement("div");
        fill.className = "audio-fill";
        fill.style.transform = "scaleX(0)";
        track.append(fill);

        const foot = document.createElement("div");
        foot.className = "audio-foot";
        const metaLeft = document.createElement("span");
        metaLeft.className = "tabular-nums";
        metaLeft.textContent = `${formatSize(a.size)} · ${t("voice.audioFormat")}`;
        const footRight = document.createElement("span");
        footRight.className = "audio-foot-right";
        const encBadge = document.createElement("span");
        encBadge.textContent = `🔒 ${t("voice.audioEncrypted")}`;
        const exportBtn = document.createElement("button");
        exportBtn.type = "button";
        exportBtn.className = "attachment-btn audio-export-btn";
        exportBtn.textContent = isMobile() ? t("editor.fileSave") : t("editor.fileOpen");
        exportBtn.onclick = async (e) => {
          e.preventDefault();
          e.stopPropagation();
          try {
            if (isMobile()) await saveToDevice(a);
            else await api.openAttachment(a.hash, a.key, a.name);
          } catch (err) {
            window.dispatchEvent(new CustomEvent("notes-error", { detail: err }));
          }
        };
        footRight.append(encBadge, exportBtn);
        foot.append(metaLeft, footRight);

        mid.append(titleRow, track, foot);
        card.append(playBtn, mid);
        dom.append(card);

        const el = audioEl;
        const syncUi = () => {
          const dur = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : 0;
          const cur = Math.min(dur || el.currentTime, el.currentTime || 0);
          const pct = dur > 0 ? Math.min(100, Math.max(0, (cur / dur) * 100)) : 0;
          timeEl.textContent = `${formatAudioTime(cur)} / ${formatAudioTime(dur)}`;
          fill.style.transform = `scaleX(${(pct / 100).toFixed(4)})`;
          track.setAttribute("aria-valuenow", String(Math.round(pct)));
          const playing = !el.paused && !el.ended;
          playBtn.innerHTML = playing ? ICONS.pause : ICONS.play;
          playBtn.setAttribute("aria-label", playing ? t("voice.audioPause") : t("voice.audioPlay"));
        };

        el.onloadedmetadata = syncUi;
        el.ontimeupdate = syncUi;
        el.onplay = syncUi;
        el.onpause = syncUi;
        el.onended = () => {
          el.currentTime = 0;
          syncUi();
        };
        el.onerror = () => {
          toast(t("voice.audioError"));
        };

        playBtn.onclick = (e) => {
          e.preventDefault();
          e.stopPropagation();
          if (el.paused) {
            void el.play().catch(() => toast(t("voice.audioError")));
          } else {
            el.pause();
          }
        };

        const seekAt = (clientX: number) => {
          const rect = track.getBoundingClientRect();
          if (rect.width <= 0 || !Number.isFinite(el.duration) || el.duration <= 0) return;
          const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
          el.currentTime = ratio * el.duration;
          syncUi();
        };
        let scrubbing = false;
        track.onpointerdown = (e) => {
          e.preventDefault();
          e.stopPropagation();
          scrubbing = true;
          track.setPointerCapture?.(e.pointerId);
          seekAt(e.clientX);
        };
        track.onpointermove = (e) => {
          if (scrubbing) seekAt(e.clientX);
        };
        track.onpointerup = () => {
          scrubbing = false;
        };
        track.onpointercancel = () => {
          scrubbing = false;
        };
        track.onkeydown = (e) => {
          if (!Number.isFinite(el.duration) || el.duration <= 0) return;
          if (e.key === "ArrowRight") {
            e.preventDefault();
            el.currentTime = Math.min(el.duration, el.currentTime + 2);
            syncUi();
          } else if (e.key === "ArrowLeft") {
            e.preventDefault();
            el.currentTime = Math.max(0, el.currentTime - 2);
            syncUi();
          }
        };

        syncUi();
      };

      const renderCard = (state: "ready" | "missing" | "loading") => {
        currentState = state;
        dom.replaceChildren();
        const card = document.createElement("div");
        card.className = "attachment-card";
        const iconEl = document.createElement("div");
        iconEl.className = "attachment-icon";
        iconEl.textContent = (a.name.split(".").pop() || t("editor.fileWord")).slice(0, 4).toUpperCase();
        const meta = document.createElement("div");
        meta.className = "attachment-meta";
        const name = document.createElement("div");
        name.className = "attachment-name";
        name.textContent = a.name || t("editor.fileDefault");
        const sub = document.createElement("div");
        sub.className = "attachment-sub";
        sub.textContent =
          formatSize(a.size) +
          (state === "missing"
            ? ` · ${t("editor.fileMissing")}`
            : state === "loading"
              ? ` · ${t("editor.fileLoading")}`
              : "");
        meta.append(name, sub);
        card.append(iconEl, meta);

        const actions = document.createElement("div");
        actions.className = "attachment-actions";

        if (state === "ready" && isPdf) {
          const textBtn = document.createElement("button");
          textBtn.type = "button";
          textBtn.className = "attachment-btn" + (pdfOpen ? " active" : "");
          textBtn.textContent = t("editor.pdfText");
          textBtn.onclick = async (e) => {
            e.preventDefault();
            pdfOpen = !pdfOpen;
            if (pdfOpen && pdfTextCache === undefined && !pdfLoading) {
              pdfLoading = true;
              renderCard("ready");
              try {
                pdfTextCache = await api.pdfTextPreview(a.hash);
              } catch {
                pdfTextCache = null;
              } finally {
                pdfLoading = false;
              }
            }
            renderCard("ready");
          };
          actions.append(textBtn);
        }

        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "attachment-btn";
        if (state === "ready") {
          btn.textContent = isMobile() ? t("editor.fileSave") : t("editor.fileOpen");
          btn.onclick = async (e) => {
            e.preventDefault();
            try {
              if (isMobile()) await saveToDevice(a);
              else await api.openAttachment(a.hash, a.key, a.name);
            } catch (err) {
              window.dispatchEvent(new CustomEvent("notes-error", { detail: err }));
            }
          };
          actions.append(btn);
        } else if (state === "missing") {
          btn.textContent = t("editor.fileDownload");
          btn.onclick = (e) => {
            e.preventDefault();
            api.wantAttachment(a.hash);
            renderCard("loading");
            listenReady();
          };
          actions.append(btn);
        }

        if (actions.childNodes.length) card.append(actions);
        dom.append(card);

        if (state === "ready" && isPdf && pdfOpen) {
          const box = document.createElement("div");
          box.className = "attachment-pdf-text";
          if (pdfLoading) {
            box.classList.add("dim");
            box.textContent = t("editor.pdfTextLoading");
          } else if (pdfTextCache && pdfTextCache.trim()) {
            box.textContent = pdfTextCache;
          } else {
            box.classList.add("dim");
            box.textContent = t("editor.pdfNoText");
          }
          dom.append(box);
        }
      };

      const listenReady = () => {
        cancelWait?.();
        cancelWait = waitBlob(a.hash, () => load());
      };

      const load = async () => {
        const have = await api.hasAttachment(a.hash);
        if (!have) {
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
            if (destroyed) return;
            if (url) URL.revokeObjectURL(url);
            url = URL.createObjectURL(new Blob([data as BlobPart], { type: a.mime }));
            dom.replaceChildren();

            const wrap = document.createElement("div");
            wrap.className = "attachment-image-wrap";
            imageWrapEl = wrap;

            const img = document.createElement("img");
            img.src = url;
            img.alt = a.name;
            img.className = "attachment-image";

            if (!isMobile()) {
              dom.draggable = false;
              wrap.draggable = false;
              img.draggable = false;
              wrap.addEventListener("dragstart", (e) => e.preventDefault());
              img.addEventListener("dragstart", (e) => e.preventDefault());
              let dragOrigin: { id: number; x: number; y: number } | null = null;
              let dragStarted = false;
              img.addEventListener("pointerdown", (e) => {
                if (e.button !== 0) return;
                e.preventDefault();
                dragOrigin = { id: e.pointerId, x: e.clientX, y: e.clientY };
                dragStarted = false;
              });
              img.addEventListener("pointermove", (e) => {
                if (!dragOrigin || dragStarted || e.pointerId !== dragOrigin.id) return;
                if (Math.hypot(e.clientX - dragOrigin.x, e.clientY - dragOrigin.y) > 6) {
                  dragStarted = true;
                  void api.dragAttachment(a.hash, a.key, a.name).catch((err) => {
                    window.dispatchEvent(new CustomEvent("notes-error", { detail: err }));
                  });
                }
              });
              const resetDrag = () => {
                dragOrigin = null;
                dragStarted = false;
              };
              img.addEventListener("pointerup", resetDrag);
              img.addEventListener("pointercancel", resetDrag);
            }

            const actions = document.createElement("div");
            actions.className = "attachment-image-actions";

            const openBtn = document.createElement("button");
            openBtn.type = "button";
            openBtn.className = "attachment-img-btn";
            const openLabel = isMobile() ? t("editor.fileSave") : t("editor.fileOpen");
            openBtn.innerHTML = isMobile() ? ICONS.download : ICONS.externalLink;
            openBtn.title = openLabel;
            openBtn.setAttribute("aria-label", openLabel);
            openBtn.onclick = async (e) => {
              e.preventDefault();
              e.stopPropagation();
              try {
                if (isMobile()) await saveToDevice(a);
                else await api.openAttachment(a.hash, a.key, a.name);
              } catch (err) {
                window.dispatchEvent(new CustomEvent("notes-error", { detail: err }));
              }
            };
            imageOpenBtn = openBtn;
            actions.append(openBtn);

            const sep = document.createElement("span");
            sep.className = "attachment-img-sep";
            sep.setAttribute("aria-hidden", "true");
            actions.append(sep);

            const delBtn = document.createElement("button");
            delBtn.type = "button";
            delBtn.className = "attachment-img-btn danger attachment-image-del";
            const delLabel = t("editor.imageDelete");
            delBtn.innerHTML = ICONS.trash;
            delBtn.title = delLabel;
            delBtn.setAttribute("aria-label", delLabel);
            delBtn.onclick = (e) => {
              e.preventDefault();
              e.stopPropagation();
              if (!editor.isEditable) return;
              const pos = typeof getPos === "function" ? getPos() : null;
              if (typeof pos === "number") {
                editor.commands.deleteRange({ from: pos, to: pos + currentNode.nodeSize });
              }
            };
            imageDelBtn = delBtn;
            actions.append(delBtn);

            if (isMobile()) {
              wrap.addEventListener("click", (e) => {
                if ((e.target as HTMLElement | null)?.closest(".attachment-image-actions")) return;
                wrap.classList.toggle("selected");
              });
              if (!onDocClick) {
                onDocClick = (e: MouseEvent) => {
                  if (imageWrapEl && !imageWrapEl.contains(e.target as globalThis.Node)) {
                    imageWrapEl.classList.remove("selected");
                  }
                };
                document.addEventListener("click", onDocClick);
              }
            }

            wrap.append(img, actions);
            dom.append(wrap);
            currentState = "ready";
          } catch {
            if (!destroyed) renderCard("missing");
          }
        } else if (isAudio) {
          try {
            const data = await api.readAttachment(a.hash, a.key);
            if (destroyed) return;
            cleanupAudio();
            if (url) URL.revokeObjectURL(url);
            url = URL.createObjectURL(new Blob([data as BlobPart], { type: a.mime || "audio/wav" }));
            audioEl = new Audio(url);
            audioEl.preload = "metadata";
            renderAudioCard();
          } catch {
            if (!destroyed) renderCard("missing");
          }
        } else renderCard("ready");
      };

      const onPrefs = () => {
        if (isAudio && currentState === "ready" && audioEl) renderAudioCard();
        else if (isImage && currentState === "ready") {
          if (imageOpenBtn) {
            const openLabel = isMobile() ? t("editor.fileSave") : t("editor.fileOpen");
            imageOpenBtn.title = openLabel;
            imageOpenBtn.setAttribute("aria-label", openLabel);
          }
          if (imageDelBtn) {
            const delLabel = t("editor.imageDelete");
            imageDelBtn.title = delLabel;
            imageDelBtn.setAttribute("aria-label", delLabel);
          }
        } else renderCard(currentState);
      };
      window.addEventListener("notes-prefs-changed", onPrefs);

      renderCard("loading");
      load();
      return {
        dom,
        ignoreMutation: () => true,
        stopEvent: (e: Event) => {
          const target = e.target as HTMLElement | null;
          if (!isMobile() && e.type === "dragstart" && Boolean(target?.closest(".attachment-image-wrap"))) {
            return true;
          }
          return (
            (e.type === "click" || e.type === "mousedown" || e.type === "pointerdown") &&
            Boolean(target?.closest("button, a, .attachment-pdf-text, .audio-track, .attachment-image-actions"))
          );
        },
        update(updatedNode) {
          if (updatedNode.type !== node.type) return false;
          const next = updatedNode.attrs as AttachmentInfo;
          if (
            next.hash !== a.hash ||
            next.key !== a.key ||
            next.name !== a.name ||
            next.mime !== a.mime ||
            next.size !== a.size
          ) {
            return false;
          }
          currentNode = updatedNode;
          return true;
        },
        destroy() {
          destroyed = true;
          cancelWait?.();
          cleanupAudio();
          if (onDocClick) {
            document.removeEventListener("click", onDocClick);
            onDocClick = null;
          }
          imageWrapEl = null;
          imageOpenBtn = null;
          imageDelBtn = null;
          window.removeEventListener("notes-prefs-changed", onPrefs);
          if (url) URL.revokeObjectURL(url);
        },
      };
    };
  },
});

// ------------------------------------------------------------------------------ Secret (Vault)

function generatePassword(len = 20): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789-_!@#%*+=?";
  const out: string[] = [];
  const buf = new Uint32Array(len * 2);
  while (out.length < len) {
    crypto.getRandomValues(buf);
    for (const v of buf) {
      if (v < Math.floor(0x1_0000_0000 / chars.length) * chars.length && out.length < len)
        out.push(chars[v % chars.length]);
    }
  }
  return out.join("");
}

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
        dom.replaceChildren();
        if (editing) {
          dom.classList.add("editing");
          const label = document.createElement("input");
          label.className = "secret-input secret-label-input";
          label.placeholder = t("editor.secretLabelPh");
          label.value = attrs.label;
          const value = document.createElement("input");
          value.className = "secret-input";
          value.type = revealed ? "text" : "password";
          value.placeholder = t("editor.secretValuePh");
          value.value = attrs.value;
          value.autocomplete = "off";
          value.spellcheck = false;
          const done = document.createElement("button");
          done.type = "button";
          done.className = "secret-done";
          done.textContent = t("common.done");
          const commit = () => {
            editing = false;
            revealed = false;
            attrs = { label: label.value.trim() || t("editor.secretDefault"), value: value.value };
            save(attrs.label, attrs.value);
            render();
          };
          done.onclick = (e) => {
            e.preventDefault();
            commit();
          };
          for (const inp of [label, value])
            inp.onkeydown = (e) => {
              if (e.key === "Enter" && !e.isComposing && e.keyCode !== 229) {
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
            button(revealed ? ICONS.eyeOff : ICONS.eye, revealed ? t("editor.secretHide") : t("editor.secretShow"), () => {
              revealed = !revealed;
              value.type = revealed ? "text" : "password";
            }),
            button(ICONS.dice, t("editor.secretGen"), () => {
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
        label.textContent = attrs.label || t("editor.secretDefault");
        const value = document.createElement("div");
        value.className = "secret-value";
        value.textContent = revealed ? attrs.value : attrs.value ? "••••••••••" : "—";
        if (revealed) value.classList.add("revealed");
        const actions = document.createElement("div");
        actions.className = "secret-actions";
        actions.append(
          button(revealed ? ICONS.eyeOff : ICONS.eye, revealed ? t("editor.secretHide") : t("editor.secretShow"), () => {
            revealed = !revealed;
            render();
          }),
          button(ICONS.copy, t("editor.secretCopy"), async () => {
            try {
              await api.copySecret(attrs.value);
              toast(t("editor.secretCopiedToast"));
            } catch (e) {
              toast(String(e));
            }
          }),
        );
        if (editor.isEditable)
          actions.append(
            button(ICONS.edit, t("editor.secretEdit"), () => {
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
      const onPrefs = () => {
        if (!editing) render();
      };
      window.addEventListener("notes-prefs-changed", onPrefs);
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
          window.removeEventListener("notes-prefs-changed", onPrefs);
        },
      };
    };
  },
});

export function insertSecret(editor: Editor) {
  editor.chain().focus().insertContent({ type: "secret", attrs: { label: "", value: "" } }).run();
}

// ------------------------------------------------------------------------------ TaskItem with due date

let activeDuePopover: { anchorBtn: HTMLButtonElement; close: (restoreFocus?: boolean) => void } | null = null;

function openDuePopover(
  dueBtn: HTMLButtonElement,
  editor: Editor,
  getPos: () => number | undefined,
) {
  if (activeDuePopover?.anchorBtn === dueBtn) {
    activeDuePopover.close(true);
    return;
  }
  activeDuePopover?.close(false);

  const initialPos = getPos();
  if (typeof initialPos !== "number") return;
  const initialNode = editor.state.doc.nodeAt(initialPos);
  if (!initialNode) return;
  const currentDue = (initialNode.attrs.due as string | null) || null;

  const popover = document.createElement("div");
  popover.className = "editor-due-popover";
  popover.setAttribute("role", "dialog");
  popover.setAttribute("aria-label", t("tasks.setDue"));

  const applyDue = (nextDue: string | null) => {
    if (editor.isEditable) {
      const pos = getPos();
      if (typeof pos === "number") {
        const n = editor.state.doc.nodeAt(pos);
        if (n) {
          editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, { ...n.attrs, due: nextDue }));
        }
      }
    }
    close(true);
  };

  const presets: { label: string; value: string | null }[] = [
    { label: t("tasks.today"), value: todayIso(0) },
    { label: t("tasks.tomorrow"), value: todayIso(1) },
    { label: t("tasks.in3Days"), value: todayIso(3) },
    { label: t("editor.dueNone"), value: null },
  ];

  for (const opt of presets) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "editor-due-opt" + (currentDue === opt.value ? " active" : "");
    btn.textContent = opt.label;
    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      applyDue(opt.value);
    });
    popover.append(btn);
  }

  const sep = document.createElement("div");
  sep.className = "editor-due-sep";
  popover.append(sep);

  const cal = buildMiniCalendarDom(currentDue, (iso) => applyDue(iso));
  popover.append(cal);

  document.body.append(popover);

  const rect = dueBtn.getBoundingClientRect();
  const popW = popover.offsetWidth;
  const popH = popover.offsetHeight;
  const vv = window.visualViewport;
  const vvW = vv?.width ?? window.innerWidth;
  const vvH = vv?.height ?? window.innerHeight;
  const vvLeft = vv?.offsetLeft ?? 0;
  const vvTop = vv?.offsetTop ?? 0;
  const pad = 12;
  const minLeft = vvLeft + pad;
  const maxLeft = Math.max(minLeft, vvLeft + vvW - popW - pad);
  const left = Math.max(minLeft, Math.min(rect.right - popW, maxLeft));
  const fitsBelow = rect.bottom + 4 + popH <= vvTop + vvH - pad;
  const fitsAbove = rect.top - 4 - popH >= vvTop + pad;
  const rawTop = fitsBelow || !fitsAbove ? rect.bottom + 4 : rect.top - popH - 4;
  const maxTop = Math.max(vvTop + pad, vvTop + vvH - popH - pad);
  const top = Math.max(vvTop + pad, Math.min(rawTop, maxTop));
  popover.style.left = `${Math.round(left)}px`;
  popover.style.top = `${Math.round(top)}px`;

  const firstBtn = popover.querySelector("button");
  if (firstBtn instanceof HTMLButtonElement) firstBtn.focus();

  const onPointerDown = (e: PointerEvent) => {
    const target = e.target as globalThis.Node | null;
    if (target && (popover.contains(target) || dueBtn.contains(target))) return;
    close(false);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close(true);
    }
  };
  const onScroll = (e: Event) => {
    const target = e.target;
    if (target instanceof globalThis.Node && popover.contains(target)) return;
    if (target === document || (target instanceof globalThis.Node && target.contains(dueBtn))) {
      close(false);
    }
  };
  const onResize = () => close(false);

  document.addEventListener("pointerdown", onPointerDown, true);
  document.addEventListener("keydown", onKeyDown, true);
  window.addEventListener("scroll", onScroll, true);
  window.addEventListener("resize", onResize);
  window.visualViewport?.addEventListener("resize", onResize);

  let closed = false;
  function close(restoreFocus = true) {
    if (closed) return;
    closed = true;
    popover.remove();
    document.removeEventListener("pointerdown", onPointerDown, true);
    document.removeEventListener("keydown", onKeyDown, true);
    window.removeEventListener("scroll", onScroll, true);
    window.removeEventListener("resize", onResize);
    window.visualViewport?.removeEventListener("resize", onResize);
    if (activeDuePopover?.anchorBtn === dueBtn) activeDuePopover = null;
    if (restoreFocus && dueBtn.isConnected) dueBtn.focus();
  }

  activeDuePopover = { anchorBtn: dueBtn, close };
}

const TASK_MOVE_DELAY_MS = 240;
const TASK_FLIP_MS = 280;
const TASK_FLIP_EASING = "cubic-bezier(0.23, 1, 0.32, 1)";

type PendingTaskMove = {
  pos: number;
  expectedChecked: boolean;
  timer: ReturnType<typeof setTimeout>;
};

type PendingTaskMoves = {
  entries: PendingTaskMove[];
  onTransaction: (payload: { transaction: { docChanged: boolean; mapping: { mapResult: (pos: number, assoc?: number) => { pos: number; deleted: boolean } } } }) => void;
  onDestroy: () => void;
};

const pendingTaskMovesByEditor = new WeakMap<Editor, PendingTaskMoves>();
const taskFlipTimers = new WeakMap<HTMLElement, ReturnType<typeof setTimeout>>();

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true
  );
}

function getPendingTaskMoves(editor: Editor): PendingTaskMoves {
  let state = pendingTaskMovesByEditor.get(editor);
  if (state) return state;

  const entries: PendingTaskMove[] = [];
  const onTransaction: PendingTaskMoves["onTransaction"] = ({ transaction }) => {
    if (!transaction.docChanged || entries.length === 0) return;
    for (let i = entries.length - 1; i >= 0; i--) {
      const entry = entries[i];
      const mapped = transaction.mapping.mapResult(entry.pos, 1);
      if (mapped.deleted) {
        clearTimeout(entry.timer);
        entries.splice(i, 1);
      } else {
        entry.pos = mapped.pos;
      }
    }
  };
  const onDestroy = () => {
    for (const entry of entries) clearTimeout(entry.timer);
    entries.length = 0;
    editor.off("transaction", onTransaction);
    editor.off("destroy", onDestroy);
    pendingTaskMovesByEditor.delete(editor);
  };

  state = { entries, onTransaction, onDestroy };
  editor.on("transaction", onTransaction);
  editor.on("destroy", onDestroy);
  pendingTaskMovesByEditor.set(editor, state);
  return state;
}

function canToggleTask(editor: Editor): boolean {
  return editor.isEditable || editor.view.dom.dataset.checkOnly === "true";
}

function scheduleTaskMove(editor: Editor, pos: number, expectedChecked: boolean) {
  if (editor.isDestroyed || !canToggleTask(editor)) return;
  const state = getPendingTaskMoves(editor);
  for (let i = state.entries.length - 1; i >= 0; i--) {
    if (state.entries[i].pos === pos) {
      clearTimeout(state.entries[i].timer);
      state.entries.splice(i, 1);
    }
  }
  const entry: PendingTaskMove = {
    pos,
    expectedChecked,
    timer: setTimeout(() => {
      const idx = state.entries.indexOf(entry);
      if (idx !== -1) state.entries.splice(idx, 1);
      moveTaskItemInList(editor, entry.pos, entry.expectedChecked);
    }, TASK_MOVE_DELAY_MS),
  };
  state.entries.push(entry);
}

function clearTaskFlipStyles(li: HTMLElement) {
  li.style.transition = "";
  li.style.transform = "";
  li.style.willChange = "";
  li.style.position = "";
  li.style.zIndex = "";
}

function animateTaskListFlip(
  ul: HTMLElement,
  oldTops: number[],
  itemIndex: number,
  targetIndex: number,
) {
  const count = ul.children.length;
  if (!ul.isConnected || count !== oldTops.length) return;

  const animated: HTMLElement[] = [];
  for (let newIdx = 0; newIdx < count; newIdx++) {
    let oldIdx = newIdx;
    if (newIdx === targetIndex) {
      oldIdx = itemIndex;
    } else if (itemIndex < targetIndex && newIdx >= itemIndex && newIdx < targetIndex) {
      oldIdx = newIdx + 1;
    } else if (itemIndex > targetIndex && newIdx > targetIndex && newIdx <= itemIndex) {
      oldIdx = newIdx - 1;
    }
    if (oldIdx === newIdx) continue;

    const li = ul.children[newIdx] as HTMLElement;
    const rect = li.getBoundingClientRect();
    if (rect.height === 0 || (oldTops[oldIdx] === 0 && rect.top > 0)) continue;
    const dy = oldTops[oldIdx] - rect.top;
    if (Math.abs(dy) < 1) continue;

    const prevTimer = taskFlipTimers.get(li);
    if (prevTimer !== undefined) {
      clearTimeout(prevTimer);
      taskFlipTimers.delete(li);
    }
    li.style.transition = "none";
    li.style.transform = `translate3d(0, ${dy}px, 0)`;
    li.style.willChange = "transform";
    if (newIdx === targetIndex) {
      li.style.position = "relative";
      li.style.zIndex = "2";
    }
    animated.push(li);
  }
  if (animated.length === 0) return;

  void ul.offsetHeight;
  for (const li of animated) {
    li.style.transition = `transform ${TASK_FLIP_MS}ms ${TASK_FLIP_EASING}`;
    li.style.transform = "translate3d(0, 0, 0)";
    const timer = setTimeout(() => {
      taskFlipTimers.delete(li);
      clearTaskFlipStyles(li);
    }, TASK_FLIP_MS + 20);
    taskFlipTimers.set(li, timer);
  }
}

function findTaskListElement(editor: Editor, listPos: number, itemPos?: number): HTMLElement | null {
  const dom = editor.view.nodeDOM(listPos);
  if (dom instanceof HTMLElement && dom.matches('ul[data-type="taskList"]')) return dom;
  if (typeof itemPos === "number") {
    const itemDom = editor.view.nodeDOM(itemPos);
    if (itemDom instanceof HTMLElement) {
      return itemDom.closest('ul[data-type="taskList"]');
    }
  }
  return null;
}

function moveTaskItemInList(editor: Editor, itemPos: number, expectedChecked: boolean) {
  if (editor.isDestroyed || !canToggleTask(editor)) return;
  const doc = editor.state.doc;
  if (itemPos < 0 || itemPos >= doc.content.size) return;
  const itemNode = doc.nodeAt(itemPos);
  if (!itemNode || itemNode.type.name !== "taskItem") return;
  if (Boolean(itemNode.attrs.checked) !== expectedChecked) return;

  const $pos = doc.resolve(itemPos);
  if ($pos.parent.type.name !== "taskList" || $pos.depth < 1) return;

  const listDepth = $pos.depth;
  const container = $pos.node(listDepth - 1);
  const containerStart = $pos.start(listDepth - 1);
  const listIdx = $pos.index(listDepth - 1);

  // Merge immediately adjacent taskList siblings (no text/paragraph between them)
  // so an invisible split between two <ul> nodes never traps items in the middle.
  let startListIdx = listIdx;
  while (startListIdx > 0 && container.child(startListIdx - 1).type.name === "taskList") {
    startListIdx--;
  }
  let endListIdx = listIdx;
  while (
    endListIdx < container.childCount - 1 &&
    container.child(endListIdx + 1).type.name === "taskList"
  ) {
    endListIdx++;
  }

  const listPositions: number[] = [];
  const listNodes: PMNode[] = [];
  let cursor = containerStart;
  for (let i = 0; i <= endListIdx; i++) {
    const child = container.child(i);
    if (i >= startListIdx) {
      listPositions.push(cursor);
      listNodes.push(child);
    }
    cursor += child.nodeSize;
  }

  let totalItems = 0;
  let itemGlobalIdx = 0;
  let oldTops: number[] | null = !prefersReducedMotion() ? [] : null;
  for (let k = 0; k < listNodes.length; k++) {
    const ln = listNodes[k];
    if (startListIdx + k === listIdx) {
      itemGlobalIdx = totalItems + $pos.index();
    }
    totalItems += ln.childCount;
    if (oldTops) {
      const ul = findTaskListElement(
        editor,
        listPositions[k],
        startListIdx + k === listIdx ? itemPos : undefined,
      );
      if (!ul || ul.children.length !== ln.childCount) {
        oldTops = null;
      } else {
        for (const el of Array.from(ul.children)) {
          oldTops.push(el.getBoundingClientRect().top);
        }
      }
    }
  }
  if (totalItems <= 1) return;

  const tr = editor.state.tr;
  let joinedAny = false;
  for (let k = listPositions.length - 1; k > 0; k--) {
    const boundaryPos = listPositions[k];
    if (canJoin(tr.doc, boundaryPos)) {
      tr.join(boundaryPos);
      joinedAny = true;
    }
  }

  const mappedItemPos = tr.mapping.map(itemPos, 1);
  const mergedItemNode = tr.doc.nodeAt(mappedItemPos);
  if (
    !mergedItemNode ||
    mergedItemNode.type.name !== "taskItem" ||
    Boolean(mergedItemNode.attrs.checked) !== expectedChecked
  ) {
    if (tr.docChanged) editor.view.dispatch(tr);
    return;
  }

  const $mPos = tr.doc.resolve(mappedItemPos);
  if ($mPos.parent.type.name !== "taskList") {
    if (tr.docChanged) editor.view.dispatch(tr);
    return;
  }
  const listNode = $mPos.parent;
  const childCount = listNode.childCount;
  const itemIndex = $mPos.index();

  let targetIndex = -1;
  let insertTargetPos = -1;
  let mapAssoc = 1;

  if (expectedChecked) {
    if (itemIndex === childCount - 1) {
      if (tr.docChanged) editor.view.dispatch(tr);
      return;
    }
    targetIndex = childCount - 1;
    insertTargetPos = $mPos.end();
    mapAssoc = 1;
  } else {
    let firstCheckedIdx = -1;
    let firstCheckedPos = -1;
    let curPos = $mPos.start();
    for (let i = 0; i < childCount; i++) {
      const child = listNode.child(i);
      if (i !== itemIndex && Boolean(child.attrs.checked)) {
        firstCheckedIdx = i;
        firstCheckedPos = curPos;
        break;
      }
      curPos += child.nodeSize;
    }
    if (firstCheckedIdx === -1 || itemIndex < firstCheckedIdx) {
      if (tr.docChanged) editor.view.dispatch(tr);
      return;
    }
    targetIndex = firstCheckedIdx;
    insertTargetPos = firstCheckedPos;
    mapAssoc = -1;
  }

  const itemFrom = mappedItemPos;
  const itemTo = mappedItemPos + mergedItemNode.nodeSize;
  tr.delete(itemFrom, itemTo);
  const insertPos = tr.mapping.map(insertTargetPos, mapAssoc);
  tr.insert(insertPos, mergedItemNode);

  const firstListPos = listPositions[0];
  const fromFlipIdx = joinedAny || listNodes.length === 1 ? itemGlobalIdx : itemIndex;
  const canFlip = Boolean(oldTops && oldTops.length === childCount);

  editor.view.dispatch(tr);

  if (canFlip && oldTops) {
    const survivingUl = findTaskListElement(editor, firstListPos, insertPos);
    if (survivingUl) {
      animateTaskListFlip(survivingUl, oldTops, fromFlipIdx, targetIndex);
    }
  }
}

const TaskItemWithDue = TaskItem.extend<TaskItemOptions & { isVault: boolean }>({
  addOptions() {
    const parent = this.parent?.();
    return {
      nested: parent?.nested ?? true,
      HTMLAttributes: parent?.HTMLAttributes ?? {},
      taskListTypeName: parent?.taskListTypeName ?? "taskList",
      a11y: parent?.a11y,
      isVault: false,
    };
  },
  addAttributes() {
    return {
      ...this.parent?.(),
      due: {
        default: null,
        keepOnSplit: false,
        parseHTML: (element) => element.getAttribute("data-due") || null,
        renderHTML: (attributes) => (attributes.due ? { "data-due": attributes.due } : {}),
      },
    };
  },
  addNodeView() {
    const isVault = this.options.isVault;
    return ({ node, HTMLAttributes, getPos, editor }) => {
      let currentNode = node;
      const listItem = document.createElement("li");
      const checkboxWrapper = document.createElement("label");
      const checkbox = document.createElement("input");
      const content = document.createElement("div");
      content.className = "task-content";

      const updateA11Y = (n: PMNode) => {
        const text = n.textContent.trim();
        const label = text ? t("editor.taskCheckbox", { text }) : t("editor.taskCheckboxEmpty");
        checkbox.setAttribute("aria-label", label);
      };
      updateA11Y(node);

      checkboxWrapper.contentEditable = "false";
      const cbStyle = checkboxWrapper.style as CSSStyleDeclaration & { webkitUserSelect?: string };
      cbStyle.userSelect = "none";
      cbStyle.webkitUserSelect = "none";
      const toggleChecked = (checked: boolean) => {
        if (!canToggleTask(editor) || typeof getPos !== "function") return;
        editor
          .chain()
          .command(({ tr }) => {
            const position = getPos();
            if (typeof position !== "number") return false;
            const n = tr.doc.nodeAt(position);
            if (!n) return false;
            tr.setNodeMarkup(position, undefined, { ...n.attrs, checked });
            return true;
          })
          .run();
        if (prefs.moveCompletedTasks) {
          const pos = getPos();
          if (typeof pos === "number") scheduleTaskMove(editor, pos, checked);
        }
      };

      checkbox.type = "checkbox";
      checkbox.addEventListener("mousedown", (event) => event.preventDefault());
      checkbox.addEventListener("change", (event) => {
        if (!canToggleTask(editor)) {
          checkbox.checked = !checkbox.checked;
          return;
        }
        const checked = (event.target as HTMLInputElement).checked;
        toggleChecked(checked);
      });
      listItem.addEventListener("click", (event) => {
        if (editor.view.dom.dataset.checkOnly !== "true") return;
        const target = event.target as HTMLElement | null;
        if (!target) return;
        if (checkboxWrapper.contains(target) || (dueBtn && dueBtn.contains(target)) || target.closest("a")) {
          return;
        }
        event.preventDefault();
        event.stopPropagation();
        toggleChecked(!Boolean(currentNode.attrs.checked));
      });

      let dueBtn: HTMLButtonElement | null = null;
      let lastDueKey = "";
      const renderDueBtn = (n: PMNode) => {
        if (!dueBtn) return;
        const due = (n.attrs.due as string | null) || null;
        const checked = Boolean(n.attrs.checked);
        const editable = editor.isEditable;
        const today = todayIso();
        const key = `${due ?? ""}|${checked ? 1 : 0}|${editable ? 1 : 0}|${today}`;
        if (key === lastDueKey) return;
        lastDueKey = key;
        dueBtn.className = "task-due-btn";
        if (!due) {
          dueBtn.classList.add("empty");
          dueBtn.innerHTML = ICONS.calendar;
          dueBtn.title = t("editor.taskDueAdd");
        } else {
          if (checked) dueBtn.classList.add("done");
          else if (due < today) dueBtn.classList.add("overdue");
          else if (due === today) dueBtn.classList.add("today");
          dueBtn.textContent = formatDueDate(due);
          dueBtn.title = t("editor.taskDueCycle");
        }
        dueBtn.disabled = !editable;
      };

      if (!isVault) {
        dueBtn = document.createElement("button");
        dueBtn.type = "button";
        dueBtn.contentEditable = "false";
        dueBtn.addEventListener("mousedown", (e) => e.preventDefault());
        dueBtn.addEventListener("click", (e) => {
          e.preventDefault();
          e.stopPropagation();
          if (!editor.isEditable || typeof getPos !== "function") return;
          openDuePopover(dueBtn!, editor, getPos);
        });
      }

      Object.entries(this.options.HTMLAttributes).forEach(([key, value]) => {
        listItem.setAttribute(key, String(value));
      });
      listItem.dataset.type = "taskItem";
      listItem.dataset.checked = String(node.attrs.checked);
      if (node.attrs.due) listItem.dataset.due = String(node.attrs.due);
      checkbox.checked = Boolean(node.attrs.checked);
      checkboxWrapper.append(checkbox);
      listItem.append(checkboxWrapper, content);
      if (dueBtn) {
        renderDueBtn(node);
        listItem.append(dueBtn);
      }

      Object.entries(HTMLAttributes).forEach(([key, value]) => {
        if (value !== null && value !== undefined) listItem.setAttribute(key, String(value));
      });
      let prevRenderedAttributeKeys = new Set(Object.keys(HTMLAttributes));

      const onPrefs = () => {
        updateA11Y(currentNode);
        lastDueKey = "";
        renderDueBtn(currentNode);
      };
      window.addEventListener("notes-prefs-changed", onPrefs);

      return {
        dom: listItem,
        contentDOM: content,
        ignoreMutation: (m) => {
          if (m.target === listItem && m.type === "attributes") return true;
          if (checkboxWrapper.contains(m.target) || (dueBtn && dueBtn.contains(m.target))) return true;
          return false;
        },
        stopEvent: (e) => Boolean(dueBtn && dueBtn.contains(e.target as globalThis.Node)),
        update: (updatedNode) => {
          if (updatedNode.type !== this.type) return false;
          currentNode = updatedNode;
          listItem.dataset.type = "taskItem";
          listItem.dataset.checked = String(updatedNode.attrs.checked);
          if (updatedNode.attrs.due) listItem.dataset.due = String(updatedNode.attrs.due);
          else listItem.removeAttribute("data-due");
          checkbox.checked = Boolean(updatedNode.attrs.checked);
          updateA11Y(updatedNode);
          renderDueBtn(updatedNode);

          const extensionAttributes = editor.extensionManager.attributes;
          const newHTMLAttributes = getRenderedAttributes(updatedNode, extensionAttributes);
          const newKeys = new Set(Object.keys(newHTMLAttributes));
          const staticAttrs = this.options.HTMLAttributes as Record<string, string>;
          prevRenderedAttributeKeys.forEach((key) => {
            if (!newKeys.has(key)) {
              if (key in staticAttrs) listItem.setAttribute(key, staticAttrs[key]);
              else listItem.removeAttribute(key);
            }
          });
          Object.entries(newHTMLAttributes).forEach(([key, value]) => {
            if (value === null || value === undefined) {
              if (key in staticAttrs) listItem.setAttribute(key, staticAttrs[key]);
              else listItem.removeAttribute(key);
            } else listItem.setAttribute(key, String(value));
          });
          prevRenderedAttributeKeys = newKeys;
          return true;
        },
        destroy() {
          if (dueBtn && activeDuePopover?.anchorBtn === dueBtn) activeDuePopover.close(false);
          window.removeEventListener("notes-prefs-changed", onPrefs);
        },
      };
    };
  },
});

// ------------------------------------------------------------------------------ CodeBlock + Syntax Highlighting

const CODE_LANGUAGES = [
  { id: "", labelKey: "editor.codePlain" as const },
  { id: "javascript", label: "JavaScript / TS" },
  { id: "rust", label: "Rust" },
  { id: "python", label: "Python" },
  { id: "bash", label: "Bash / Shell" },
  { id: "json", label: "JSON" },
  { id: "sql", label: "SQL" },
  { id: "html", label: "HTML / XML" },
  { id: "css", label: "CSS" },
];

function normalizeLang(raw: string | null | undefined): string {
  const l = (raw || "").toLowerCase().trim();
  if (["js", "jsx", "ts", "tsx", "javascript", "typescript", "mjs", "cjs"].includes(l)) return "javascript";
  if (["rs", "rust"].includes(l)) return "rust";
  if (["py", "python"].includes(l)) return "python";
  if (["sh", "bash", "zsh", "shell"].includes(l)) return "bash";
  if (["json", "jsonc"].includes(l)) return "json";
  if (["sql", "sqlite", "postgres"].includes(l)) return "sql";
  if (["html", "xml", "svg", "svelte", "vue"].includes(l)) return "html";
  if (["css", "scss"].includes(l)) return "css";
  return l;
}

const KEYWORDS: Record<string, Set<string>> = {
  javascript: new Set([
    "async", "await", "break", "case", "catch", "class", "const", "continue", "debugger", "default",
    "delete", "do", "else", "export", "extends", "false", "finally", "for", "from", "function", "if",
    "import", "in", "instanceof", "interface", "let", "new", "null", "of", "return", "static", "super",
    "switch", "this", "throw", "true", "try", "type", "typeof", "undefined", "var", "void", "while", "yield",
  ]),
  rust: new Set([
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while",
  ]),
  python: new Set([
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in",
    "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield",
  ]),
  bash: new Set([
    "case", "do", "done", "elif", "else", "esac", "export", "fi", "for", "function", "if", "in",
    "local", "readonly", "return", "select", "then", "until", "while", "true", "false",
  ]),
  json: new Set(["true", "false", "null"]),
  sql: new Set([
    "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE",
    "TABLE", "ALTER", "DROP", "INDEX", "ON", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "GROUP",
    "BY", "ORDER", "ASC", "DESC", "LIMIT", "OFFSET", "AS", "AND", "OR", "NOT", "NULL", "IS", "IN",
    "PRIMARY", "KEY", "UNIQUE", "DEFAULT", "IF", "EXISTS", "BEGIN", "COMMIT", "PRAGMA",
    "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create",
    "table", "alter", "drop", "index", "on", "join", "left", "right", "inner", "outer", "group",
    "by", "order", "asc", "desc", "limit", "offset", "as", "and", "or", "not", "null", "is", "in",
    "primary", "key", "unique", "default", "if", "exists", "begin", "commit", "pragma",
  ]),
  css: new Set([
    "important", "from", "to", "media", "supports", "keyframes", "import", "var", "calc",
    "flex", "grid", "none", "auto", "inherit", "solid", "absolute", "relative", "fixed",
  ]),
};

function buildTokenPattern(lang: string): RegExp | null {
  switch (lang) {
    case "javascript":
    case "rust":
      return /(\/\/[^\n]*|\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`)|\b(0x[0-9a-fA-F_]+|\d[\d_]*(?:\.\d[\d_]*)?)\b|\b([A-Z][A-Za-z0-9_]*)\b|\b([a-zA-Z_][A-Za-z0-9_]*)(?=\s*[!(])/g;
    case "python":
    case "bash":
      return /(#[^\n]*)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|\b(\d+(?:\.\d+)?)\b|\b([A-Z][A-Za-z0-9_]*)\b|\b([a-zA-Z_][A-Za-z0-9_]*)(?=\s*\()/g;
    case "json":
      return /("(?:\\.|[^"\\])*")(\s*:)?|\b(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)\b|\b(true|false|null)\b/g;
    case "sql":
      return /(--[^\n]*|\/\*[\s\S]*?\*\/)|('(?:''|[^'])*')|\b(\d+(?:\.\d+)?)\b|\b([a-zA-Z_][a-zA-Z0-9_]*)\b/g;
    case "html":
      return /(<!--[\s\S]*?-->)|("(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')|(<\/?[A-Za-z][A-Za-z0-9-]*)|(\s[a-zA-Z_:.-]+)(?==)/g;
    case "css":
      return /(\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|(#(?:[0-9a-fA-F]{3,8})\b|\b\d+(?:\.\d+)?(?:px|em|rem|%|vh|vw|s|ms)?\b)|(@[a-zA-Z-]+|[.#][a-zA-Z_-][a-zA-Z0-9_-]*)|([a-zA-Z-]+)(?=\s*:)/g;
    default:
      return null;
  }
}

function isCallAhead(text: string, idx: number, allowBang: boolean): boolean {
  const len = text.length;
  let i = idx;
  while (i < len) {
    const ch = text.charCodeAt(i);
    if (ch === 32 || ch === 9 || ch === 10 || ch === 13) {
      i++;
      continue;
    }
    if (ch === 40) return true;
    if (allowBang && ch === 33) {
      i++;
      while (i < len) {
        const c2 = text.charCodeAt(i);
        if (c2 === 32 || c2 === 9 || c2 === 10 || c2 === 13) {
          i++;
          continue;
        }
        return c2 === 40;
      }
      return false;
    }
    return false;
  }
  return false;
}

function decorateCodeBlock(node: PMNode, pos: number, out: Decoration[]) {
  const lang = normalizeLang(node.attrs.language as string | null);
  const text = node.textContent;
  if (!lang || !text) return;

  const pat = buildTokenPattern(lang);
  const kw = KEYWORDS[lang];
  const base = pos + 1;

  if (!pat) return;

  if (lang === "javascript" || lang === "rust" || lang === "python" || lang === "bash") {
    // Also highlight plain identifiers if they are keywords
    const combined =
      lang === "python" || lang === "bash"
        ? /(#[^\n]*)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*')|\b(\d+(?:\.\d+)?)\b|\b([A-Za-z_][A-Za-z0-9_]*)\b/g
        : /(\/\/[^\n]*|\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`)|\b(0x[0-9a-fA-F_]+|\d[\d_]*(?:\.\d[\d_]*)?)\b|\b([A-Za-z_][A-Za-z0-9_]*)\b/g;
    let m: RegExpExecArray | null;
    while ((m = combined.exec(text)) !== null) {
      const start = m.index;
      const end = start + m[0].length;
      if (m[1]) out.push(Decoration.inline(base + start, base + end, { class: "tok-cmt" }));
      else if (m[2]) out.push(Decoration.inline(base + start, base + end, { class: "tok-str" }));
      else if (m[3]) out.push(Decoration.inline(base + start, base + end, { class: "tok-num" }));
      else if (m[4]) {
        const word = m[4];
        if (kw?.has(word)) {
          out.push(Decoration.inline(base + start, base + end, { class: "tok-kw" }));
        } else if (/^[A-Z]/.test(word)) {
          out.push(Decoration.inline(base + start, base + end, { class: "tok-type" }));
        } else if (isCallAhead(text, end, lang === "rust")) {
          out.push(Decoration.inline(base + start, base + end, { class: "tok-fn" }));
        }
      }
    }
    return;
  }

  let m: RegExpExecArray | null;
  while ((m = pat.exec(text)) !== null) {
    const start = m.index;
    const end = start + m[0].length;
    if (lang === "json") {
      if (m[1]) {
        const strEnd = start + m[1].length;
        out.push(Decoration.inline(base + start, base + strEnd, { class: m[2] ? "tok-fn" : "tok-str" }));
      } else if (m[3]) out.push(Decoration.inline(base + start, base + end, { class: "tok-num" }));
      else if (m[4]) out.push(Decoration.inline(base + start, base + end, { class: "tok-kw" }));
    } else if (lang === "sql") {
      if (m[1]) out.push(Decoration.inline(base + start, base + end, { class: "tok-cmt" }));
      else if (m[2]) out.push(Decoration.inline(base + start, base + end, { class: "tok-str" }));
      else if (m[3]) out.push(Decoration.inline(base + start, base + end, { class: "tok-num" }));
      else if (m[4] && kw?.has(m[4])) out.push(Decoration.inline(base + start, base + end, { class: "tok-kw" }));
    } else if (lang === "html") {
      if (m[1]) out.push(Decoration.inline(base + start, base + end, { class: "tok-cmt" }));
      else if (m[2]) out.push(Decoration.inline(base + start, base + end, { class: "tok-str" }));
      else if (m[3]) out.push(Decoration.inline(base + start, base + end, { class: "tok-kw" }));
      else if (m[4]) out.push(Decoration.inline(base + start, base + end, { class: "tok-fn" }));
    } else if (lang === "css") {
      if (m[1]) out.push(Decoration.inline(base + start, base + end, { class: "tok-cmt" }));
      else if (m[2]) out.push(Decoration.inline(base + start, base + end, { class: "tok-str" }));
      else if (m[3]) out.push(Decoration.inline(base + start, base + end, { class: "tok-num" }));
      else if (m[4]) out.push(Decoration.inline(base + start, base + end, { class: "tok-kw" }));
      else if (m[5]) out.push(Decoration.inline(base + start, base + end, { class: "tok-fn" }));
    }
  }
}

function buildCodeDecorations(doc: PMNode): DecorationSet {
  const decos: Decoration[] = [];
  doc.descendants((node, pos) => {
    if (node.type.name === "codeBlock") {
      decorateCodeBlock(node, pos, decos);
      return false;
    }
    if (node.isTextblock) return false;
    return true;
  });
  return decos.length === 0 ? DecorationSet.empty : DecorationSet.create(doc, decos);
}

const codeHighlightKey = new PluginKey<DecorationSet>("codeHighlight");
const codeHighlightPlugin = new Plugin<DecorationSet>({
  key: codeHighlightKey,
  state: {
    init: (_config, state) => buildCodeDecorations(state.doc),
    apply: (tr, oldSet, _oldState, newState) => (tr.docChanged ? buildCodeDecorations(newState.doc) : oldSet),
  },
  props: {
    decorations(state) {
      return codeHighlightKey.getState(state);
    },
  },
});

const CodeBlockWithHeader = CodeBlock.extend({
  addProseMirrorPlugins() {
    return [...(this.parent?.() ?? []), codeHighlightPlugin];
  },
  addNodeView() {
    return ({ node, editor, getPos }) => {
      let currentNode = node;
      const dom = document.createElement("div");
      dom.className = "code-block";

      const header = document.createElement("div");
      header.className = "code-block-header";
      header.contentEditable = "false";

      const select = document.createElement("select");
      select.className = "code-lang-select";

      const populateSelect = () => {
        const curLang = normalizeLang((currentNode.attrs.language as string | null) ?? "");
        select.replaceChildren();
        for (const l of CODE_LANGUAGES) {
          const opt = document.createElement("option");
          opt.value = l.id;
          opt.textContent = l.labelKey ? t(l.labelKey) : l.label!;
          select.append(opt);
        }
        if (curLang && !CODE_LANGUAGES.some((l) => l.id === curLang)) {
          const extra = document.createElement("option");
          extra.value = curLang;
          extra.textContent = curLang;
          select.append(extra);
        }
        select.value = curLang;
        select.disabled = !editor.isEditable;
      };
      populateSelect();

      select.addEventListener("change", () => {
        if (!editor.isEditable || typeof getPos !== "function") return;
        const pos = getPos();
        if (typeof pos !== "number") return;
        const lang = select.value || null;
        editor.view.dispatch(
          editor.state.tr.setNodeMarkup(pos, undefined, { ...currentNode.attrs, language: lang }),
        );
      });

      const copyBtn = document.createElement("button");
      copyBtn.type = "button";
      copyBtn.className = "code-copy-btn";
      const renderCopyBtn = () => {
        copyBtn.innerHTML = `${ICONS.copy}<span>${t("common.copy")}</span>`;
      };
      renderCopyBtn();
      copyBtn.addEventListener("mousedown", (e) => e.preventDefault());
      copyBtn.addEventListener("click", async (e) => {
        e.preventDefault();
        try {
          await navigator.clipboard.writeText(currentNode.textContent);
          toast(t("editor.codeCopied"));
        } catch {
          // clipboard unavailable
        }
      });

      header.append(select, copyBtn);

      const pre = document.createElement("pre");
      const code = document.createElement("code");
      pre.append(code);
      dom.append(header, pre);

      const onPrefs = () => {
        populateSelect();
        renderCopyBtn();
      };
      window.addEventListener("notes-prefs-changed", onPrefs);

      return {
        dom,
        contentDOM: code,
        ignoreMutation: (m) => !code.contains(m.target),
        stopEvent: (e) => header.contains(e.target as globalThis.Node),
        update: (updatedNode) => {
          if (updatedNode.type !== this.type) return false;
          currentNode = updatedNode;
          populateSelect();
          return true;
        },
        destroy() {
          window.removeEventListener("notes-prefs-changed", onPrefs);
        },
      };
    };
  },
});

// ------------------------------------------------------------------------------ Files & Editor Session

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
      window.dispatchEvent(new CustomEvent("notes-error", { detail: t("editor.fileTooLarge", { name: file.name }) }));
      continue;
    }
    const data = new Uint8Array(await file.arrayBuffer());
    const info = await api.addAttachment(data, file.name, file.type || "application/octet-stream");
    const content = { type: "attachment", attrs: info };
    if (pos !== undefined) editor.chain().insertContentAt(pos, content).run();
    else editor.chain().focus().insertContent(content).run();
  }
}

export type LinkEditInfo = {
  href: string;
  text: string;
  from: number;
  to: number;
  hasMark: boolean;
};

export function getActiveLinkInfo(editor: Editor, targetPos?: number): LinkEditInfo {
  const { state } = editor;
  const from = targetPos ?? state.selection.from;
  const to = targetPos ?? state.selection.to;
  const linkType = state.schema.marks.link;
  if (!linkType) {
    return { href: "", text: state.doc.textBetween(from, to, " "), from, to, hasMark: false };
  }
  const $pos = state.doc.resolve(from);
  const markAtPos =
    linkType.isInSet($pos.marks()) ??
    linkType.isInSet($pos.nodeAfter?.marks ?? []) ??
    linkType.isInSet($pos.nodeBefore?.marks ?? []);
  const href = markAtPos?.attrs?.href ? String(markAtPos.attrs.href) : String(editor.getAttributes("link")?.href ?? "");

  if (href) {
    // Find full contiguous extent of the link mark around `from`
    let start = from;
    let end = to;
    const parentStart = $pos.start();
    const parent = $pos.parent;
    let foundHit = false;
    parent.forEach((child, childOffset) => {
      const cStart = parentStart + childOffset;
      const cEnd = cStart + child.nodeSize;
      const hasThisLink =
        child.isText && child.marks.some((m) => m.type === linkType && m.attrs.href === href);
      if (hasThisLink) {
        if (cStart <= from && cEnd >= from) {
          foundHit = true;
          start = Math.min(start, cStart);
          end = Math.max(end, cEnd);
        } else if (foundHit && cStart === end) {
          end = cEnd;
        }
      }
    });
    return {
      href,
      text: state.doc.textBetween(start, end, " "),
      from: start,
      to: end,
      hasMark: true,
    };
  }
  return {
    href: "",
    text: state.doc.textBetween(from, to, " "),
    from,
    to,
    hasMark: false,
  };
}

export type OpenNoteOptions = {
  push?: (id: string, data: Uint8Array) => Promise<unknown>;
  isVault?: boolean;
  onLinkClick?: (info: LinkEditInfo) => void;
};

export type NoteSession = {
  editor: Editor;
  doc: LoroDoc;
  whenReady: Promise<void>;
  importRemote: (data: Uint8Array) => void;
  setCheckOnly: (on: boolean) => void;
  destroy: () => void;
};

export function openNote(
  element: HTMLElement,
  noteId: string,
  snapshot: Uint8Array,
  onError: (e: unknown) => void,
  pushOrOpts?: ((id: string, data: Uint8Array) => Promise<unknown>) | OpenNoteOptions,
): NoteSession {
  const opts: OpenNoteOptions =
    typeof pushOrOpts === "function" ? { push: pushOrOpts } : (pushOrOpts ?? {});
  const push = opts.push ?? api.pushNoteUpdate;
  const isVault = opts.isVault ?? false;

  const doc = new LoroDoc();
  if (snapshot.length) doc.import(snapshot);

  // Local edits go to the core one request at a time. Each request carries everything since the
  // last version the core accepted, so a failed request is repaired by the next one.
  let acked = doc.oplogVersion();
  let sending = false;
  let dirty = false;
  let pendingDirty = false;
  let flushTimer: ReturnType<typeof setTimeout> | null = null;
  let maxWaitTimer: ReturnType<typeof setTimeout> | null = null;
  let touchTap: { id: number; x: number; y: number; time: number; from: number; to: number } | null = null;
  let tapTimer: ReturnType<typeof setTimeout> | null = null;

  const flush = async () => {
    if (!pendingDirty && !dirty) return;
    if (sending) {
      dirty = true;
      return;
    }
    sending = true;
    try {
      do {
        dirty = false;
        pendingDirty = false;
        const vv = doc.oplogVersion();
        const update = doc.export({ mode: "update", from: acked });
        if (update.length) await push(noteId, update);
        acked = vv;
      } while (dirty || pendingDirty);
    } catch (e) {
      onError(e);
    } finally {
      sending = false;
    }
  };

  const flushNow = () => {
    if (flushTimer !== null) {
      clearTimeout(flushTimer);
      flushTimer = null;
    }
    if (maxWaitTimer !== null) {
      clearTimeout(maxWaitTimer);
      maxWaitTimer = null;
    }
    if (pendingDirty || dirty) {
      void flush();
    }
  };

  const scheduleFlush = () => {
    pendingDirty = true;
    if (document.hidden) {
      if (flushTimer !== null) {
        clearTimeout(flushTimer);
        flushTimer = null;
      }
      queueMicrotask(flushNow);
      return;
    }
    if (flushTimer !== null) clearTimeout(flushTimer);
    flushTimer = setTimeout(flushNow, FLUSH_DEBOUNCE_MS);
    if (maxWaitTimer === null) {
      maxWaitTimer = setTimeout(flushNow, FLUSH_MAX_WAIT_MS);
    }
  };

  const unsubscribe = doc.subscribeLocalUpdates(() => scheduleFlush());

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

  let ready = false;
  let resolveReady!: () => void;
  const whenReady = new Promise<void>((resolve) => {
    resolveReady = resolve;
  });
  const markReady = () => {
    if (ready) return;
    ready = true;
    resolveReady();
  };

  let editor: Editor;
  editor = new Editor({
    element,
    extensions: [
      StarterKit.configure({
        undoRedo: false,
        codeBlock: false,
        link: { openOnClick: false, autolink: true },
      }),
      CodeBlockWithHeader,
      TaskList,
      TaskItemWithDue.configure({ nested: true, isVault }),
      Placeholder.configure({ placeholder: () => t("editor.placeholder") }),
      Attachment.configure({ isVault }),
      Secret,
      LoroBinding,
    ],
    editorProps: {
      attributes: { class: "note-editor np-editor-body", spellcheck: "true" },
      clipboardTextSerializer(slice) {
        return slice.content.textBetween(0, slice.content.size, "\n", (node) =>
          node.type.name === "hardBreak" ? "\n" : "",
        );
      },
      handleDOMEvents: {
        beforeinput(view, event) {
          if (event.inputType !== "deleteContentBackward" || !view.editable) return false;
          const { selection } = view.state;
          if (selection instanceof NodeSelection && selection.node.type.name === "attachment") {
            event.preventDefault();
            view.dispatch(view.state.tr.deleteSelection());
            return true;
          }
          if (!selection.empty) return false;
          const { $from } = selection;
          if (
            $from.parent.type.name === "paragraph" &&
            $from.parent.content.size === 0 &&
            $from.parentOffset === 0 &&
            $from.depth >= 2 &&
            $from.node($from.depth - 1).type.name === "taskItem"
          ) {
            event.preventDefault();
            editor.commands.liftListItem("taskItem");
            return true;
          }
          if ($from.parentOffset === 0 && $from.depth >= 1) {
            let atStart = true;
            for (let d = 1; d < $from.depth; d++) {
              if ($from.index(d) !== 0) {
                atStart = false;
                break;
              }
            }
            if (atStart) {
              const beforePos = $from.before(1);
              const $b = view.state.doc.resolve(beforePos);
              const prev = $b.nodeBefore;
              if (prev && prev.type.name === "attachment") {
                event.preventDefault();
                view.dispatch(view.state.tr.delete(beforePos - prev.nodeSize, beforePos));
                return true;
              }
            }
          }
          return false;
        },
        pointerdown(view, event) {
          touchTap = null;
          if (
            event.pointerType !== "touch" ||
            !view.editable ||
            (event.target as HTMLElement | null)?.closest("button, a, input, select, textarea, label")
          ) {
            return false;
          }
          if (!view.state.selection.empty || window.getSelection()?.isCollapsed === false) {
            touchTap = {
              id: event.pointerId,
              x: event.clientX,
              y: event.clientY,
              time: Date.now(),
              from: view.state.selection.from,
              to: view.state.selection.to,
            };
          }
          return false;
        },
        pointermove(_view, event) {
          if (
            touchTap &&
            event.pointerId === touchTap.id &&
            Math.hypot(event.clientX - touchTap.x, event.clientY - touchTap.y) > 6
          ) {
            touchTap = null;
          }
          return false;
        },
        pointercancel() {
          touchTap = null;
          return false;
        },
        pointerup(view, event) {
          const tap = touchTap;
          if (!tap || event.pointerId !== tap.id) return false;
          touchTap = null;
          if (Math.hypot(event.clientX - tap.x, event.clientY - tap.y) > 10 || Date.now() - tap.time > 350) {
            return false;
          }
          const clientX = event.clientX;
          const clientY = event.clientY;
          if (tapTimer !== null) clearTimeout(tapTimer);
          tapTimer = setTimeout(() => {
            tapTimer = null;
            if (view.isDestroyed || !view.editable) return;
            const cur = view.state.selection;
            const domSel = window.getSelection();
            const pmStuck = !cur.empty && cur.from === tap.from && cur.to === tap.to;
            const domStuck = Boolean(
              domSel &&
                !domSel.isCollapsed &&
                (view.dom.contains(domSel.anchorNode) || view.dom.contains(domSel.focusNode)),
            );
            if (!pmStuck && !domStuck) return;

            const coords = view.posAtCoords({ left: clientX, top: clientY });
            const rawPos = coords ? coords.pos : cur.to;
            const pos = Math.max(0, Math.min(rawPos, view.state.doc.content.size));
            view.dispatch(view.state.tr.setSelection(Selection.near(view.state.doc.resolve(pos))));
            if (domSel && !domSel.isCollapsed) {
              domSel.collapseToEnd();
            }
            view.focus();
          }, 40);
          return false;
        },
      },
      handleClick(_view, pos, event) {
        const anchor = (event.target as HTMLElement | null)?.closest("a");
        if (!anchor || !opts.onLinkClick) return false;
        event.preventDefault();
        // Resolve the link range at `pos`
        const info = getActiveLinkInfo(editor, pos);
        if (!info.hasMark) {
          const href = anchor.getAttribute("href") || "";
          opts.onLinkClick({
            href,
            text: anchor.textContent || href,
            from: pos,
            to: pos,
            hasMark: true,
          });
        } else {
          opts.onLinkClick(info);
        }
        return true;
      },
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

  const onInitCheck = ({ transaction }: { transaction: Transaction }) => {
    if (
      transaction.getMeta(loroSyncPluginKey)?.type === "update-state" ||
      Boolean(loroSyncPluginKey.getState(editor.state)?.docSubscription)
    ) {
      editor.off("transaction", onInitCheck);
      markReady();
    }
  };
  if (loroSyncPluginKey.getState(editor.state)?.docSubscription) {
    markReady();
  } else {
    editor.on("transaction", onInitCheck);
  }

  const onSelectionChange = () => {
    touchTap = null;
    if (tapTimer !== null) {
      clearTimeout(tapTimer);
      tapTimer = null;
    }
  };
  const onVisibility = () => {
    if (document.hidden) flushNow();
  };
  editor.on("blur", flushNow);
  document.addEventListener("selectionchange", onSelectionChange);
  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener("pagehide", flushNow);

  return {
    editor,
    doc,
    whenReady,
    importRemote: (data) => {
      try {
        doc.import(data);
      } catch (e) {
        onError(e);
      }
    },
    setCheckOnly: (on) => {
      editor.view.dom.dataset.checkOnly = on ? "true" : "false";
    },
    destroy: () => {
      editor.off("transaction", onInitCheck);
      markReady();
      flushNow();
      document.removeEventListener("selectionchange", onSelectionChange);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", flushNow);
      if (tapTimer !== null) {
        clearTimeout(tapTimer);
        tapTimer = null;
      }
      activeDuePopover?.close();
      unsubscribe();
      editor.destroy();
    },
  };
}

function voiceTimestamp(): string {
  const now = new Date();
  const hh = String(now.getHours()).padStart(2, "0");
  const mm = String(now.getMinutes()).padStart(2, "0");
  return `${hh}:${mm}`;
}

function splitVoiceTitleAndBody(raw: string): { title: string; body: string } {
  const lines = raw
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length >= 2 && lines[0].length <= 60) {
    return {
      title: lines[0].replace(/\.+$/, "") || lines[0],
      body: lines.slice(1).join("\n"),
    };
  }

  const m = raw.match(/^(.+?[.!?…])(?:\s+)([\s\S]+)$/);
  if (m) {
    const first = m[1].trim();
    const rest = m[2].trim();
    if (first.length >= 3 && first.length <= 60 && rest.length > 0) {
      return {
        title: first.replace(/\.+$/, "") || first,
        body: rest,
      };
    }
  }

  return {
    title: t("voice.noteDefaultTitle", { time: voiceTimestamp() }),
    body: raw,
  };
}

function buildTaskItemNodes(items: ParsedTaskItem[]): Record<string, unknown>[] {
  return items.map((item) => ({
    type: "taskItem",
    attrs: { checked: false, due: item.due ?? null },
    content: [
      {
        type: "paragraph",
        content: item.text ? [{ type: "text", text: item.text }] : [],
      },
    ],
  }));
}

function buildTaskListNode(items: ParsedTaskItem[]): Record<string, unknown> {
  return {
    type: "taskList",
    content: buildTaskItemNodes(items),
  };
}

function appendItemsToExistingTaskList(
  editor: Editor,
  items: ParsedTaskItem[],
  preferCursorList: boolean,
): boolean {
  let target: { pos: number; node: PMNode } | null = null;
  if (preferCursorList) {
    const { $from } = editor.state.selection;
    for (let d = $from.depth; d >= 1; d--) {
      const node = $from.node(d);
      if (node.type.name === "taskList") {
        target = { pos: $from.before(d), node };
        break;
      }
    }
  }
  if (!target) {
    editor.state.doc.descendants((node, pos) => {
      if (node.type.name === "taskList") {
        target = { pos, node };
        return false;
      }
    });
  }
  if (!target) return false;
  const insertPos = target.pos + target.node.nodeSize - 1;
  return editor.chain().insertContentAt(insertPos, buildTaskItemNodes(items)).run();
}

function buildRawBlockquote(rawText: string): Record<string, unknown> {
  return {
    type: "blockquote",
    content: [
      {
        type: "paragraph",
        content: [{ type: "text", text: `${t("voice.rawTranscriptPrefix")} ${rawText}` }],
      },
    ],
  };
}

function isEditorDocEmpty(editor: Editor): boolean {
  const doc = editor.state.doc;
  if (doc.textContent.trim().length > 0) return false;
  let hasMedia = false;
  doc.descendants((node) => {
    if (node.type.name === "attachment" || node.type.name === "secret" || node.type.name === "image") {
      hasMedia = true;
      return false;
    }
  });
  return !hasMedia;
}

export function insertVoiceResult(
  editor: Editor,
  result: VoiceResult,
  opts?: { mode?: "new" | "append" | "inline"; asNewNote?: boolean },
) {
  const raw = result.text.trim();
  const st = result.structured ?? null;
  const requestedMode = opts?.mode ?? (opts?.asNewNote ? "new" : "inline");
  const mode = requestedMode === "inline" && isEditorDocEmpty(editor) ? "new" : requestedMode;

  if (mode === "new") {
    const nodes: Record<string, unknown>[] = [];
    if (st && st.rule_id) {
      const titleText = st.title?.trim() || t("voice.noteDefaultTitle", { time: voiceTimestamp() });
      nodes.push({ type: "paragraph", content: [{ type: "text", text: titleText }] });
      if (st.items.length > 0) {
        nodes.push(buildTaskListNode(st.items));
      } else {
        const paras =
          st.paragraphs.length > 0
            ? st.paragraphs
            : st.cleaned_text.trim()
              ? [st.cleaned_text.trim()]
              : [];
        for (const line of paras.map((l) => l.trim()).filter(Boolean)) {
          nodes.push({ type: "paragraph", content: [{ type: "text", text: line }] });
        }
      }
      if (st.keep_raw && st.raw_text.trim()) {
        nodes.push(buildRawBlockquote(st.raw_text.trim()));
      }
      if (result.attachment) {
        nodes.push({ type: "attachment", attrs: result.attachment });
      }
      editor.chain().insertContent(nodes).run();
      return;
    }

    const effective = st?.cleaned_text?.trim() || raw;
    if (effective) {
      const { title, body } = splitVoiceTitleAndBody(effective);
      nodes.push({ type: "paragraph", content: [{ type: "text", text: title }] });
      for (const line of body.split(/\n+/).map((l) => l.trim()).filter(Boolean)) {
        nodes.push({ type: "paragraph", content: [{ type: "text", text: line }] });
      }
    } else {
      nodes.push({
        type: "paragraph",
        content: [{ type: "text", text: t("voice.noteDefaultTitle", { time: voiceTimestamp() }) }],
      });
    }
    if (st?.keep_raw && st.raw_text.trim() && st.raw_text.trim() !== effective) {
      nodes.push(buildRawBlockquote(st.raw_text.trim()));
    }
    if (result.attachment) {
      nodes.push({ type: "attachment", attrs: result.attachment });
    }
    editor.chain().insertContent(nodes).run();
    return;
  }

  if (mode === "append") {
    const endPos = () => editor.state.doc.content.size;
    if (st && st.items.length > 0) {
      const appended = appendItemsToExistingTaskList(editor, st.items, false);
      if (!appended) {
        editor.chain().insertContentAt(endPos(), buildTaskListNode(st.items)).run();
      }
      const trailingNodes: Record<string, unknown>[] = [];
      if (st.keep_raw && st.raw_text.trim()) {
        trailingNodes.push(buildRawBlockquote(st.raw_text.trim()));
      }
      if (result.attachment) {
        trailingNodes.push({ type: "attachment", attrs: result.attachment });
      }
      if (trailingNodes.length > 0) {
        editor.chain().insertContentAt(endPos(), trailingNodes).run();
      }
      return;
    }

    const nodes: Record<string, unknown>[] = [];
    const effective = st?.cleaned_text?.trim() || raw;
    const rawLines =
      st && st.rule_id
        ? st.paragraphs.length > 0
          ? st.paragraphs
          : effective
            ? [effective]
            : []
        : effective
          ? effective.split(/\n+/)
          : [];
    const paras = rawLines.map((l) => l.trim()).filter(Boolean);
    for (const line of paras) {
      nodes.push({ type: "paragraph", content: [{ type: "text", text: line }] });
    }
    const appendedText = paras.join("\n");
    if (
      st?.keep_raw &&
      st.raw_text.trim() &&
      st.raw_text.trim() !== appendedText &&
      st.raw_text.trim() !== effective
    ) {
      nodes.push(buildRawBlockquote(st.raw_text.trim()));
    }
    if (result.attachment) {
      nodes.push({ type: "attachment", attrs: result.attachment });
    }
    if (nodes.length > 0) {
      editor.chain().insertContentAt(endPos(), nodes).run();
    }
    return;
  }

  const chain = !isMobile() || editor.isFocused ? editor.chain().focus() : editor.chain();

  if (st && st.rule_id && st.items.length > 0) {
    const appended = appendItemsToExistingTaskList(editor, st.items, true);
    if (appended) {
      const trailing: Record<string, unknown>[] = [];
      if (st.keep_raw && st.raw_text.trim()) {
        trailing.push(buildRawBlockquote(st.raw_text.trim()));
      }
      if (result.attachment) {
        trailing.push({ type: "attachment", attrs: result.attachment });
      }
      if (trailing.length > 0) {
        editor.chain().insertContentAt(editor.state.doc.content.size, trailing).run();
      }
    } else {
      const nodes: Record<string, unknown>[] = [buildTaskListNode(st.items)];
      if (st.keep_raw && st.raw_text.trim()) {
        nodes.push(buildRawBlockquote(st.raw_text.trim()));
      }
      if (result.attachment) {
        nodes.push({ type: "attachment", attrs: result.attachment });
      }
      chain.insertContent(nodes).run();
    }
    return;
  }

  const effective = st?.cleaned_text?.trim() || raw;
  if (effective) {
    const { $from } = editor.state.selection;
    let textToInsert = effective;
    if ($from.parent.isTextblock && $from.parentOffset > 0) {
      const prevChar = $from.parent.textBetween(Math.max(0, $from.parentOffset - 1), $from.parentOffset);
      if (prevChar && !/\s/.test(prevChar)) {
        textToInsert = " " + effective;
      }
    }
    chain.insertContent(textToInsert);
  }

  if (st?.keep_raw && st.raw_text.trim() && st.raw_text.trim() !== effective) {
    chain.insertContent(buildRawBlockquote(st.raw_text.trim()));
  }

  if (result.attachment) {
    chain.insertContent({ type: "attachment", attrs: result.attachment });
  }

  chain.run();
}

export const editorUndo = (e: Editor) => undo(e.state, e.view.dispatch);
export const editorRedo = (e: Editor) => redo(e.state, e.view.dispatch);
export const editorCanUndo = (e: Editor) => canUndo(e.state);
export const editorCanRedo = (e: Editor) => canRedo(e.state);
