/**
 * Svelte action enabling swipe-down-to-dismiss on mobile bottom sheets.
 * Dragging works from the top handle area or from the sheet body when its
 * scrollable ancestor is scrolled to the top.
 */
export function sheetSwipe(node: HTMLElement, ondismiss: () => void) {
  let dismiss = ondismiss;
  let tracking = false;
  let dragging = false;
  let startY = 0;
  let startX = 0;
  let startTime = 0;
  let lastOffset = 0;
  let scrollEl: HTMLElement | null = null;
  let finishTimer: ReturnType<typeof setTimeout> | undefined;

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
  }

  function onTouchStart(e: TouchEvent) {
    if (e.touches.length !== 1) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("input, textarea, select")) return;
    clearTimeout(finishTimer);
    scrollEl = findScrollableAncestor(target);
    if (scrollEl && scrollEl.scrollTop > 2) return;
    const touch = e.touches[0];
    startX = touch.clientX;
    startY = touch.clientY;
    startTime = performance.now();
    lastOffset = 0;
    tracking = true;
    dragging = false;
  }

  function onTouchMove(e: TouchEvent) {
    if (!tracking || e.touches.length !== 1) return;
    const touch = e.touches[0];
    const dy = touch.clientY - startY;
    const dx = touch.clientX - startX;

    if (!dragging) {
      if (Math.abs(dx) > Math.abs(dy) && Math.abs(dx) > 8) {
        tracking = false;
        return;
      }
      if (dy < -6) {
        tracking = false;
        return;
      }
      if (dy > 8 && (!scrollEl || scrollEl.scrollTop <= 1)) {
        dragging = true;
        node.style.transition = "none";
      } else {
        return;
      }
    }

    if (e.cancelable) e.preventDefault();
    lastOffset = Math.max(0, dy);
    node.style.transform = `translateY(${lastOffset}px)`;
  }

  function endDrag() {
    if (!tracking) return;
    tracking = false;
    if (!dragging) return;
    dragging = false;

    const elapsed = Math.max(1, performance.now() - startTime);
    const velocity = lastOffset / elapsed; // px/ms
    const shouldDismiss = lastOffset > 90 || (lastOffset > 40 && velocity > 0.45);

    if (shouldDismiss) {
      node.style.transition = "transform 160ms ease-in";
      node.style.transform = "translateY(100%)";
      finishTimer = setTimeout(() => {
        clearInlineStyles();
        dismiss();
      }, 160);
    } else {
      node.style.transition = "transform 200ms cubic-bezier(0.22, 1, 0.36, 1)";
      node.style.transform = "translateY(0)";
      finishTimer = setTimeout(clearInlineStyles, 200);
    }
  }

  node.addEventListener("touchstart", onTouchStart, { passive: true });
  node.addEventListener("touchmove", onTouchMove, { passive: false });
  node.addEventListener("touchend", endDrag);
  node.addEventListener("touchcancel", endDrag);

  return {
    update(next: () => void) {
      dismiss = next;
    },
    destroy() {
      clearTimeout(finishTimer);
      clearInlineStyles();
      node.removeEventListener("touchstart", onTouchStart);
      node.removeEventListener("touchmove", onTouchMove);
      node.removeEventListener("touchend", endDrag);
      node.removeEventListener("touchcancel", endDrag);
    },
  };
}
