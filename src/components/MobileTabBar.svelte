<script lang="ts">
  import { CheckSquare, FileText, Laptop, Lock, LockOpen } from "@lucide/svelte";
  import type { View } from "../lib/api";
  import { t } from "../lib/i18n";

  let {
    view,
    openTasksCount = 0,
    vaultOpen = false,
    onlineDevicesCount = 0,
    onselect,
  }: {
    view: View;
    openTasksCount?: number;
    vaultOpen?: boolean;
    onlineDevicesCount?: number;
    onselect: (v: View) => void;
  } = $props();

  const isNotesActive = $derived(
    view.kind === "all" || view.kind === "folder" || view.kind === "trash",
  );
  const isTasksActive = $derived(view.kind === "tasks");
  const isVaultActive = $derived(view.kind === "vault");
  const isDevicesActive = $derived(view.kind === "devices");
  const taskBadge = $derived(openTasksCount > 99 ? "99+" : String(openTasksCount));
</script>

<nav
  class="grid shrink-0 grid-cols-4 border-t text-[11px]"
  style="height: calc(56px + var(--safe-bottom)); padding-bottom: var(--safe-bottom); background: var(--bg-list); border-color: var(--border)"
  aria-label={t("app.name")}
>
  <button
    type="button"
    class="flex min-w-0 flex-col items-center justify-center gap-0.5 px-1 transition-colors"
    style={isNotesActive ? "color: var(--accent-strong); font-weight: 600;" : "color: var(--fg-dim);"}
    aria-current={isNotesActive ? "page" : undefined}
    onclick={() => onselect({ kind: "all" })}
  >
    <FileText size={20} strokeWidth={isNotesActive ? 2.2 : 1.85} />
    <span class="max-w-full truncate">{t("nav.notes")}</span>
  </button>

  <button
    type="button"
    class="flex min-w-0 flex-col items-center justify-center gap-0.5 px-1 transition-colors"
    style={isTasksActive ? "color: var(--accent-strong); font-weight: 600;" : "color: var(--fg-dim);"}
    aria-current={isTasksActive ? "page" : undefined}
    onclick={() => onselect({ kind: "tasks" })}
  >
    <span class="relative inline-flex items-center justify-center">
      <CheckSquare size={20} strokeWidth={isTasksActive ? 2.2 : 1.85} />
      {#if openTasksCount > 0}
        <span
          class="absolute -top-1.5 -right-3 flex h-4 min-w-4 items-center justify-center rounded-full px-1 text-[10px] leading-none font-semibold tabular-nums"
          style="background: var(--accent); color: var(--accent-fg)"
        >
          {taskBadge}
        </span>
      {/if}
    </span>
    <span class="max-w-full truncate">{t("sidebar.tasks")}</span>
  </button>

  <button
    type="button"
    class="flex min-w-0 flex-col items-center justify-center gap-0.5 px-1 transition-colors"
    style={isVaultActive ? "color: var(--accent-strong); font-weight: 600;" : "color: var(--fg-dim);"}
    aria-current={isVaultActive ? "page" : undefined}
    onclick={() => onselect({ kind: "vault" })}
  >
    {#if vaultOpen}
      <LockOpen size={20} strokeWidth={isVaultActive ? 2.2 : 1.85} />
    {:else}
      <Lock size={20} strokeWidth={isVaultActive ? 2.2 : 1.85} />
    {/if}
    <span class="max-w-full truncate">{t("sidebar.vault")}</span>
  </button>

  <button
    type="button"
    class="flex min-w-0 flex-col items-center justify-center gap-0.5 px-1 transition-colors"
    style={isDevicesActive ? "color: var(--accent-strong); font-weight: 600;" : "color: var(--fg-dim);"}
    aria-current={isDevicesActive ? "page" : undefined}
    onclick={() => onselect({ kind: "devices" })}
  >
    <span class="relative inline-flex items-center justify-center">
      <Laptop size={20} strokeWidth={isDevicesActive ? 2.2 : 1.85} />
      {#if onlineDevicesCount > 0}
        <span
          class="absolute -top-0.5 -right-1.5 h-2 w-2 rounded-full"
          style="background: var(--ok); box-shadow: 0 0 0 1.5px var(--bg-list);"
          aria-hidden="true"
        ></span>
      {/if}
    </span>
    <span class="max-w-full truncate">{t("sidebar.devices")}</span>
  </button>
</nav>
