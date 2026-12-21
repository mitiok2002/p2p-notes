export type SwipeRowOptions = {
  enabled: boolean;
  maxOffset?: number;
  threshold?: number;
  edgeGuard?: number;
  onSwipeRight?: () => void;
  onSwipeLeft?: () => void;
};

const DIRECTION_LOCK_PX = 10;
const SNAP_BACK_MS = 200;
const SNAP_BACK_EASING = "cubic-bezier(0.22, 1, 0.36, 1)";

/**
 * Svelte action enabling left/right swipe actions on mobile list rows.
 * Attach to the row wrapper container and mark the sliding foreground element
 * with `data-swipe-fg` (falls back to the container node itself).
 * Updates `data-swipe="left" | "right" | ""` and `data-swipe-ready="true" | ""`
 * on the container element so background action panels can reveal cleanly.
 */
export function swipeRow(node: HTMLElement, initialOptions: SwipeRowOptions) {
  let opts = initialOptions;
  let tracking = false;
  let swiping = false;
  let startX = 0;
  let startY = 0;
  let offset = 0;
  let wasReady = false;
  let suppressClick = false;
  let snapTimer: ReturnType<typeof setTimeout> | undefined;
  let suppressTimer: ReturnType<typeof setTimeout> | undefined;

  const getForeground = (): HTMLElement =>
    node.querySelector<HTMLElement>("[data-swipe-fg]") ?? node;

  function setContainerState(dir: "left" | "right" | "", ready: boolean) {
    if (dir) node.dataset.swipe = dir;
    else node.dataset.swipe = "";
    node.dataset.swipeReady = ready ? "true" : "";
  }

  function clearInlineStyles() {
    const fg = getForeground();
    fg.style.transition = "";
    fg.style.transform = "";
    setContainerState("", false);
  }

  function scheduleSuppressClear() {
    clearTimeout(suppressTimer);
    suppressTimer = setTimeout(() => {
      suppressClick = false;
    }, 350);
  }

  function onTouchStart(e: TouchEvent) {
    if (!opts.enabled || e.touches.length !== 1) return;
    if (!opts.onSwipeLeft && !opts.onSwipeRight) return;

    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, select")) return;

    const touch = e.touches[0];
    const edgeGuard = opts.edgeGuard ?? 24;
    if (touch.clientX <= edgeGuard || touch.clientX >= window.innerWidth - edgeGuard) {
      return;
    }

    clearTimeout(snapTimer);
    clearTimeout(suppressTimer);
    suppressClick = false;
    startX = touch.clientX;
    startY = touch.clientY;
    offset = 0;
    wasReady = false;
    tracking = true;
    swiping = false;
  }

  function onTouchMove(e: TouchEvent) {
    if (!tracking || !opts.enabled || e.touches.length !== 1) return;

    const touch = e.touches[0];
    const dx = touch.clientX - startX;
    const dy = touch.clientY - startY;

    if (!swiping) {
      if (Math.abs(dx) < DIRECTION_LOCK_PX && Math.abs(dy) < DIRECTION_LOCK_PX) {
        return;
      }
      if (Math.abs(dy) >= Math.abs(dx)) {
        tracking = false;
        return;
      }
      swiping = true;
      const fg = getForeground();
      fg.style.transition = "none";
    }

    const maxOffset = opts.maxOffset ?? 96;
    const threshold = opts.threshold ?? 68;
    const minX = opts.onSwipeLeft ? -maxOffset : 0;
    const maxX = opts.onSwipeRight ? maxOffset : 0;
    const clamped = Math.max(minX, Math.min(maxX, dx));

    if (clamped === 0 && !offset) {
      // Allow vertical scrolling if user dragged toward a disabled direction
      return;
    }

    if (e.cancelable) e.preventDefault();

    offset = clamped;
    const fg = getForeground();
    fg.style.transform = `translate3d(${offset}px, 0, 0)`;

    const dir: "left" | "right" | "" = offset > 0 ? "right" : offset < 0 ? "left" : "";
    const ready = Math.abs(offset) >= threshold;
    setContainerState(dir, ready);

    if (ready && !wasReady) {
      wasReady = true;
      navigator.vibrate?.(12);
    } else if (!ready && wasReady) {
      wasReady = false;
    }
  }

  function finishTouch(cancelled: boolean) {
    if (!tracking) return;
    tracking = false;
    if (!swiping) return;
    swiping = false;

    const finalOffset = offset;
    const threshold = opts.threshold ?? 68;
    const didMove = Math.abs(finalOffset) > 4;

    if (didMove) {
      suppressClick = true;
      scheduleSuppressClear();
    }

    const fg = getForeground();
    fg.style.transition = `transform ${SNAP_BACK_MS}ms ${SNAP_BACK_EASING}`;
    fg.style.transform = "translate3d(0, 0, 0)";
    node.dataset.swipeReady = "";

    clearTimeout(snapTimer);
    snapTimer = setTimeout(() => {
      clearInlineStyles();
    }, SNAP_BACK_MS);

    offset = 0;
    wasReady = false;

    if (!cancelled) {
      if (finalOffset >= threshold && opts.onSwipeRight) {
        opts.onSwipeRight();
      } else if (finalOffset <= -threshold && opts.onSwipeLeft) {
        opts.onSwipeLeft();
      }
    }
  }

  function onTouchEnd() {
    finishTouch(false);
  }

  function onTouchCancel() {
    finishTouch(true);
  }

  function onClickCapture(e: MouseEvent) {
    if (!suppressClick) return;
    suppressClick = false;
    clearTimeout(suppressTimer);
    e.preventDefault();
    e.stopPropagation();
  }

  setContainerState("", false);
  node.addEventListener("touchstart", onTouchStart, { passive: true });
  node.addEventListener("touchmove", onTouchMove, { passive: false });
  node.addEventListener("touchend", onTouchEnd);
  node.addEventListener("touchcancel", onTouchCancel);
  node.addEventListener("click", onClickCapture, true);

  return {
    update(next: SwipeRowOptions) {
      opts = next;
      if (!opts.enabled) {
        tracking = false;
        swiping = false;
        offset = 0;
        wasReady = false;
        clearTimeout(snapTimer);
        clearInlineStyles();
      }
    },
    destroy() {
      clearTimeout(snapTimer);
      clearTimeout(suppressTimer);
      clearInlineStyles();
      node.removeEventListener("touchstart", onTouchStart);
      node.removeEventListener("touchmove", onTouchMove);
      node.removeEventListener("touchend", onTouchEnd);
      node.removeEventListener("touchcancel", onTouchCancel);
      node.removeEventListener("click", onClickCapture, true);
    },
  };
}
