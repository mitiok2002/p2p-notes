<script lang="ts">
  import ModalDialog from "./ModalDialog.svelte";
  import { confirmState, settleConfirm } from "../lib/confirm.svelte";
  import { t } from "../lib/i18n";

  let cancelBtn: HTMLButtonElement | undefined = $state();

  $effect(() => {
    if (confirmState.current?.danger && cancelBtn) {
      queueMicrotask(() => cancelBtn?.focus());
    }
  });
</script>

{#if confirmState.current}
  {@const c = confirmState.current}
  <ModalDialog
    open={true}
    onclose={() => settleConfirm(false)}
    titleId={c.title ? "confirm-dialog-title" : undefined}
    ariaLabel={c.title ? undefined : c.message}
  >
    {#if c.title}
      <h3 id="confirm-dialog-title" class="mb-2 text-base font-semibold">{c.title}</h3>
    {/if}
    <p class="text-sm leading-relaxed" style="color: var(--fg)">{c.message}</p>
    <div class="mt-5 flex justify-end gap-2">
      <button
        bind:this={cancelBtn}
        type="button"
        class="rounded-lg border px-3.5 py-2 text-sm font-medium transition-[background-color,border-color,color,transform] duration-[140ms] ease-[var(--ease-out)] hover:bg-[var(--bg-hover)] active:scale-[0.97]"
        style="border-color: var(--border); color: var(--fg)"
        onclick={() => settleConfirm(false)}
      >
        {c.cancelLabel ?? t("common.cancel")}
      </button>
      <button
        type="button"
        class="rounded-lg px-3.5 py-2 text-sm font-semibold transition-[opacity,transform] duration-[140ms] ease-[var(--ease-out)] hover:opacity-90 active:scale-[0.97]"
        style={c.danger
          ? "background: var(--danger-solid); color: var(--danger-fg)"
          : "background: var(--accent); color: var(--accent-fg)"}
        onclick={() => settleConfirm(true)}
      >
        {c.confirmLabel ?? (c.danger ? t("common.delete") : t("common.confirm"))}
      </button>
    </div>
  </ModalDialog>
{/if}
