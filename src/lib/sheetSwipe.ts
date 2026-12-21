type Sample = { y: number; t: number };

const VELOCITY_WINDOW_MS = 80;
const FLICK_MIN_OFFSET = 28;
const FLICK_MIN_VELOCITY = 0.5;
const DISMISS_DISTANCE_MAX = 120;
const DISMISS_DISTANCE_RATIO = 0.28;
const DISMISS_MIN_MS = 140;
const DISMISS_MAX_MS = 260;
const SNAP_BACK_MS = 220;
const UPWARD_RUBBER_MAX = 18;
const HANDLE_ZONE_PX = 48;
const SHEET_EASING = "cubic-bezier(0.32, 0.72, 0, 1)";

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true
  );
}

/** Subtle upward rubber-band when pulling past 0; caps asymptotically at ~18px. */
function dampUp(distance: number): number {
  if (distance <= 0) return 0;
  return (distance * UPWARD_RUBBER_MAX) / (distance + UPWARD_RUBBER_MAX * 2.5);
}

function readTranslateY(el: HTMLElement): number {
  const transform = getComputedStyle(el).transform;
  if (!transform || transform === "none") return 0;
  return new DOMMatrixReadOnly(transform).m42;
}

/**
 * Svelte action enabling swipe-down-to-dismiss on mobile bottom sheets.
 * Dragging works from the top handle area or from the sheet body when its
 * scrollable ancestor is scrolled to the top.
 */
