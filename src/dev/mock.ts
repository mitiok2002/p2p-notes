// Dev-only in-memory backend so the UI can be opened in a plain browser (no Tauri).
// Loaded from main.ts only when running `vite` outside the Tauri webview.
import { mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import { LoroDoc, LoroList, LoroMap, LoroText } from "loro-crdt";
import type {
  AppendMode,
  Folder,
  NoteChecklist,
  NoteCheckItem,
  NoteRow,
  ParsedTaskItem,
  QuickTask,
  TagCount,
  VoiceDownloadProgress,
  VoiceModelInfo,
  VoiceResult,
  VoiceRule,
  VoiceRuleResult,
  VoiceRulesConfig,
  VoiceStartResult,
} from "../lib/api";
import { todayIso } from "../lib/i18n";

const changed = () => setTimeout(() => emit("core-event", { type: "notes_changed" }), 0);
const tasksChanged = () => setTimeout(() => emit("core-event", { type: "tasks_changed" }), 0);
const noteUpdated = (id: string, doc: LoroDoc) => {
  const bytes = doc.export({ mode: "update" });
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  const data = btoa(s);
  setTimeout(() => emit("core-event", { type: "note_updated", id, data }), 0);
};

const notes = new Map<string, { row: NoteRow; doc: LoroDoc }>();
const folders: Folder[] = [
  { id: "f1", name: "Работа", parent_id: "", created_at: Date.now() - 86400_000, color: "#3b82f6", icon: "briefcase" },
  { id: "f2", name: "Проекты", parent_id: "f1", created_at: Date.now() - 43200_000, color: "#06b6d4", icon: "compass" },
];
const blobs = new Map<string, Uint8Array>();
const pdfTexts = new Map<string, string>();
let lastOpened = "";

// vault mock: password "password123"
const vault = { exists: false, unlocked: false, autolock_secs: 300 };
const vnotes = new Map<string, { row: NoteRow; doc: LoroDoc }>();
let lastVault = "";
const vaultEvent = (type: string) => setTimeout(() => emit("core-event", { type }), 0);

const quickTasks: QuickTask[] = [
  {
    id: crypto.randomUUID(),
    text: "Проверить синхронизацию на телефоне",
    due: todayIso(),
    done: false,
    created_at: Date.now() - 7200_000,
    updated_at: Date.now() - 7200_000,
  },
  {
    id: crypto.randomUUID(),
    text: "Подготовить заметку для релиза v0.2",
    due: todayIso(-1),
    done: false,
    created_at: Date.now() - 90_000_000,
    updated_at: Date.now() - 90_000_000,
  },
  {
    id: crypto.randomUUID(),
    text: "Разобрать входящие идеи",
    due: null,
    done: false,
    created_at: Date.now() - 3600_000,
    updated_at: Date.now() - 3600_000,
  },
];

// Helpers to build LoroDoc nodes compatible with loro-prosemirror
function mkNode(parent: LoroList, nodeName: string, attrs: Record<string, unknown> = {}): LoroList {
  const m = parent.insertContainer(parent.length, new LoroMap());
  m.set("nodeName", nodeName);
  const a = m.getOrCreateContainer("attributes", new LoroMap());
  for (const [k, v] of Object.entries(attrs)) {
    if (v !== null && v !== undefined) a.set(k, v as any);
  }
  return m.getOrCreateContainer("children", new LoroList());
}

function mkTextPara(parent: LoroList, nodeName: string, text: string, attrs: Record<string, unknown> = {}) {
  const ch = mkNode(parent, nodeName, attrs);
  if (text) {
    const t = ch.insertContainer(ch.length, new LoroText());
    t.insert(0, text);
  }
}

function initDocRoot(doc: LoroDoc): LoroList {
  const root = doc.getMap("doc");
  root.set("nodeName", "doc");
  root.getOrCreateContainer("attributes", new LoroMap());
  return root.getOrCreateContainer("children", new LoroList());
}

function lines(v: any, out: string[]) {
  if (typeof v === "string") {
    out[out.length - 1] += v;
    return;
  }
  if (!v || typeof v !== "object") return;
  if (v.nodeName && v.nodeName !== "doc" && v.nodeName !== "text") {
    if (["paragraph", "heading", "codeBlock"].includes(v.nodeName)) out.push("");
    if (v.nodeName === "attachment") out.push("📎 " + (v.attributes?.name ?? ""));
  }
  for (const c of v.children ?? []) lines(c, out);
}

function reindex(id: string) {
  const n = notes.get(id);
  if (!n) return;
  const json = n.doc.getMap("doc").toJSON();
  const out: string[] = [];
  lines(json, out);
  const ls = out.map((s) => s.trim()).filter(Boolean);
  n.row.title = ls[0] ?? "";
  n.row.snippet = ls.slice(1).join(" ").slice(0, 140);
  const str = JSON.stringify(json);
  n.row.has_attachments = str.includes('"attachment"');
  n.row.has_pdf = n.row.has_attachments && (str.includes(".pdf") || str.includes("application/pdf"));
  n.row.updated_at = Date.now();
}

function extractTaskItems(doc: LoroDoc): NoteCheckItem[] {
  const items: NoteCheckItem[] = [];
  const walk = (node: any) => {
    if (!node || typeof node !== "object") return;
    if (node.nodeName === "taskItem") {
      const out: string[] = [""];
      lines({ children: node.children }, out);
      items.push({
        item_idx: items.length,
        text: out.join(" ").trim(),
        checked: Boolean(node.attributes?.checked),
        due: (node.attributes?.due as string | undefined) || null,
      });
      return;
    }
    for (const c of node.children ?? []) walk(c);
  };
  walk(doc.getMap("doc").toJSON());
  return items;
}

function findTaskMap(doc: LoroDoc, targetIdx: number): { list: LoroList; idxInList: number; map: LoroMap } | null {
  let count = 0;
  const walk = (list: LoroList): { list: LoroList; idxInList: number; map: LoroMap } | null => {
    for (let i = 0; i < list.length; i++) {
      const child = list.get(i);
      if (!(child instanceof LoroMap)) continue;
      if (child.get("nodeName") === "taskItem") {
        if (count === targetIdx) return { list, idxInList: i, map: child };
        count++;
      }
      const sub = child.get("children");
      if (sub instanceof LoroList) {
        const found = walk(sub);
        if (found) return found;
      }
    }
    return null;
  };
  const rootChildren = doc.getMap("doc").get("children");
  if (!(rootChildren instanceof LoroList)) return null;
  return walk(rootChildren);
}

// Seed sample notes
{
  const id = crypto.randomUUID();
  const doc = new LoroDoc();
  const ch = initDocRoot(doc);
  mkTextPara(ch, "heading", "Список покупок", { level: 1 });
  const tl = mkNode(ch, "taskList");
  mkTextPara(mkNode(tl, "taskItem", { checked: false, due: todayIso() }), "paragraph", "Молоко и кофе");
  mkTextPara(mkNode(tl, "taskItem", { checked: false, due: todayIso(1) }), "paragraph", "Батарейки AA");
  mkTextPara(mkNode(tl, "taskItem", { checked: true }), "paragraph", "Хлеб");
  doc.commit();
  notes.set(id, {
    doc,
    row: {
      id,
      folder_id: "",
      title: "Список покупок",
      snippet: "Молоко и кофе Батарейки AA Хлеб",
      created_at: Date.now() - 7200e3,
      updated_at: Date.now() - 3600e3,
      pinned: true,
      deleted_at: null,
      has_attachments: false,
      has_pdf: false,
      tags: ["дом", "покупки"],
      thumb_hash: null,
      thumb_key: null,
      thumb_mime: null,
      pdf_match: null,
      source: "",
    },
  });
}

{
  const id = crypto.randomUUID();
  const doc = new LoroDoc();
  const ch = initDocRoot(doc);
  mkTextPara(ch, "heading", "Архитектура синхронизации", { level: 1 });
  mkTextPara(ch, "paragraph", "Локальные обновления CRDT без центрального сервера.");
  const q = mkNode(ch, "blockquote");
  mkTextPara(q, "paragraph", "Всё шифруется до отправки на сеть устройств.");
  mkTextPara(ch, "codeBlock", 'fn sync_note(id: &str) -> Result<(), Error> {\n  println!("sync {id}");\n  Ok(())\n}', {
    language: "rust",
  });
  const pdfHash = "mock-pdf-spec-hash";
  blobs.set(pdfHash, new Uint8Array([0x25, 0x50, 0x44, 0x46]));
  pdfTexts.set(
    pdfHash,
    "Спецификация протокола синхронизации Notes P2P.\nВсе вложения шифруются XChaCha20-Poly1305 перед записью в хранилище блобов.\nПоиск по текстовому слою PDF выполняется локально.",
  );
  mkNode(ch, "attachment", {
    hash: pdfHash,
    key: "k",
    name: "sync-spec.pdf",
    mime: "application/pdf",
    size: 245_120,
  });
  doc.commit();
  notes.set(id, {
    doc,
    row: {
      id,
      folder_id: "f2",
      title: "Архитектура синхронизации",
      snippet: "Локальные обновления CRDT без центрального сервера.",
      created_at: Date.now() - 172800e3,
      updated_at: Date.now() - 86400e3,
      pinned: false,
      deleted_at: null,
      has_attachments: true,
      has_pdf: true,
      tags: ["работа", "p2p"],
      thumb_hash: null,
      thumb_key: null,
      thumb_mime: null,
      pdf_match: null,
      source: "",
    },
  });
}

// Seed a sample voice note too
{
  const id = crypto.randomUUID();
  const doc = new LoroDoc();
  const ch = initDocRoot(doc);
  mkTextPara(ch, "heading", "Заметка со встречи", { level: 1 });
  mkTextPara(ch, "paragraph", "Проверить 16 КБ страницы памяти для ONNX Runtime и локальный VAD.");
  doc.commit();
  notes.set(id, {
    doc,
    row: {
      id,
      folder_id: "",
      title: "Заметка со встречи",
      snippet: "Проверить 16 КБ страницы памяти для ONNX Runtime и локальный VAD.",
      created_at: Date.now() - 86_400e3,
      updated_at: Date.now() - 86_400e3,
      pinned: false,
      deleted_at: null,
      has_attachments: false,
      has_pdf: false,
      tags: [],
      thumb_hash: null,
      thumb_key: null,
      thumb_mime: null,
      pdf_match: null,
      source: "voice",
    },
  });
}

// Voice STT mock state
const voiceModels: VoiceModelInfo[] = [
  {
    id: "gigaam-v3",
    name: "GigaAM v3 e2e (INT8)",
    description: "Компактная русскоязычная модель с латиницей, цифрами и пунктуацией.",
    languages: "RU",
    size_bytes: 224 * 1024 * 1024,
    disk_bytes: 224 * 1024 * 1024,
    recommended: true,
    installed: false,
    active: false,
    downloading: false,
  },
  {
    id: "parakeet-v3",
    name: "Parakeet TDT 0.6B v3 (INT8)",
    description: "Мультиязычная модель NVIDIA (русский, английский и европейские языки).",
    languages: "RU + 24",
    size_bytes: 480 * 1024 * 1024,
    disk_bytes: 670 * 1024 * 1024,
    recommended: false,
    installed: false,
    active: false,
    downloading: false,
  },
];
const voiceDownloadTimers = new Map<string, ReturnType<typeof setInterval>>();
let voiceRecording = false;
let voiceRecordStart = 0;
let voiceLevelTimer: ReturnType<typeof setInterval> | null = null;
let voiceAutoStopTimer: ReturnType<typeof setTimeout> | null = null;
let mockSampleIdx = 0;
const MOCK_TRANSCRIPTS = [
  "Купить молоко, хлеб и кофе, а ещё заскочить вечером в магазин и забрать заказ.",
  "Идея для оффлайн поиска: индексировать голосовые заметки сразу после вставки в редактор.",
  "Надо не забыть взять переходник для розетки и распечатать бронь отеля.",
];

function defaultVoiceRulesConfig(): VoiceRulesConfig {
  return {
    version: 2,
    enabled: true,
    clean_fillers: true,
    convert_numbers: true,
    keep_raw_transcript: false,
    rules: [
      {
        id: "shopping",
        name: "Список покупок",
        enabled: true,
        builtin: true,
        triggers: ["список покупок", "в список покупок", "купить", "покупки", "shopping list", "groceries", "buy"],
        action: "checklist",
        append_mode: "append_matching",
        default_title: "Список покупок",
        target_folder: null,
        tags: ["покупки"],
        keep_raw: false,
      },
      {
        id: "continue_list",
        name: "Продолжить список",
        enabled: true,
        builtin: true,
        triggers: [
          "продолжить список",
          "продолжи список",
          "дополнить список",
          "дополни список",
          "добавить в список",
          "добавь в список",
          "ещё в список",
          "еще в список",
          "continue list",
          "add to list",
          "append to list",
        ],
        action: "checklist",
        append_mode: "append_last",
        default_title: null,
        target_folder: null,
        tags: [],
        keep_raw: false,
      },
      {
        id: "tasks",
        name: "Задачи",
        enabled: true,
        builtin: true,
        triggers: ["задача", "задачи", "напомни", "todo", "task", "tasks", "remind me"],
        action: "tasks",
        append_mode: "always_new",
        default_title: "Задачи",
        target_folder: null,
        tags: ["задачи"],
        keep_raw: false,
      },
      {
        id: "idea",
        name: "Идея",
        enabled: true,
        builtin: true,
        triggers: ["идея", "мысль", "заметка", "idea", "note"],
        action: "note",
        append_mode: "always_new",
        default_title: null,
        target_folder: null,
        tags: ["идея"],
        keep_raw: false,
      },
    ],
  };
}

let voiceRulesConfig: VoiceRulesConfig = defaultVoiceRulesConfig();

function cloneRulesConfig(cfg: VoiceRulesConfig): VoiceRulesConfig {
  return {
    ...cfg,
    rules: cfg.rules.map((r) => ({
      ...r,
      triggers: [...r.triggers],
      tags: [...r.tags],
    })),
  };
}

function sanitizeAppendMode(raw: unknown): AppendMode {
  return raw === "append_matching" || raw === "append_last" ? raw : "always_new";
}

function sanitizeRulesConfig(raw: VoiceRulesConfig): VoiceRulesConfig {
  return {
    version: Number(raw.version) || 2,
    enabled: Boolean(raw.enabled),
    clean_fillers: Boolean(raw.clean_fillers),
    convert_numbers: raw.convert_numbers !== undefined ? Boolean(raw.convert_numbers) : true,
    keep_raw_transcript: Boolean(raw.keep_raw_transcript),
    rules: (raw.rules ?? [])
      .map((r) => {
        const triggers = (r.triggers ?? []).map((s) => s.trim()).filter(Boolean);
        const tags = [...new Set((r.tags ?? []).map((s) => s.trim().replace(/^#+/, "")).filter(Boolean))];
        return {
          id: String(r.id || crypto.randomUUID()),
          name: String(r.name || "").trim(),
          enabled: Boolean(r.enabled),
          builtin: Boolean(r.builtin),
          triggers,
          action: r.action === "checklist" || r.action === "tasks" || r.action === "note" ? r.action : "note",
          append_mode: sanitizeAppendMode(r.append_mode),
          default_title: r.default_title?.trim() || null,
          target_folder: r.target_folder?.trim() || null,
          tags,
          keep_raw: Boolean(r.keep_raw),
        } satisfies VoiceRule;
      })
      .filter((r) => r.name.length > 0 && r.triggers.length > 0),
  };
}

function shiftMockIsoDate(baseIso: string, offsetDays: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(baseIso);
  const d = m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : new Date();
  if (offsetDays !== 0) d.setDate(d.getDate() + offsetDays);
  const y = d.getFullYear();
  const mon = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${y}-${mon}-${day}`;
}

function cleanMockFillers(input: string): string {
  let s = input
    .replace(/(^|[\s,.:;!?])(?:ну|короче|типа|как\s+бы|вот|ээ+|мм+|um+|uh+|you\s+know)(?=$|[\s,.:;!?])/gi, "$1")
    .replace(/\s*,\s*,+/g, ", ")
    .replace(/\s{2,}/g, " ")
    .replace(/^\s*[,;:\-—]+\s*/, "")
    .replace(/\s+([,.;!?])/g, "$1")
    .trim();
  if (s) s = s.charAt(0).toUpperCase() + s.slice(1);
  return s;
}

function extractMockDue(segment: string, baseToday: string): { text: string; due: string | null } {
  let due: string | null = null;
  let s = segment;
  const rules: [RegExp, number][] = [
    [/(?:^|\s)(?:на\s+)?послезавтра(?=$|[\s.,!?;:])/gi, 2],
    [/(?:^|\s)(?:на\s+|for\s+)?(?:завтра|tomorrow)(?=$|[\s.,!?;:])/gi, 1],
    [/(?:^|\s)(?:на\s+|for\s+)?(?:сегодня|today)(?=$|[\s.,!?;:])/gi, 0],
  ];
  for (const [re, offset] of rules) {
    if (re.test(s)) {
      due = shiftMockIsoDate(baseToday, offset);
      s = s.replace(re, " ");
      break;
    }
  }
  s = s.replace(/\s{2,}/g, " ").replace(/^[\s,:\-—]+|[\s,]+$/g, "").trim();
  return { text: s || segment.trim(), due };
}

function evaluateMockVoiceRules(rawText: string, baseToday: string): VoiceRuleResult {
  const raw_text = rawText.trim();
  const cfg = voiceRulesConfig;
  if (!cfg.enabled) {
    return {
      rule_id: null,
      rule_name: null,
      action: null,
      append_mode: "always_new",
      title: null,
      paragraphs: raw_text ? [raw_text] : [],
      items: [],
      target_folder: null,
      tags: [],
      raw_text,
      cleaned_text: raw_text,
      keep_raw: false,
    };
  }

  const cleanedAll = cfg.clean_fillers ? cleanMockFillers(raw_text) : raw_text;
  const lower = cleanedAll.toLowerCase();

  let matchedRule: VoiceRule | null = null;
  let matchedLen = 0;
  for (const rule of cfg.rules) {
    if (!rule.enabled) continue;
    for (const trig of rule.triggers) {
      const tLow = trig.trim().toLowerCase();
      if (!tLow) continue;
      if (lower === tLow || (lower.startsWith(tLow) && /^[\s:.,\-—!?]/.test(lower.slice(tLow.length)))) {
        if (tLow.length > matchedLen) {
          matchedRule = rule;
          matchedLen = tLow.length;
        }
      }
    }
  }

  if (!matchedRule) {
    return {
      rule_id: null,
      rule_name: null,
      action: null,
      append_mode: "always_new",
      title: null,
      paragraphs: cleanedAll ? [cleanedAll] : [],
      items: [],
      target_folder: null,
      tags: [],
      raw_text,
      cleaned_text: cleanedAll,
      keep_raw: cfg.keep_raw_transcript,
    };
  }

  let remainder = cleanedAll.slice(matchedLen).replace(/^[\s:.,\-—]+/, "").trim();
  const keep_raw = cfg.keep_raw_transcript || matchedRule.keep_raw;

  if (matchedRule.action === "checklist" || matchedRule.action === "tasks") {
    let defaultDue: string | null = null;
    const colonIdx = remainder.indexOf(":");
    if (colonIdx > 0 && colonIdx < 32) {
      const mod = extractMockDue(remainder.slice(0, colonIdx), baseToday);
      if (mod.due) {
        defaultDue = mod.due;
        remainder = remainder.slice(colonIdx + 1).trim();
      }
    }

    const bodyClean = cfg.clean_fillers ? cleanMockFillers(remainder) : remainder;
    const parts = bodyClean
      .split(/\s*(?:,|;|\n|\s+и\s+|\s+and\s+|\s+а\s+ещё\s+)\s*/i)
      .map((p) => p.replace(/[.]+$/, "").trim())
      .filter(Boolean);

    const items: ParsedTaskItem[] = parts.map((p) => {
      const parsed = extractMockDue(p, baseToday);
      const txt = parsed.text ? parsed.text.charAt(0).toUpperCase() + parsed.text.slice(1) : p;
      return { text: txt, due: parsed.due ?? defaultDue };
    });

    return {
      rule_id: matchedRule.id,
      rule_name: matchedRule.name,
      action: matchedRule.action,
      append_mode: matchedRule.append_mode,
      title: matchedRule.default_title || matchedRule.name,
      paragraphs: [],
      items,
      target_folder: matchedRule.target_folder,
      tags: [...matchedRule.tags],
      raw_text,
      cleaned_text: bodyClean || cleanedAll,
      keep_raw,
    };
  }

  const noteBody = (cfg.clean_fillers ? cleanMockFillers(remainder) : remainder) || cleanedAll;
  const paragraphs = noteBody
    .split(/\n+/)
    .map((p) => p.trim())
    .filter(Boolean);

  return {
    rule_id: matchedRule.id,
    rule_name: matchedRule.name,
    action: matchedRule.action,
    append_mode: matchedRule.append_mode,
    title: matchedRule.default_title || null,
    paragraphs,
    items: [],
    target_folder: matchedRule.target_folder,
    tags: [...matchedRule.tags],
    raw_text,
    cleaned_text: noteBody,
    keep_raw,
  };
}

function buildMockWav(durationSecs = 1.2): Uint8Array {
  const sampleRate = 16000;
  const numSamples = Math.floor(sampleRate * durationSecs);
  const dataBytes = numSamples * 2;
  const buf = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buf);
  const writeStr = (off: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(off + i, s.charCodeAt(i));
  };
  writeStr(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, dataBytes, true);
  for (let i = 0; i < numSamples; i++) {
    const tSec = i / sampleRate;
    const env = Math.min(1, tSec * 12) * Math.min(1, (durationSecs - tSec) * 8);
    const freq = tSec < durationSecs * 0.5 ? 440 : 523.25;
    const sample = Math.sin(2 * Math.PI * freq * tSec) * 0.18 * env;
    view.setInt16(44 + i * 2, Math.round(sample * 32767), true);
  }
  return new Uint8Array(buf);
}

function stopMockVoiceTimers() {
  if (voiceLevelTimer) {
    clearInterval(voiceLevelTimer);
    voiceLevelTimer = null;
  }
  if (voiceAutoStopTimer) {
    clearTimeout(voiceAutoStopTimer);
    voiceAutoStopTimer = null;
  }
}

function collectFolderScope(rootId: string, includeSubfolders: boolean): Set<string> {
  const scope = new Set([rootId]);
  if (!includeSubfolders) return scope;
  let added = true;
  while (added) {
    added = false;
    for (const f of folders) {
      if (f.parent_id && scope.has(f.parent_id) && !scope.has(f.id)) {
        scope.add(f.id);
        added = true;
      }
    }
  }
  return scope;
}

mockIPC(async (cmd, args: any) => {
  switch (cmd) {
    case "app_info":
      return {
        device_id: "mockdevice0000",
        device_name: "Браузер (mock)",
        platform: "web",
        data_dir: "-",
        version: "0.2.0",
      };

    case "list_notes": {
      let rows = [...notes.values()].map((n) => ({ ...n.row, pdf_match: null as NoteRow["pdf_match"] }));
      rows = rows.filter((r) => (args.trash ? r.deleted_at != null : r.deleted_at == null));
      if (args.folder) {
        const scope = collectFolderScope(args.folder, args.includeSubfolders !== false);
        rows = rows.filter((r) => scope.has(r.folder_id));
      }
      if (args.tag) {
        rows = rows.filter((r) => r.tags.includes(args.tag));
      }
      if (args.query) {
        const q = String(args.query).toLowerCase();
        rows = rows.filter((r) => {
          const textHit = (r.title + " " + r.snippet + " " + r.tags.join(" ")).toLowerCase().includes(q);
          if (textHit) return true;
          const n = notes.get(r.id);
          const jsonStr = JSON.stringify(n?.doc.getMap("doc").toJSON() ?? {});
          for (const [h, txt] of pdfTexts.entries()) {
            if (jsonStr.includes(h) && txt.toLowerCase().includes(q)) {
              const idx = txt.toLowerCase().indexOf(q);
              const start = Math.max(0, idx - 24);
              r.pdf_match = { name: "sync-spec.pdf", excerpt: txt.slice(start, start + 110) };
              return true;
            }
          }
          return false;
        });
      }
      return rows.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at);
    }

    case "list_folders":
      return folders;

    case "create_note": {
      const id = crypto.randomUUID();
      notes.set(id, {
        doc: new LoroDoc(),
        row: {
          id,
          folder_id: args.folder ?? "",
          title: "",
          snippet: "",
          created_at: Date.now(),
          updated_at: Date.now(),
          pinned: false,
          deleted_at: null,
          has_attachments: false,
          has_pdf: false,
          tags: [],
          thumb_hash: null,
          thumb_key: null,
          thumb_mime: null,
          pdf_match: null,
          source: "",
        },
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
      tasksChanged();
      return null;
    }

    case "move_note":
      notes.get(args.id)!.row.folder_id = args.folder;
      changed();
      return null;

    case "pin_note":
      notes.get(args.id)!.row.pinned = args.pinned;
      changed();
      return null;

    case "delete_note":
      notes.get(args.id)!.row.deleted_at = Date.now();
      changed();
      tasksChanged();
      return null;

    case "restore_note":
      notes.get(args.id)!.row.deleted_at = null;
      changed();
      tasksChanged();
      return null;

    case "purge_note":
      notes.delete(args.id);
      changed();
      tasksChanged();
      return null;

    case "create_folder": {
      const id = crypto.randomUUID();
      const color = typeof args.color === "string" && args.color.trim() ? args.color.trim() : null;
      const icon = typeof args.icon === "string" && args.icon.trim() ? args.icon.trim() : null;
      folders.push({ id, name: args.name, parent_id: args.parentId ?? "", created_at: Date.now(), color, icon });
      changed();
      return id;
    }

    case "update_folder": {
      const f = folders.find((x) => x.id === args.id);
      if (!f) throw new Error("folder not found");
      if (typeof args.name === "string") {
        const name = args.name.trim();
        if (!name) throw new Error("folder name cannot be empty");
        f.name = name;
      }
      if (args.clearColor) {
        f.color = null;
      } else if (args.color !== undefined) {
        f.color = typeof args.color === "string" && args.color.trim() ? args.color.trim() : null;
      }
      if (args.clearIcon) {
        f.icon = null;
      } else if (args.icon !== undefined) {
        f.icon = typeof args.icon === "string" && args.icon.trim() ? args.icon.trim() : null;
      }
      changed();
      return null;
    }

    case "rename_folder":
      folders.find((f) => f.id === args.id)!.name = args.name;
      changed();
      return null;

    case "move_folder":
      folders.find((f) => f.id === args.id)!.parent_id = args.parentId ?? "";
      changed();
      return null;

    case "delete_folder": {
      const f = folders.find((x) => x.id === args.id);
      const fallbackParent = f?.parent_id ?? "";
      for (const child of folders) {
        if (child.parent_id === args.id) child.parent_id = fallbackParent;
      }
      for (const n of notes.values()) {
        if (n.row.folder_id === args.id) n.row.folder_id = "";
      }
      folders.splice(folders.findIndex((x) => x.id === args.id), 1);
      changed();
      return null;
    }

    case "list_tags": {
      const counts = new Map<string, number>();
      for (const n of notes.values()) {
        if (n.row.deleted_at != null) continue;
        for (const t of n.row.tags) counts.set(t, (counts.get(t) ?? 0) + 1);
      }
      const list: TagCount[] = [...counts.entries()].map(([tag, count]) => ({ tag, count }));
      return list.sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag));
    }

    case "add_note_tag": {
      const store = args.vault ? vnotes : notes;
      const n = store.get(args.id);
      if (n && args.tag && !n.row.tags.includes(args.tag)) {
        n.row.tags = [...n.row.tags, args.tag];
        if (args.vault) vaultEvent("vault_changed");
        else changed();
      }
      return null;
    }

    case "remove_note_tag": {
      const store = args.vault ? vnotes : notes;
      const n = store.get(args.id);
      if (n) {
        n.row.tags = n.row.tags.filter((x) => x !== args.tag);
        if (args.vault) vaultEvent("vault_changed");
        else changed();
      }
      return null;
    }

    case "move_note_to_vault": {
      if (!vault.exists || !vault.unlocked) throw "Сейф закрыт";
      const src = notes.get(args.id);
      if (!src) throw "Заметка не найдена";
      const newId = crypto.randomUUID();
      const doc = new LoroDoc();
      doc.import(src.doc.export({ mode: "snapshot" }));
      vnotes.set(newId, {
        doc,
        row: { ...src.row, id: newId, folder_id: "", updated_at: Date.now() },
      });
      notes.delete(args.id);
      changed();
      tasksChanged();
      vaultEvent("vault_changed");
      return newId;
    }

    case "list_quick_tasks":
      return quickTasks.toSorted((a, b) => b.created_at - a.created_at);

    case "create_quick_task": {
      const id = crypto.randomUUID();
      const now = Date.now();
      quickTasks.unshift({
        id,
        text: args.text,
        due: args.due ?? null,
        done: false,
        created_at: now,
        updated_at: now,
      });
      tasksChanged();
      return id;
    }

    case "update_quick_task": {
      const qt = quickTasks.find((x) => x.id === args.id);
      if (qt) {
        if (args.text != null) qt.text = args.text;
        if (args.clearDue) qt.due = null;
        else if (args.due != null) qt.due = args.due;
        if (args.done != null) qt.done = args.done;
        qt.updated_at = Date.now();
        tasksChanged();
      }
      return null;
    }

    case "delete_quick_task": {
      const idx = quickTasks.findIndex((x) => x.id === args.id);
      if (idx >= 0) quickTasks.splice(idx, 1);
      tasksChanged();
      return null;
    }

    case "clear_completed_quick_tasks": {
      const today: string = args.today ?? todayIso();
      let removed = 0;
      for (let i = quickTasks.length - 1; i >= 0; i--) {
        const q = quickTasks[i];
        if (!q.done) continue;
        const match =
          args.scope === "all" ||
          args.scope === "inbox" ||
          (args.scope === "today" && q.due !== null && q.due <= today) ||
          (args.scope === "upcoming" && q.due !== null && q.due > today);
        if (match) {
          quickTasks.splice(i, 1);
          removed++;
        }
      }
      if (removed > 0) tasksChanged();
      return removed;
    }

    case "list_note_checklists": {
      const out: NoteChecklist[] = [];
      for (const n of notes.values()) {
        if (n.row.deleted_at != null) continue;
        const items = extractTaskItems(n.doc);
        const hasTaskList = items.length > 0 || JSON.stringify(n.doc.getMap("doc").toJSON()).includes('"taskList"');
        if (hasTaskList) {
          out.push({
            note_id: n.row.id,
            note_title: n.row.title,
            folder_id: n.row.folder_id,
            updated_at: n.row.updated_at,
            items,
          });
        }
      }
      return out.sort((a, b) => b.updated_at - a.updated_at);
    }

    case "toggle_note_check_item": {
      const n = notes.get(args.noteId);
      if (!n) return null;
      const found = findTaskMap(n.doc, args.itemIdx);
      if (found) {
        const attrs = found.map.getOrCreateContainer("attributes", new LoroMap());
        attrs.set("checked", !Boolean(attrs.get("checked")));
        n.doc.commit();
        reindex(args.noteId);
        noteUpdated(args.noteId, n.doc);
        tasksChanged();
        changed();
      }
      return null;
    }

    case "set_note_check_due": {
      const n = notes.get(args.noteId);
      if (!n) return null;
      const found = findTaskMap(n.doc, args.itemIdx);
      if (found) {
        const attrs = found.map.getOrCreateContainer("attributes", new LoroMap());
        if (args.due) attrs.set("due", args.due);
        else attrs.delete("due");
        n.doc.commit();
        noteUpdated(args.noteId, n.doc);
        tasksChanged();
      }
      return null;
    }

    case "add_note_check_item": {
      const n = notes.get(args.noteId);
      if (!n) return null;
      const root = n.doc.getMap("doc");
      if (!root.get("nodeName")) root.set("nodeName", "doc");
      const ch = root.getOrCreateContainer("children", new LoroList());
      let tl: LoroList | null = null;
      for (let i = ch.length - 1; i >= 0; i--) {
        const child = ch.get(i);
        if (child instanceof LoroMap && child.get("nodeName") === "taskList") {
          tl = child.getOrCreateContainer("children", new LoroList());
          break;
        }
      }
      if (!tl) tl = mkNode(ch, "taskList");
      mkTextPara(
        mkNode(tl, "taskItem", { checked: false, ...(args.due ? { due: args.due } : {}) }),
        "paragraph",
        args.text,
      );
      n.doc.commit();
      reindex(args.noteId);
      noteUpdated(args.noteId, n.doc);
      tasksChanged();
      changed();
      return null;
    }

    case "clear_note_completed_items": {
      const n = notes.get(args.noteId);
      if (!n) return 0;
      let removed = 0;
      const sweep = (list: LoroList) => {
        for (let i = list.length - 1; i >= 0; i--) {
          const child = list.get(i);
          if (!(child instanceof LoroMap)) continue;
          if (child.get("nodeName") === "taskItem") {
            const attrs = child.get("attributes");
            if (attrs instanceof LoroMap && Boolean(attrs.get("checked"))) {
              list.delete(i, 1);
              removed++;
              continue;
            }
          }
          const sub = child.get("children");
          if (sub instanceof LoroList) sweep(sub);
        }
      };
      const ch = n.doc.getMap("doc").get("children");
      if (ch instanceof LoroList) sweep(ch);
      if (removed > 0) {
        n.doc.commit();
        reindex(args.noteId);
        noteUpdated(args.noteId, n.doc);
        tasksChanged();
        changed();
      }
      return removed;
    }

    case "create_note_list": {
      const id = crypto.randomUUID();
      const doc = new LoroDoc();
      const ch = initDocRoot(doc);
      mkTextPara(ch, "heading", args.title, { level: 1 });
      mkNode(ch, "taskList");
      doc.commit();
      notes.set(id, {
        doc,
        row: {
          id,
          folder_id: args.folder ?? "",
          title: args.title,
          snippet: "",
          created_at: Date.now(),
          updated_at: Date.now(),
          pinned: false,
          deleted_at: null,
          has_attachments: false,
          has_pdf: false,
          tags: [],
          thumb_hash: null,
          thumb_key: null,
          thumb_mime: null,
          pdf_match: null,
          source: "",
        },
      });
      changed();
      tasksChanged();
      return id;
    }

    case "pdf_text_preview":
      return pdfTexts.get(args.hash) ?? null;

    case "devices":
      return [
        { id: "mockdevice0000", name: "Браузер (mock)", added_at: Date.now(), is_self: true, online: true },
        { id: "phone", name: "OnePlus 15", added_at: Date.now() - 86400e3, is_self: false, online: true },
      ];
    case "invite_code":
      return "NP1-MOCKCODEMOCKCODEMOCKCODEMOCKCODEMOCKCODEMOCKCODE";
    case "join":
      return "Mac";
    case "scan_qr":
      return null;
    case "save_text_file": {
      const name = String(args?.name || "Notes-P2P-Recovery.html");
      const content = String(args?.content ?? "");
      const mime = String(args?.mime || "text/html");
      const url = URL.createObjectURL(new Blob([content], { type: mime }));
      const link = document.createElement("a");
      link.href = url;
      link.download = name;
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 10_000);
      return name;
    }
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
    case "drag_attachment":
      return null;

    case "vault_status":
      return { ...vault };
    case "vault_create": {
      Object.assign(vault, { exists: true, unlocked: true });
      vaultEvent("vault_changed");
      const words24 =
        "abandon ability able about above absent absorb abstract absurd abuse access accident account accuse achieve acid acoustic acquire across act action actor actress actual".split(
          " ",
        );
      const count = args?.words === 24 ? 24 : 12;
      return words24.slice(0, count).join(" ");
    }
    case "vault_regenerate_recovery": {
      if (!vault.exists || !vault.unlocked) throw "Сейф закрыт";
      if (args?.password !== "password123") throw "Неверный мастер-пароль";
      const words24 =
        "zoo zero zone youth young you witness wing window width wide who whisper whip wheel whale west well welcome weird week wedding wear weapon".split(
          " ",
        );
      const count = args?.words === 24 ? 24 : 12;
      return words24.slice(0, count).join(" ");
    }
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
      let rows = [...vnotes.values()]
        .map((n) => n.row)
        .filter((r) => (args.trash ? r.deleted_at != null : r.deleted_at == null));
      if (args.query) {
        const q = String(args.query).toLowerCase();
        rows = rows.filter((r) => (r.title + " " + r.snippet).toLowerCase().includes(q));
      }
      return rows.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated_at - a.updated_at);
    }
    case "vault_create_note": {
      const id = crypto.randomUUID();
      vnotes.set(id, {
        doc: new LoroDoc(),
        row: {
          id,
          folder_id: "",
          title: "",
          snippet: "",
          created_at: Date.now(),
          updated_at: Date.now(),
          pinned: false,
          deleted_at: null,
          has_attachments: false,
          has_pdf: false,
          tags: [],
          thumb_hash: null,
          thumb_key: null,
          thumb_mime: null,
          pdf_match: null,
          source: "",
        },
      });
      return id;
    }
    case "vault_note_snapshot":
      lastVault = args.id;
      return vnotes.get(args.id)!.doc.export({ mode: "snapshot" }).buffer;
    case "vault_push_update": {
      const n = vnotes.get(lastVault)!;
      n.doc.import(args instanceof Uint8Array ? args : new Uint8Array(args));
      const json = n.doc.getMap("doc").toJSON();
      const out: string[] = [];
      lines(json, out);
      const ls = out.map((x) => x.trim()).filter(Boolean);
      n.row.title = ls[0] ?? "";
      n.row.snippet = ls.slice(1).join(" ").slice(0, 120);
      const str = JSON.stringify(json);
      n.row.has_attachments = str.includes('"attachment"');
      n.row.has_pdf = n.row.has_attachments && (str.includes(".pdf") || str.includes("application/pdf"));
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
    case "set_screen_protected":
      return undefined;
    case "check_for_update":
      return null;
    case "install_update":
      return { started: false, needsInstallPermission: false, message: "Mock mode" };

    case "voice_models":
      return voiceModels.map((m) => ({ ...m }));

    case "voice_download_model": {
      const m = voiceModels.find((x) => x.id === args.id);
      if (!m || m.downloading) return null;
      m.downloading = true;
      let pct = 0;
      const timer = setInterval(() => {
        pct += 16;
        if (pct < 100) {
          emit("voice-download-progress", {
            id: m.id,
            downloaded_bytes: Math.round((m.size_bytes * pct) / 100),
            total_bytes: m.size_bytes,
            phase: "downloading",
            error: null,
          } satisfies VoiceDownloadProgress);
          return;
        }
        clearInterval(timer);
        voiceDownloadTimers.delete(m.id);
        emit("voice-download-progress", {
          id: m.id,
          downloaded_bytes: m.size_bytes,
          total_bytes: m.size_bytes,
          phase: "verifying",
          error: null,
        } satisfies VoiceDownloadProgress);
        setTimeout(() => {
          emit("voice-download-progress", {
            id: m.id,
            downloaded_bytes: m.size_bytes,
            total_bytes: m.size_bytes,
            phase: "extracting",
            error: null,
          } satisfies VoiceDownloadProgress);
          setTimeout(() => {
            m.downloading = false;
            m.installed = true;
            if (!voiceModels.some((x) => x.active)) {
              m.active = true;
            }
            emit("voice-download-progress", {
              id: m.id,
              downloaded_bytes: m.size_bytes,
              total_bytes: m.size_bytes,
              phase: "done",
              error: null,
            } satisfies VoiceDownloadProgress);
          }, 220);
        }, 220);
      }, 150);
      voiceDownloadTimers.set(m.id, timer);
      return null;
    }

    case "voice_cancel_download": {
      const timer = voiceDownloadTimers.get(args.id);
      if (timer) {
        clearInterval(timer);
        voiceDownloadTimers.delete(args.id);
      }
      const m = voiceModels.find((x) => x.id === args.id);
      if (m) m.downloading = false;
      return null;
    }

    case "voice_delete_model": {
      const m = voiceModels.find((x) => x.id === args.id);
      if (m) {
        const wasActive = m.active;
        m.installed = false;
        m.active = false;
        if (wasActive) {
          const fallback = voiceModels.find((x) => x.installed);
          if (fallback) fallback.active = true;
        }
      }
      return null;
    }

    case "voice_select_model": {
      const m = voiceModels.find((x) => x.id === args.id && x.installed);
      if (!m) throw "Model not installed";
      for (const item of voiceModels) item.active = item.id === m.id;
      return null;
    }

    case "voice_start": {
      const active = voiceModels.find((x) => x.installed && x.active) ?? voiceModels.find((x) => x.installed);
      if (!active) {
        throw "NO_LOCAL_MODEL: No local STT model installed";
      }
      if (!active.active) active.active = true;
      voiceRecording = true;
      voiceRecordStart = Date.now();
      stopMockVoiceTimers();
      voiceLevelTimer = setInterval(() => {
        if (!voiceRecording) return;
        const level = 0.2 + Math.random() * 0.78;
        emit("voice-level", { level });
      }, 95);
      if (args.autoStop) {
        voiceAutoStopTimer = setTimeout(() => {
          if (voiceRecording) emit("voice-autostop", {});
        }, 18_000);
      }
      return { permission_prompted: false } satisfies VoiceStartResult;
    }

    case "voice_stop": {
      voiceRecording = false;
      stopMockVoiceTimers();
      const duration_ms = Math.max(400, Date.now() - voiceRecordStart);
      const active = voiceModels.find((x) => x.installed && x.active) ?? voiceModels[0];
      await new Promise((r) => setTimeout(r, 450));
      const text = MOCK_TRANSCRIPTS[mockSampleIdx++ % MOCK_TRANSCRIPTS.length];
      let attachment: VoiceResult["attachment"] = null;
      if (args.saveAudio) {
        const wav = buildMockWav(Math.min(4, Math.max(1.2, duration_ms / 1000)));
        const hash = crypto.randomUUID();
        blobs.set(hash, wav);
        const now = new Date();
        const hh = String(now.getHours()).padStart(2, "0");
        const mm = String(now.getMinutes()).padStart(2, "0");
        attachment = {
          hash,
          key: "mock-audio-key",
          size: wav.length,
          name: `voice_${hh}-${mm}.wav`,
          mime: "audio/wav",
        };
      }
      const baseToday = String(args.todayIso || todayIso());
      return {
        text,
        duration_ms,
        model_id: active.id,
        attachment,
        structured: evaluateMockVoiceRules(text, baseToday),
      } satisfies VoiceResult;
    }

    case "voice_cancel":
      voiceRecording = false;
      stopMockVoiceTimers();
      return null;

    case "voice_get_rules":
      return cloneRulesConfig(voiceRulesConfig);

    case "voice_save_rules": {
      voiceRulesConfig = sanitizeRulesConfig(args.config as VoiceRulesConfig);
      return cloneRulesConfig(voiceRulesConfig);
    }

    case "voice_reset_rules": {
      voiceRulesConfig = defaultVoiceRulesConfig();
      return cloneRulesConfig(voiceRulesConfig);
    }

    case "voice_test_rules": {
      const baseToday = String(args.todayIso || todayIso());
      return evaluateMockVoiceRules(String(args.text ?? ""), baseToday);
    }

    case "set_note_source": {
      const store = args.vault ? vnotes : notes;
      const n = store.get(args.id);
      if (n) {
        n.row.source = String(args.source ?? "");
        if (args.vault) vaultEvent("vault_changed");
        else changed();
      }
      return null;
    }

    default:
      return null;
  }
}, { shouldMockEvents: true });
