export type SwipeRowOptions = {
  enabled: boolean;
  maxOffset?: number;
  threshold?: number;
  edgeGuard?: number;
  dismissLeft?: boolean;
  dismissRight?: boolean;
  onSwipeRight?: () => void | Promise<void>;
  onSwipeLeft?: () => void | Promise<void>;
};

type Sample = { x: number; t: number };

const DIRECTION_LOCK_PX = 10;
const DEFAULT_MAX_OFFSET = 96;
const DEFAULT_THRESHOLD = 68;
const VELOCITY_WINDOW_MS = 80;
const FLICK_MIN_OFFSET = 32;
const FLICK_MIN_VELOCITY = 0.45;
const SNAP_BACK_MS = 200;
const COLLAPSE_MS = 190;
const SNAP_BACK_EASING = "cubic-bezier(0.23, 1, 0.32, 1)";
const DISMISS_EASING = "cubic-bezier(0.32, 0.72, 0, 1)";

function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true
  );
}

/** Asymptotic rubber-band curve past threshold; never stops dead at a hard wall. */
function damp(extra: number, limit: number): number {
  const abs = Math.abs(extra);
  if (abs === 0 || limit <= 0) return 0;
  return Math.sign(extra) * ((abs * limit) / (abs + limit * 2.2));
}

function readTranslateX(el: HTMLElement): number {
  const transform = getComputedStyle(el).transform;
  if (!transform || transform === "none") return 0;
  return new DOMMatrixReadOnly(transform).m41;
}

/**
 * Svelte action enabling left/right swipe actions on mobile list rows.
 * Attach to the row wrapper container and mark the sliding foreground element
 * with `data-swipe-fg` (falls back to the container node itself).
 * Updates `data-swipe="left" | "right" | ""`, `data-swipe-ready="true" | ""`,
 * and `--swipe-p` (`0..1`) on the container element so background action panels
 * track drag progress smoothly.
 */
