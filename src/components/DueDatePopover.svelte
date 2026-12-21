<script lang="ts">
  import { tick } from "svelte";
  import { Calendar } from "@lucide/svelte";
  import { t, todayIso } from "../lib/i18n";
  import MiniCalendar from "./MiniCalendar.svelte";

  let {
    value = null,
    onselect,
    triggerLabel,
    triggerTitle,
    triggerClass = "",
    triggerText,
    showClear = true,
  }: {
    value?: string | null;
    onselect: (iso: string | null) => void;
    triggerLabel: string;
    triggerTitle?: string;
    triggerClass?: string;
    triggerText?: string;
    showClear?: boolean;
  } = $props();

  let triggerEl: HTMLButtonElement | undefined = $state();
  let popoverEl: HTMLDivElement | undefined = $state();
  let isOpen = $state(false);
  let wasOpenOnPointerDown = false;

  const presets = $derived([
    { label: t("tasks.today"), iso: todayIso(0) },
    { label: t("tasks.tomorrow"), iso: todayIso(1) },
    { label: t("tasks.in3Days"), iso: todayIso(3) },
  ]);

  function positionPopover() {
    if (!triggerEl || !popoverEl) return;
    const tr = triggerEl.getBoundingClientRect();
    const pr = popoverEl.getBoundingClientRect();
    const vv = window.visualViewport;
    const vvW = vv?.width ?? window.innerWidth;
    const vvH = vv?.height ?? window.innerHeight;
    const vvLeft = vv?.offsetLeft ?? 0;
    const vvTop = vv?.offsetTop ?? 0;
    const pad = 12;
    const gap = 4;
    const popW = pr.width || 248;
    const popH = pr.height || 300;

    const fitsBelow = tr.bottom + gap + popH <= vvTop + vvH - pad;
    const fitsAbove = tr.top - gap - popH >= vvTop + pad;
    const rawTop = fitsBelow || !fitsAbove ? tr.bottom + gap : tr.top - gap - popH;
    const top = Math.max(vvTop + pad, Math.min(rawTop, vvTop + vvH - popH - pad));

    const minLeft = vvLeft + pad;
    const maxLeft = Math.max(minLeft, vvLeft + vvW - popW - pad);
    const left = Math.max(minLeft, Math.min(tr.right - popW, maxLeft));

    popoverEl.style.top = `${Math.round(top)}px`;
    popoverEl.style.left = `${Math.round(left)}px`;
    const originY = fitsBelow || !fitsAbove ? "top" : "bottom";
    const originX = Math.max(0, Math.min(popW, tr.left + tr.width / 2 - left));
    popoverEl.style.transformOrigin = `${Math.round(originX)}px ${originY}`;
  }

  function hide() {
    if (popoverEl?.matches(":popover-open")) {
      popoverEl.hidePopover();
    }
  }

  function toggle() {
    if (wasOpenOnPointerDown) {
      wasOpenOnPointerDown = false;
      return;
    }
    if (!popoverEl) return;
    if (isOpen) {
      hide();
    } else {
      popoverEl.showPopover();
      positionPopover();
    }
  }

  function handleToggle(e: Event) {
    const nextOpen = (e as ToggleEvent).newState === "open";
    const hadFocusInside = Boolean(popoverEl?.contains(document.activeElement));
    isOpen = nextOpen;
    if (nextOpen) {
      positionPopover();
      tick().then(() => {
        positionPopover();
        const firstBtn = popoverEl?.querySelector<HTMLButtonElement>("button");
        firstBtn?.focus();
      });
    } else if (hadFocusInside) {
      triggerEl?.focus();
    }
  }

  function pick(iso: string | null) {
    onselect(iso);
    hide();
    triggerEl?.focus();
  }

  $effect(() => {
    if (!isOpen) return;
    const onResize = () => positionPopover();
    window.addEventListener("resize", onResize);
    window.visualViewport?.addEventListener("resize", onResize);
    window.visualViewport?.addEventListener("scroll", onResize);
    return () => {
      window.removeEventListener("resize", onResize);
      window.visualViewport?.removeEventListener("resize", onResize);
      window.visualViewport?.removeEventListener("scroll", onResize);
    };
  });
</script>

<button
  type="button"
  bind:this={triggerEl}
  class={triggerClass}
  aria-label={triggerLabel}
  title={triggerTitle ?? triggerLabel}
  aria-haspopup="dialog"
  aria-expanded={isOpen}
  onpointerdown={() => {
    wasOpenOnPointerDown = isOpen;
  }}
  onclick={toggle}
>
  <Calendar size={13} />
  {#if triggerText}<span>{triggerText}</span>{/if}
</button>

<div
  bind:this={popoverEl}
  {...{ popover: "auto" } as Record<string, unknown>}
  class="np-popover min-w-[236px]"
  style="max-width: calc(100vw - 24px)"
  role="dialog"
  aria-label={triggerLabel}
  ontoggle={handleToggle}
>
  <div class="flex flex-col gap-0.5">
    {#each presets as p (p.iso)}
      {@const active = value === p.iso}
      <button
        type="button"
        class="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-[var(--bg-hover)]"
        style={active ? "background: var(--bg-sel); color: var(--sel-fg); font-weight: 600;" : "color: var(--fg);"}
        onclick={() => pick(p.iso)}
      >
        <span>{p.label}</span>
      </button>
    {/each}
    {#if showClear && value}
      <button
        type="button"
        class="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-xs transition-colors hover:bg-[var(--bg-hover)]"
        style="color: var(--fg-dim)"
        onclick={() => pick(null)}
      >
        <span>{t("tasks.noDue")}</span>
      </button>
    {/if}
  </div>

  <div class="my-1.5 h-px" style="background: var(--border)"></div>

  <MiniCalendar {value} onselect={(iso) => pick(iso)} />
</div>
