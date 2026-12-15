<script lang="ts">
  import { untrack } from "svelte";
  import { ChevronLeft, ChevronRight } from "@lucide/svelte";
  import {
    formatCalendarMonth,
    getCalendarGrid,
    parseIsoYearMonth,
    shiftCalendarMonth,
    weekdayHeaders,
  } from "../lib/calendar";
  import { t } from "../lib/i18n";
  import { resolvedLang } from "../lib/prefs";

  let {
    value = null,
    onselect,
  }: {
    value?: string | null;
    onselect: (iso: string) => void;
  } = $props();

  const initYm = untrack(() => parseIsoYearMonth(value));
  let viewYear = $state(initYm.year);
  let viewMonth = $state(initYm.month);
  let lastSyncedValue: string | null | undefined = untrack(() => value);

  $effect(() => {
    const nextVal = value;
    if (nextVal !== lastSyncedValue) {
      lastSyncedValue = nextVal;
      if (nextVal) {
        const ym = parseIsoYearMonth(nextVal);
        viewYear = ym.year;
        viewMonth = ym.month;
      }
    }
  });

  const lang = $derived(resolvedLang());
  const weekStartsMonday = $derived(lang === "ru");
  const headers = $derived(weekdayHeaders(lang));
  const monthLabel = $derived(formatCalendarMonth(viewYear, viewMonth, lang));
  const cells = $derived(getCalendarGrid(viewYear, viewMonth, weekStartsMonday));

  function stepMonth(delta: number) {
    const next = shiftCalendarMonth(viewYear, viewMonth, delta);
    viewYear = next.year;
    viewMonth = next.month;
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
    <div class="mini-cal-title">{monthLabel}</div>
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

  <div class="mini-cal-weekdays">
    {#each headers as w (w)}
      <span class="mini-cal-weekday">{w}</span>
    {/each}
  </div>

  <div class="mini-cal-grid">
    {#each cells as cell (cell.iso)}
      <button
        type="button"
        class="mini-cal-day"
        class:outside={!cell.inMonth}
        class:today={cell.isToday}
        class:selected={value === cell.iso}
        onclick={() => onselect(cell.iso)}
      >
        {cell.day}
      </button>
    {/each}
  </div>
</div>
