<script lang="ts">
  import { tick, untrack } from "svelte";
  import { ChevronLeft, ChevronRight } from "@lucide/svelte";
  import {
    formatCalendarMonth,
    getCalendarGrid,
    parseIsoYearMonth,
    shiftCalendarMonth,
    weekdayHeaders,
    type CalendarCell,
  } from "../lib/calendar";
  import { t, todayIso } from "../lib/i18n";
  import { resolvedLang } from "../lib/prefs";

  let {
    value = null,
    onselect,
  }: {
    value?: string | null;
    onselect: (iso: string) => void;
  } = $props();

  function parseIsoDate(iso: string | null): Date | null {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec((iso ?? "").trim());
    if (!m) return null;
    const year = Number(m[1]);
    const month = Number(m[2]) - 1;
    const day = Number(m[3]);
    const d = new Date(year, month, day);
    if (d.getFullYear() === year && d.getMonth() === month && d.getDate() === day) return d;
    return null;
  }

  function toIsoDate(d: Date): string {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  }

  const initYm = untrack(() => parseIsoYearMonth(value));
  let viewYear = $state(initYm.year);
  let viewMonth = $state(initYm.month);
  let lastSyncedValue: string | null | undefined = untrack(() => value);
  let focusedIso = $state<string>(
    untrack(() => {
      if (parseIsoDate(value)) return value!;
      const today = todayIso();
      const todayYm = parseIsoYearMonth(today);
      if (todayYm.year === initYm.year && todayYm.month === initYm.month) return today;
      return `${initYm.year}-${String(initYm.month + 1).padStart(2, "0")}-01`;
    }),
  );
  let gridEl: HTMLDivElement | undefined = $state();

  $effect(() => {
    const nextVal = value;
    if (nextVal !== lastSyncedValue) {
      lastSyncedValue = nextVal;
      if (nextVal) {
        const ym = parseIsoYearMonth(nextVal);
        viewYear = ym.year;
        viewMonth = ym.month;
        focusedIso = nextVal;
      }
    }
  });

  const lang = $derived(resolvedLang());
  const weekStartsMonday = $derived(lang === "ru");
  const headers = $derived(weekdayHeaders(lang));
  const monthLabel = $derived(formatCalendarMonth(viewYear, viewMonth, lang));
  const cells = $derived(getCalendarGrid(viewYear, viewMonth, weekStartsMonday));
  const rows = $derived.by(() => {
    const out: CalendarCell[][] = [];
    for (let i = 0; i < cells.length; i += 7) {
      out.push(cells.slice(i, i + 7));
    }
    return out;
  });
  const effectiveFocusIso = $derived(
    cells.some((c) => c.iso === focusedIso)
      ? focusedIso
      : (cells.find((c) => c.inMonth && c.isToday)?.iso ??
        cells.find((c) => c.inMonth)?.iso ??
        cells[0]?.iso ??
        ""),
  );
  const fullDateFmt = $derived(
    new Intl.DateTimeFormat(lang === "ru" ? "ru-RU" : "en-US", { dateStyle: "full" }),
  );

  function formatCellAria(iso: string): string {
    const d = parseIsoDate(iso);
    return d ? fullDateFmt.format(d) : iso;
  }

  function stepMonth(delta: number) {
    const next = shiftCalendarMonth(viewYear, viewMonth, delta);
    viewYear = next.year;
    viewMonth = next.month;
  }

  function handleDayKeydown(e: KeyboardEvent, cell: CalendarCell) {
    let targetIso: string | null = null;
    const baseDate = parseIsoDate(cell.iso);
    if (!baseDate) return;

    switch (e.key) {
      case "ArrowLeft": {
        baseDate.setDate(baseDate.getDate() - 1);
        targetIso = toIsoDate(baseDate);
        break;
      }
      case "ArrowRight": {
        baseDate.setDate(baseDate.getDate() + 1);
        targetIso = toIsoDate(baseDate);
        break;
      }
      case "ArrowUp": {
        baseDate.setDate(baseDate.getDate() - 7);
        targetIso = toIsoDate(baseDate);
        break;
      }
      case "ArrowDown": {
        baseDate.setDate(baseDate.getDate() + 7);
        targetIso = toIsoDate(baseDate);
        break;
      }
      case "Home": {
        const idx = cells.findIndex((c) => c.iso === cell.iso);
        if (idx >= 0) targetIso = cells[idx - (idx % 7)]?.iso ?? null;
        break;
      }
      case "End": {
        const idx = cells.findIndex((c) => c.iso === cell.iso);
        if (idx >= 0) targetIso = cells[idx - (idx % 7) + 6]?.iso ?? null;
        break;
      }
      case "PageUp": {
        const next = shiftCalendarMonth(baseDate.getFullYear(), baseDate.getMonth(), -1);
        const maxDay = new Date(next.year, next.month + 1, 0).getDate();
        targetIso = toIsoDate(new Date(next.year, next.month, Math.min(baseDate.getDate(), maxDay)));
        break;
      }
      case "PageDown": {
        const next = shiftCalendarMonth(baseDate.getFullYear(), baseDate.getMonth(), 1);
        const maxDay = new Date(next.year, next.month + 1, 0).getDate();
        targetIso = toIsoDate(new Date(next.year, next.month, Math.min(baseDate.getDate(), maxDay)));
        break;
      }
      default:
        return;
    }

    if (!targetIso) return;
    e.preventDefault();
    focusedIso = targetIso;
    const targetYm = parseIsoYearMonth(targetIso);
    if (e.key === "PageUp" || e.key === "PageDown" || !cells.some((c) => c.iso === targetIso && c.inMonth)) {
      if (targetYm.year !== viewYear || targetYm.month !== viewMonth) {
        viewYear = targetYm.year;
        viewMonth = targetYm.month;
      }
    }
    tick().then(() => {
      const btn = gridEl?.querySelector<HTMLButtonElement>(`[data-iso="${targetIso}"]`);
      btn?.focus();
    });
  }
