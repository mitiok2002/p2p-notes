<script lang="ts">
  import { onDestroy, type Snippet } from "svelte";

  let {
    open = true,
    onclose,
    titleId,
    ariaLabel,
    maxWidthClass = "max-w-sm",
    fullscreenOnNarrow = false,
    narrow = false,
    lightDismiss = true,
    flush = false,
    children,
  }: {
    open?: boolean;
    onclose: () => void;
    titleId?: string;
    ariaLabel?: string;
    maxWidthClass?: string;
    fullscreenOnNarrow?: boolean;
    narrow?: boolean;
    lightDismiss?: boolean;
    flush?: boolean;
    children: Snippet;
  } = $props();

  let dialogEl: HTMLDialogElement | undefined = $state();
  let destroyed = false;

  onDestroy(() => {
    destroyed = true;
    if (dialogEl?.open) dialogEl.close();
  });

  $effect(() => {
    const el = dialogEl;
    if (!el) return;
    el.setAttribute("closedby", lightDismiss ? "any" : "closerequest");
    if (open && !el.open) {
      el.showModal();
    } else if (!open && el.open) {
      el.close();
    }
  });

  function handleBackdropClick(e: MouseEvent) {
    if (!lightDismiss || !dialogEl?.open || e.target !== dialogEl) return;
    if (e.clientX === 0 && e.clientY === 0 && e.detail === 0) return;
    const rect = dialogEl.getBoundingClientRect();
    const inside =
      e.clientX >= rect.left &&
      e.clientX <= rect.right &&
      e.clientY >= rect.top &&
      e.clientY <= rect.bottom;
    if (!inside) onclose();
  }
</script>

<dialog
  bind:this={dialogEl}
  class="np-dialog {fullscreenOnNarrow && narrow ? 'np-dialog-fullscreen' : maxWidthClass}{flush ? ' np-dialog-flush' : ''}"
  aria-labelledby={titleId}
  aria-label={titleId ? undefined : ariaLabel}
  oncancel={(e) => {
    e.preventDefault();
    onclose();
  }}
  onclose={() => {
    if (open && !destroyed) onclose();
  }}
  onclick={handleBackdropClick}
>
  {@render children()}
</dialog>