export function sheetSwipe(node: HTMLElement, ondismiss: () => void) {
  let dismiss = ondismiss;
  let tracking = false;
  let dragging = false;
  let snappingBack = false;
  let dismissing = false;
  let destroyed = false;
  let inHandleZone = false;
  let startY = 0;
  let startX = 0;
  let baseOffset = 0;
  let lastOffset = 0;
  let samples: Sample[] = [];
  let scrollEl: HTMLElement | null = null;
  let finishTimer: ReturnType<typeof setTimeout> | undefined;

  const getBackdropEl = (): HTMLElement | null =>
    node.parentElement?.classList.contains("sheet-backdrop") ? node.parentElement : null;

  function setDraggingState(active: boolean) {
    const backdrop = getBackdropEl();
    if (active) {
      node.dataset.sheetDragging = "true";
      if (backdrop) backdrop.dataset.sheetDragging = "true";
    } else {
      delete node.dataset.sheetDragging;
      if (backdrop) delete backdrop.dataset.sheetDragging;
    }
  }

  function setBackdropOpacity(opacity: number) {
    const val = Math.max(0, Math.min(1, opacity)).toFixed(3);
    node.style.setProperty("--sheet-backdrop-opacity", val);
    const backdrop = getBackdropEl();
    if (backdrop) backdrop.style.setProperty("--sheet-backdrop-opacity", val);
  }

  function setBackdropDuration(ms: number) {
    const val = `${ms}ms`;
    node.style.setProperty("--sheet-backdrop-duration", val);
    const backdrop = getBackdropEl();
    if (backdrop) backdrop.style.setProperty("--sheet-backdrop-duration", val);
  }

  function clearBackdropStyles() {
    node.style.removeProperty("--sheet-backdrop-opacity");
    node.style.removeProperty("--sheet-backdrop-duration");
    const backdrop = getBackdropEl();
    if (backdrop) {
      backdrop.style.removeProperty("--sheet-backdrop-opacity");
      backdrop.style.removeProperty("--sheet-backdrop-duration");
    }
    setDraggingState(false);
  }

  function recordSample(y: number, t: number) {
    samples.push({ y, t });
    const cutoff = t - VELOCITY_WINDOW_MS;
    while (samples.length > 2 && samples[0].t < cutoff) {
      samples.shift();
    }
  }

  function getVelocityY(now: number): number {
    if (samples.length < 2) return 0;
    const last = samples[samples.length - 1];
    if (now - last.t > VELOCITY_WINDOW_MS) return 0;
    const first = samples[0];
    const dt = last.t - first.t;
    if (dt <= 0) return 0;
    return (last.y - first.y) / dt;
  }

  function findScrollableAncestor(target: HTMLElement | null): HTMLElement | null {
    let cur: HTMLElement | null = target;
    while (cur && cur !== node) {
      const style = getComputedStyle(cur);
      const canScroll =
        (style.overflowY === "auto" || style.overflowY === "scroll") &&
        cur.scrollHeight > cur.clientHeight + 1;
      if (canScroll) return cur;
      cur = cur.parentElement;
    }
    const nodeStyle = getComputedStyle(node);
    if (
      (nodeStyle.overflowY === "auto" || nodeStyle.overflowY === "scroll") &&
      node.scrollHeight > node.clientHeight + 1
    ) {
      return node;
    }
    return null;
  }

  function clearInlineStyles() {
    node.style.transition = "";
    node.style.transform = "";
    node.style.opacity = "";
    node.style.animation = "";
    node.style.willChange = "";
    clearBackdropStyles();
  }

  function updateDragVisuals(offsetY: number) {
    node.style.transform = `translate3d(0, ${offsetY}px, 0)`;
    const sheetHeight = Math.max(node.offsetHeight, 1);
    const progress = Math.max(0, Math.min(1, offsetY / sheetHeight));
    setBackdropOpacity(1 - progress);
  }

  function onTouchStart(e: TouchEvent) {
    if (dismissing || e.touches.length !== 1) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, select")) return;

    const touch = e.touches[0];
    const currentY = readTranslateY(node);
    const rect = node.getBoundingClientRect();
    inHandleZone =
      Boolean(target?.closest(".sheet-handle")) || touch.clientY - rect.top <= HANDLE_ZONE_PX;

    clearTimeout(finishTimer);
    startX = touch.clientX;
    startY = touch.clientY;
    samples = [];
    recordSample(touch.clientY, performance.now());

    if (snappingBack && Math.abs(currentY) > 0.5) {
      // Catch mid-snap-back seamlessly from current rendered position
      snappingBack = false;
      baseOffset = currentY;
      lastOffset = currentY;
      scrollEl = findScrollableAncestor(target);
      tracking = true;
      dragging = true;
      node.style.transition = "none";
      node.style.animation = "none";
      node.style.willChange = "transform";
      setDraggingState(true);
      updateDragVisuals(currentY);
      return;
    }

    scrollEl = findScrollableAncestor(target);
    if (!inHandleZone && scrollEl && scrollEl.scrollTop > 2) return;

    baseOffset = 0;
    lastOffset = 0;
    tracking = true;
    dragging = false;
  }

  function onTouchMove(e: TouchEvent) {
    if (!tracking || dismissing || e.touches.length !== 1) return;
    const touch = e.touches[0];
    const dy = touch.clientY - startY;
    const dx = touch.clientX - startX;
    recordSample(touch.clientY, performance.now());

    if (!dragging) {
      if (Math.abs(dx) > Math.abs(dy) && Math.abs(dx) > 8) {
        tracking = false;
        return;
      }
      const canPullUp = inHandleZone || !scrollEl;
      if (dy < -6 && !canPullUp) {
        tracking = false;
        return;
      }
      const crossedDown = dy > 8 && (inHandleZone || !scrollEl || scrollEl.scrollTop <= 1);
      const crossedUp = dy < -8 && canPullUp;
      if (crossedDown || crossedUp) {
        const liveY = readTranslateY(node);
        baseOffset = Math.abs(liveY) > 0.5 ? liveY : 0;
        startY = touch.clientY;
        samples = [];
        recordSample(touch.clientY, performance.now());
        dragging = true;
        node.style.transition = "none";
        node.style.animation = "none";
        node.style.willChange = "transform";
        setDraggingState(true);
      } else {
        return;
      }
    }

    if (e.cancelable) e.preventDefault();
    const rawY = baseOffset + (touch.clientY - startY);
    lastOffset = rawY < 0 ? -dampUp(-rawY) : rawY;
    updateDragVisuals(lastOffset);
  }

  function endDrag(cancelled: boolean) {
    if (!tracking) return;
    tracking = false;
    if (!dragging) return;
    dragging = false;

    const velocityY = getVelocityY(performance.now());
    const sheetHeight = Math.max(node.offsetHeight, 120);
    const distanceThreshold = Math.min(DISMISS_DISTANCE_MAX, sheetHeight * DISMISS_DISTANCE_RATIO);
    const shouldDismiss =
      !cancelled &&
      (lastOffset > distanceThreshold ||
        (lastOffset > FLICK_MIN_OFFSET && velocityY > FLICK_MIN_VELOCITY));
    const reduced = prefersReducedMotion();

    samples = [];
    setDraggingState(false);

    if (shouldDismiss) {
      dismissing = true;
      snappingBack = false;
      const remaining = Math.max(0, sheetHeight - Math.max(0, lastOffset));
      const speed = Math.max(velocityY, 1.0);
      const duration = reduced
        ? 100
        : Math.max(DISMISS_MIN_MS, Math.min(DISMISS_MAX_MS, Math.round(remaining / speed)));

      setBackdropDuration(duration);
      setBackdropOpacity(0);

      if (reduced) {
        node.style.transition = `opacity ${duration}ms ease-out`;
        node.style.opacity = "0";
      } else {
        node.style.willChange = "transform";
        node.style.transition = `transform ${duration}ms ${SHEET_EASING}`;
        node.style.transform = "translate3d(0, 100%, 0)";
      }

      finishTimer = setTimeout(() => {
        if (destroyed) return;
        dismiss();
        requestAnimationFrame(() => {
          if (destroyed) return;
          dismissing = false;
          clearInlineStyles();
        });
      }, duration);
    } else {
      const duration = reduced ? 0 : SNAP_BACK_MS;
      setBackdropDuration(duration);
      setBackdropOpacity(1);

      if (reduced) {
        snappingBack = false;
        clearInlineStyles();
      } else {
        snappingBack = true;
        node.style.willChange = "transform";
        node.style.transition = `transform ${duration}ms ${SHEET_EASING}`;
        node.style.transform = "translate3d(0, 0, 0)";
        finishTimer = setTimeout(() => {
          if (destroyed) return;
          snappingBack = false;
          clearInlineStyles();
        }, duration);
      }
    }
  }

  function onTouchEnd() {
    endDrag(false);
  }

  function onTouchCancel() {
    endDrag(true);
  }

  node.addEventListener("touchstart", onTouchStart, { passive: true });
  node.addEventListener("touchmove", onTouchMove, { passive: false });
  node.addEventListener("touchend", onTouchEnd);
  node.addEventListener("touchcancel", onTouchCancel);

  return {
    update(next: () => void) {
      dismiss = next;
    },
    destroy() {
      destroyed = true;
      clearTimeout(finishTimer);
      clearInlineStyles();
      node.removeEventListener("touchstart", onTouchStart);
      node.removeEventListener("touchmove", onTouchMove);
      node.removeEventListener("touchend", onTouchEnd);
      node.removeEventListener("touchcancel", onTouchCancel);
    },
  };
}
