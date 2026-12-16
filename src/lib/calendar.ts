import { todayIso, t } from "./i18n";
import { resolvedLang } from "./prefs";

export type CalendarCell = {
  iso: string;
  day: number;
  inMonth: boolean;
  isToday: boolean;
};

export function weekdayHeaders(lang: "ru" | "en"): string[] {
  return lang === "ru"
    ? ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
    : ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
}

export function formatCalendarMonth(year: number, month: number, lang: "ru" | "en"): string {
  const raw = new Intl.DateTimeFormat(lang === "ru" ? "ru-RU" : "en-US", {
    month: "long",
    year: "numeric",
  }).format(new Date(year, month, 1));
  return raw.charAt(0).toUpperCase() + raw.slice(1);
}

export function parseIsoYearMonth(iso: string | null): { year: number; month: number } {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec((iso ?? "").trim());
  if (m) {
    const year = Number(m[1]);
    const month = Number(m[2]) - 1;
    const day = Number(m[3]);
    const d = new Date(year, month, day);
    if (d.getFullYear() === year && d.getMonth() === month && d.getDate() === day) {
      return { year, month };
    }
  }
  const now = new Date();
  return { year: now.getFullYear(), month: now.getMonth() };
}

export function shiftCalendarMonth(year: number, month: number, delta: number): { year: number; month: number } {
  const d = new Date(year, month + delta, 1);
  return { year: d.getFullYear(), month: d.getMonth() };
}

export function getCalendarGrid(year: number, month: number, weekStartsMonday: boolean): CalendarCell[] {
  const firstDow = new Date(year, month, 1).getDay();
  const offset = weekStartsMonday ? (firstDow + 6) % 7 : firstDow;
  const today = todayIso();
  const cells: CalendarCell[] = [];
  for (let i = 0; i < 42; i++) {
    const d = new Date(year, month, 1 - offset + i);
    const y = d.getFullYear();
    const m = d.getMonth();
    const day = d.getDate();
    const iso = `${y}-${String(m + 1).padStart(2, "0")}-${String(day).padStart(2, "0")}`;
    cells.push({
      iso,
      day,
      inMonth: y === year && m === month,
      isToday: iso === today,
    });
  }
  return cells;
}

const CHEVRON_LEFT_SVG =
  '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>';
const CHEVRON_RIGHT_SVG =
  '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>';

export function buildMiniCalendarDom(
  selectedIso: string | null,
  onSelect: (iso: string) => void,
): HTMLElement {
  let { year, month } = parseIsoYearMonth(selectedIso);
  const root = document.createElement("div");
  root.className = "mini-cal";

  const render = () => {
    const lang = resolvedLang();
    const weekStartsMonday = lang === "ru";
    root.replaceChildren();

    const head = document.createElement("div");
    head.className = "mini-cal-head";

    const prevBtn = document.createElement("button");
    prevBtn.type = "button";
    prevBtn.className = "mini-cal-nav";
    prevBtn.title = t("calendar.prevMonth");
    prevBtn.setAttribute("aria-label", t("calendar.prevMonth"));
    prevBtn.innerHTML = CHEVRON_LEFT_SVG;
    prevBtn.addEventListener("mousedown", (e) => e.preventDefault());
    prevBtn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const next = shiftCalendarMonth(year, month, -1);
      year = next.year;
      month = next.month;
      render();
    });

    const title = document.createElement("div");
    title.className = "mini-cal-title";
    title.textContent = formatCalendarMonth(year, month, lang);

    const nextBtn = document.createElement("button");
    nextBtn.type = "button";
    nextBtn.className = "mini-cal-nav";
    nextBtn.title = t("calendar.nextMonth");
    nextBtn.setAttribute("aria-label", t("calendar.nextMonth"));
    nextBtn.innerHTML = CHEVRON_RIGHT_SVG;
    nextBtn.addEventListener("mousedown", (e) => e.preventDefault());
    nextBtn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const next = shiftCalendarMonth(year, month, 1);
      year = next.year;
      month = next.month;
      render();
    });

    head.append(prevBtn, title, nextBtn);

    const weekdays = document.createElement("div");
    weekdays.className = "mini-cal-weekdays";
    for (const w of weekdayHeaders(lang)) {
      const span = document.createElement("span");
      span.className = "mini-cal-weekday";
      span.textContent = w;
      weekdays.append(span);
    }

    const grid = document.createElement("div");
    grid.className = "mini-cal-grid";
    for (const cell of getCalendarGrid(year, month, weekStartsMonday)) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "mini-cal-day";
      if (!cell.inMonth) btn.classList.add("outside");
      if (cell.isToday) btn.classList.add("today");
      if (selectedIso === cell.iso) btn.classList.add("selected");
      btn.textContent = String(cell.day);
      btn.addEventListener("mousedown", (e) => e.preventDefault());
      btn.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        onSelect(cell.iso);
      });
      grid.append(btn);
    }

    root.append(head, weekdays, grid);
  };

  render();
  return root;
}
