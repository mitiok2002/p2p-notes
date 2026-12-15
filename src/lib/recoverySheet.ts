import QRCode from "qrcode";
import { api } from "./api";
import { t, todayIso } from "./i18n";
import { resolvedLang } from "./prefs";

function esc(s: string): string {
  return s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

const SHEET_CSS = `
.np-sheet {
  box-sizing: border-box;
  max-width: 720px;
  margin: 0 auto;
  padding: 20px 24px;
  background: #ffffff;
  color: #142020;
  font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", Roboto, sans-serif;
  font-size: 13px;
  line-height: 1.45;
}
.np-sheet *, .np-sheet *::before, .np-sheet *::after {
  box-sizing: border-box;
}
.np-sheet-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  padding-bottom: 12px;
  border-bottom: 2px solid #0d9488;
}
.np-sheet-brand {
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: #0f766e;
  margin-bottom: 2px;
}
.np-sheet-title {
  margin: 0;
  font-size: 20px;
  font-weight: 700;
  color: #142020;
}
.np-sheet-meta {
  text-align: right;
  font-size: 12px;
  color: #5c6c6c;
}
.np-sheet-badge {
  display: inline-block;
  margin-top: 4px;
  padding: 2px 9px;
  border-radius: 999px;
  background: #e6f4f3;
  color: #0f766e;
  font-size: 11px;
  font-weight: 600;
}
.np-sheet-words {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px 12px;
  margin: 16px 0;
  padding: 14px 16px;
  border: 1px solid #cbd5d5;
  border-radius: 10px;
  background: #f8fafa;
  list-style: none;
}
.np-sheet-word {
  display: flex;
  align-items: baseline;
  gap: 6px;
  padding: 3px 6px;
  border-bottom: 1px dashed #e2e8e8;
  font-family: ui-monospace, "SF Mono", "JetBrains Mono", Menlo, Consolas, monospace;
  font-size: 13px;
  font-weight: 600;
  color: #142020;
}
.np-sheet-idx {
  min-width: 22px;
  font-size: 11px;
  font-weight: 500;
  color: #64748b;
}
.np-sheet-mid {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 16px;
  align-items: stretch;
  margin: 14px 0;
}
.np-sheet-qr-box {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 10px;
  border: 1px solid #cbd5d5;
  border-radius: 10px;
  background: #ffffff;
  width: 176px;
}
.np-sheet-qr {
  display: block;
  width: 144px;
  height: 144px;
}
.np-sheet-qr-cap {
  margin-top: 6px;
  font-size: 10.5px;
  line-height: 1.3;
  text-align: center;
  color: #5c6c6c;
}
.np-sheet-hint-box {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  padding: 12px 14px;
  border: 1.5px dashed #94a3b8;
  border-radius: 10px;
  background: #fcfdfd;
}
.np-sheet-hint-title {
  font-size: 12px;
  font-weight: 600;
  color: #334155;
  margin-bottom: 10px;
}
.np-sheet-hint-line {
  height: 28px;
  border-bottom: 1px solid #cbd5e1;
}
.np-sheet-warn {
  margin-top: 14px;
  padding: 10px 14px;
  border: 1px solid #fecaca;
  border-left: 4px solid #dc2626;
  border-radius: 8px;
  background: #fef2f2;
  color: #7f1d1d;
  font-size: 12px;
}
.np-sheet-warn-title {
  font-weight: 700;
  margin-bottom: 2px;
}
@media print {
  @page {
    size: auto;
    margin: 10mm;
  }
  html, body {
    background: #ffffff !important;
    color: #142020 !important;
    height: auto !important;
  }
  .np-sheet {
    max-width: none;
    padding: 0;
  }
}
`;

async function renderSheetBody(words: string[]): Promise<string> {
  const cleanWords = words.map((w) => w.trim()).filter(Boolean);
  const qrDataUrl = await QRCode.toDataURL(cleanWords.join(" "), {
    margin: 1,
    width: 220,
    errorCorrectionLevel: "M",
  });
  const lang = resolvedLang();
  const locale = lang === "ru" ? "ru-RU" : "en-US";
  const createdStr = new Date().toLocaleDateString(locale, {
    year: "numeric",
    month: "long",
    day: "numeric",
  });
  const strengthBadge =
    cleanWords.length >= 24 ? t("vault.words24Short") : t("vault.words12Short");

  const itemsHtml = cleanWords
    .map(
      (w, i) =>
        `<li class="np-sheet-word"><span class="np-sheet-idx">${i + 1}.</span><span>${esc(w)}</span></li>`,
    )
    .join("");

  return `
<div class="np-sheet">
  <div class="np-sheet-head">
    <div>
      <div class="np-sheet-brand">${esc(t("app.name"))}</div>
      <h1 class="np-sheet-title">${esc(t("sheet.title"))}</h1>
    </div>
    <div class="np-sheet-meta">
      <div>${esc(t("sheet.created", { date: createdStr }))}</div>
      <span class="np-sheet-badge">${esc(strengthBadge)}</span>
    </div>
  </div>

  <ol class="np-sheet-words">${itemsHtml}</ol>

  <div class="np-sheet-mid">
    <div class="np-sheet-qr-box">
      <img class="np-sheet-qr" src="${esc(qrDataUrl)}" alt="${esc(t("sheet.qrTitle"))}" />
      <div class="np-sheet-qr-cap">${esc(t("sheet.qrHint"))}</div>
    </div>
    <div class="np-sheet-hint-box">
      <div class="np-sheet-hint-title">${esc(t("sheet.pwHintTitle"))}</div>
      <div>
        <div class="np-sheet-hint-line"></div>
        <div class="np-sheet-hint-line"></div>
        <div class="np-sheet-hint-line"></div>
      </div>
    </div>
  </div>

  <div class="np-sheet-warn">
    <div class="np-sheet-warn-title">${esc(t("sheet.warningTitle"))}</div>
    <div>${esc(t("sheet.warningBody"))}</div>
  </div>
</div>`.trim();
}

export async function buildRecoverySheetHtml(words: string[]): Promise<string> {
  const lang = resolvedLang();
  const body = await renderSheetBody(words);
  return `<!doctype html>
<html lang="${lang}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>${esc(t("sheet.title"))} — ${esc(t("app.name"))}</title>
  <style>
    html, body { margin: 0; padding: 0; background: #ffffff; color: #142020; }
    ${SHEET_CSS}
  </style>
</head>
<body>
${body}
</body>
</html>
`;
}

export async function printRecoverySheet(words: string[]): Promise<void> {
  const existing = document.getElementById("np-print-sheet");
  if (existing) existing.remove();

  const body = await renderSheetBody(words);
  const container = document.createElement("div");
  container.id = "np-print-sheet";
  const style = document.createElement("style");
  style.textContent = SHEET_CSS;
  container.innerHTML = body;
  container.prepend(style);
  document.body.append(container);

  const img = container.querySelector("img");
  if (img) {
    try {
      await img.decode();
    } catch {
      // best effort
    }
  }

  let cleaned = false;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    window.removeEventListener("afterprint", cleanup);
    clearTimeout(fallbackTimer);
    container.remove();
  };
  const fallbackTimer = setTimeout(cleanup, 60_000);
  window.addEventListener("afterprint", cleanup);

  window.print();
}

export async function saveRecoverySheet(words: string[]): Promise<string | null> {
  const filename = `Notes-P2P-Recovery-${todayIso()}.html`;
  const html = await buildRecoverySheetHtml(words);
  return api.saveTextFile(filename, html, "text/html");
}