export function swipeRow(node: HTMLElement, initialOptions: SwipeRowOptions) {
  let opts = initialOptions;
  let tracking = false;
  let swiping = false;
  let dismissing = false;
  let destroyed = false;
  let startX = 0;
  let startY = 0;
  let baseOffset = 0;
  let offset = 0;
  let wasReady = false;
  let suppressClick = false;
  let samples: Sample[] = [];
  let snapTimer: ReturnType<typeof setTimeout> | undefined;
  let collapseTimer: ReturnType<typeof setTimeout> | undefined;
  let callbackTimer: ReturnType<typeof setTimeout> | undefined;
  let cleanupTimer: ReturnType<typeof setTimeout> | undefined;
  let suppressTimer: ReturnType<typeof setTimeout> | undefined;

  const getForeground = (): HTMLElement =>
    node.querySelector<HTMLElement>("[data-swipe-fg]") ?? node;

  function setContainerState(dir: "left" | "right" | "", ready: boolean) {
    node.dataset.swipe = dir;
    node.dataset.swipeReady = ready ? "true" : "";
  }

  function setProgress(value: number) {
    const clamped = Math.max(0, Math.min(1, value));
    node.style.setProperty("--swipe-p", clamped.toFixed(3));
  }

  function recordSample(x: number, t: number) {
    samples.push({ x, t });
    const cutoff = t - VELOCITY_WINDOW_MS;
    while (samples.length > 2 && samples[0].t < cutoff) {
      samples.shift();
    }
  }

  function getVelocityX(now: number): number {
    if (samples.length < 2) return 0;
    const last = samples[samples.length - 1];
    if (now - last.t > VELOCITY_WINDOW_MS) return 0;
    const first = samples[0];
    const dt = last.t - first.t;
    if (dt <= 0) return 0;
    return (last.x - first.x) / dt;
  }

  function clearMotionTimers() {
    clearTimeout(snapTimer);
    clearTimeout(collapseTimer);
    clearTimeout(callbackTimer);
    clearTimeout(cleanupTimer);
  }

  function clearInlineStyles() {
    const fg = getForeground();
    fg.style.transition = "";
    fg.style.transform = "";
    fg.style.opacity = "";
    fg.style.willChange = "";
    node.style.transition = "";
    node.style.height = "";
    node.style.opacity = "";
    node.style.overflow = "";
    node.style.borderTopColor = "";
    node.style.removeProperty("--swipe-p");
    setContainerState("", false);
  }

  function scheduleSuppressClear() {
    clearTimeout(suppressTimer);
    suppressTimer = setTimeout(() => {
      suppressClick = false;
    }, 350);
  }

  function applyOffset(rawX: number): number {
    const threshold = opts.threshold ?? DEFAULT_THRESHOLD;
    const maxOffset = opts.maxOffset ?? DEFAULT_MAX_OFFSET;
    const extraCap = maxOffset > threshold ? maxOffset - threshold : 32;

    if (rawX < 0 && !opts.onSwipeLeft) return 0;
    if (rawX > 0 && !opts.onSwipeRight) return 0;

    const abs = Math.abs(rawX);
    if (abs <= threshold) return rawX;
    return Math.sign(rawX) * (threshold + damp(abs - threshold, extraCap));
  }

  function onTouchStart(e: TouchEvent) {
    if (!opts.enabled || dismissing || e.touches.length !== 1) return;
    if (!opts.onSwipeLeft && !opts.onSwipeRight) return;

    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, select")) return;

    const touch = e.touches[0];
    const edgeGuard = opts.edgeGuard ?? 24;
    if (touch.clientX <= edgeGuard || touch.clientX >= window.innerWidth - edgeGuard) {
      return;
    }

    const fg = getForeground();
    const currentX = readTranslateX(fg);
    const threshold = opts.threshold ?? DEFAULT_THRESHOLD;

    clearTimeout(snapTimer);
    clearTimeout(suppressTimer);
    suppressClick = false;
    startX = touch.clientX;
    startY = touch.clientY;
    samples = [];
    recordSample(touch.clientX, performance.now());
    tracking = true;

    if (Math.abs(currentX) > 0.5) {
      // Catch mid-snap-back seamlessly from current rendered position
      baseOffset = currentX;
      offset = currentX;
      swiping = true;
      wasReady = Math.abs(currentX) >= threshold;
      fg.style.transition = "none";
      fg.style.willChange = "transform";
      fg.style.transform = `translate3d(${currentX}px, 0, 0)`;
      const dir: "left" | "right" | "" = currentX > 0 ? "right" : "left";
      setContainerState(dir, wasReady);
      setProgress(Math.abs(currentX) / Math.max(1, threshold));
    } else {
      baseOffset = 0;
      offset = 0;
      swiping = false;
      wasReady = false;
    }
  }

  function onTouchMove(e: TouchEvent) {
    if (!tracking || !opts.enabled || dismissing || e.touches.length !== 1) return;

    const touch = e.touches[0];
    const dx = touch.clientX - startX;
    const dy = touch.clientY - startY;
    recordSample(touch.clientX, performance.now());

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
      fg.style.willChange = "transform";
    }

    const nextOffset = applyOffset(baseOffset + dx);
    if (nextOffset === 0 && offset === 0) {
      // Allow vertical scrolling if user dragged toward a disabled direction
      return;
    }

    if (e.cancelable) e.preventDefault();

    offset = nextOffset;
    const fg = getForeground();
    fg.style.transform = `translate3d(${offset}px, 0, 0)`;

    const threshold = opts.threshold ?? DEFAULT_THRESHOLD;
    const dir: "left" | "right" | "" = offset > 0 ? "right" : offset < 0 ? "left" : "";
    const ready = Math.abs(offset) >= threshold;
    setContainerState(dir, ready);
    setProgress(Math.abs(offset) / Math.max(1, threshold));

    if (ready && !wasReady) {
      wasReady = true;
      navigator.vibrate?.(12);
    } else if (!ready && wasReady) {
      wasReady = false;
    }
  }

  function snapBack(fg: HTMLElement) {
    const reduced = prefersReducedMotion();
    node.dataset.swipeReady = "";
    node.dataset.swipe = "";

    if (reduced) {
      clearInlineStyles();
      return;
    }

    fg.style.willChange = "transform";
    fg.style.transition = `transform ${SNAP_BACK_MS}ms ${SNAP_BACK_EASING}`;
    fg.style.transform = "translate3d(0, 0, 0)";

    clearTimeout(snapTimer);
    snapTimer = setTimeout(() => {
      if (!destroyed) clearInlineStyles();
    }, SNAP_BACK_MS);
  }

  function resetIfStillConnected() {
    if (destroyed || !node.isConnected) return;
    dismissing = false;
    clearInlineStyles();
  }

  function dismissRow(
    fg: HTMLElement,
    dirSign: 1 | -1,
    finalOffset: number,
    velocityX: number,
    callback: () => void | Promise<void>,
  ) {
    dismissing = true;
    const reduced = prefersReducedMotion();
    setContainerState(dirSign > 0 ? "right" : "left", false);
    setProgress(1);

    const invoke = () => {
      if (destroyed) return;
      let result: void | Promise<void>;
      try {
        result = callback();
      } catch {
        cleanupTimer = setTimeout(resetIfStillConnected, 120);
        return;
      }
      if (result && typeof result.then === "function") {
        void Promise.resolve(result).finally(() => {
          cleanupTimer = setTimeout(resetIfStillConnected, 180);
        });
      } else {
        cleanupTimer = setTimeout(resetIfStillConnected, 250);
      }
    };

    if (reduced) {
      fg.style.transition = "opacity 100ms ease-out";
      fg.style.opacity = "0";
      node.style.transition = "opacity 100ms ease-out";
      node.style.opacity = "0";
      callbackTimer = setTimeout(invoke, 100);
      return;
    }

    const rowWidth = Math.max(node.offsetWidth, 240);
    const remaining = Math.max(0, rowWidth - Math.abs(finalOffset));
    const speed = Math.max(Math.abs(velocityX), 1.1);
    const slideMs = Math.max(130, Math.min(220, Math.round(remaining / speed)));
    const collapseDelay = Math.round(slideMs * 0.6);

    fg.style.willChange = "transform";
    fg.style.transition = `transform ${slideMs}ms ${DISMISS_EASING}`;
    fg.style.transform = `translate3d(${dirSign * 100}%, 0, 0)`;

    collapseTimer = setTimeout(() => {
      if (destroyed || !node.isConnected) return;
      const rowHeight = node.offsetHeight;
      node.style.height = `${rowHeight}px`;
      node.style.overflow = "hidden";
      node.style.borderTopColor = "transparent";
      void node.offsetHeight;
      node.style.transition = `height ${COLLAPSE_MS}ms ${SNAP_BACK_EASING}, opacity ${COLLAPSE_MS}ms ease-out`;
      node.style.height = "0px";
      node.style.opacity = "0";
      callbackTimer = setTimeout(invoke, COLLAPSE_MS);
    }, collapseDelay);
  }

  function finishTouch(cancelled: boolean) {
    if (!tracking) return;
    tracking = false;
    if (!swiping) return;
    swiping = false;

    const finalOffset = offset;
    const velocityX = getVelocityX(performance.now());
    const threshold = opts.threshold ?? DEFAULT_THRESHOLD;
    const didMove = Math.abs(finalOffset) > 4 || Math.abs(baseOffset) > 0.5;

    if (didMove) {
      suppressClick = true;
      scheduleSuppressClear();
    }

    const alreadyVibrated = wasReady;
    offset = 0;
    baseOffset = 0;
    wasReady = false;
    samples = [];

    const fg = getForeground();
    const commitRight =
      !cancelled &&
      Boolean(opts.onSwipeRight) &&
      (finalOffset >= threshold ||
        (finalOffset >= FLICK_MIN_OFFSET && velocityX >= FLICK_MIN_VELOCITY));
    const commitLeft =
      !cancelled &&
      Boolean(opts.onSwipeLeft) &&
      (finalOffset <= -threshold ||
        (finalOffset <= -FLICK_MIN_OFFSET && velocityX <= -FLICK_MIN_VELOCITY));

    if (commitRight && opts.onSwipeRight) {
      if (!alreadyVibrated) navigator.vibrate?.(12);
      if (opts.dismissRight) {
        dismissRow(fg, 1, finalOffset, velocityX, opts.onSwipeRight);
      } else {
        snapBack(fg);
        void opts.onSwipeRight();
      }
      return;
    }

    if (commitLeft && opts.onSwipeLeft) {
      if (!alreadyVibrated) navigator.vibrate?.(12);
      if (opts.dismissLeft) {
        dismissRow(fg, -1, finalOffset, velocityX, opts.onSwipeLeft);
      } else {
        snapBack(fg);
        void opts.onSwipeLeft();
      }
      return;
    }

    snapBack(fg);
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
        dismissing = false;
        baseOffset = 0;
        offset = 0;
        wasReady = false;
        samples = [];
        clearMotionTimers();
        clearInlineStyles();
      }
    },
    destroy() {
      destroyed = true;
      clearMotionTimers();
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