</script>

<div class="mini-cal">
  <div class="mini-cal-head">
    <button
      type="button"
      class="mini-cal-nav"
      title={t("calendar.prevMonth")}
      aria-label={t("calendar.prevMonth")}
      onclick={() => stepMonth(-1)}
    >
      <ChevronLeft size={14} />
    </button>
    <div class="mini-cal-title" aria-live="polite">{monthLabel}</div>
    <button
      type="button"
      class="mini-cal-nav"
      title={t("calendar.nextMonth")}
      aria-label={t("calendar.nextMonth")}
      onclick={() => stepMonth(1)}
    >
      <ChevronRight size={14} />
    </button>
  </div>

  <div role="grid" aria-label={monthLabel} class="flex flex-col gap-1">
    <div class="mini-cal-weekdays" role="row">
      {#each headers as w (w)}
        <span class="mini-cal-weekday" role="columnheader">{w}</span>
      {/each}
    </div>

    <div class="mini-cal-rows" role="rowgroup" bind:this={gridEl}>
      {#each rows as row, rowIdx (rowIdx)}
        <div class="mini-cal-row" role="row">
          {#each row as cell (cell.iso)}
            <div role="gridcell" class="flex">
              <button
                type="button"
                data-iso={cell.iso}
                class="mini-cal-day"
                class:outside={!cell.inMonth}
                class:today={cell.isToday}
                class:selected={value === cell.iso}
                tabindex={cell.iso === effectiveFocusIso ? 0 : -1}
                aria-label={formatCellAria(cell.iso)}
                aria-pressed={value === cell.iso}
                aria-current={cell.isToday ? "date" : undefined}
                onclick={() => onselect(cell.iso)}
                onkeydown={(e) => handleDayKeydown(e, cell)}
              >
                {cell.day}
              </button>
            </div>
          {/each}
        </div>
      {/each}
    </div>
  </div>
</div>
