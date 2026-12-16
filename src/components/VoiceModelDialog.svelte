<script lang="ts">
  import { Lock, X } from "@lucide/svelte";
  import type { VoiceModelInfo } from "../lib/api";
  import { formatSize, formatSpeed, t } from "../lib/i18n";
  import {
    cancelVoiceDownload,
    closeVoiceModelDialog,
    downloadVoiceModel,
    refreshVoiceModels,
    voiceState,
  } from "../lib/voice.svelte";
  import ModalDialog from "./ModalDialog.svelte";

  const FALLBACK_MODELS: VoiceModelInfo[] = [
    {
      id: "gigaam-v3",
      name: "GigaAM v3 e2e (INT8)",
      description: "",
      languages: "RU",
      size_bytes: 224 * 1024 * 1024,
      disk_bytes: 224 * 1024 * 1024,
      recommended: true,
      installed: false,
      active: false,
      downloading: false,
    },
    {
      id: "parakeet-v3",
      name: "Parakeet TDT 0.6B v3 (INT8)",
      description: "",
      languages: "RU + 24",
      size_bytes: 480 * 1024 * 1024,
      disk_bytes: 670 * 1024 * 1024,
      recommended: false,
      installed: false,
      active: false,
      downloading: false,
    },
  ];

  let selectedId = $state("gigaam-v3");

  $effect(() => {
    if (voiceState.modelDialogOpen) {
      void refreshVoiceModels();
      const rec = voiceState.models.find((m) => m.recommended) ?? voiceState.models[0];
      if (rec) selectedId = rec.id;
    }
  });

  const modelList = $derived(voiceState.models.length > 0 ? voiceState.models : FALLBACK_MODELS);
  const activeDownload = $derived(
    modelList.find((m) => m.downloading || (voiceState.downloadProgress[m.id] && voiceState.downloadProgress[m.id].phase !== "done" && voiceState.downloadProgress[m.id].phase !== "error")),
  );
  const targetModel = $derived(
    activeDownload ?? modelList.find((m) => m.id === selectedId) ?? modelList[0],
  );
  const progress = $derived(
    activeDownload ? voiceState.downloadProgress[activeDownload.id] : voiceState.downloadProgress[selectedId],
  );
  const isDownloading = $derived(Boolean(activeDownload));
  const isConnecting = $derived(
    isDownloading && (!progress || (progress.phase === "downloading" && progress.downloaded_bytes === 0)),
  );
  const speedBps = $derived(
    activeDownload ? voiceState.downloadSpeedBps[activeDownload.id] : voiceState.downloadSpeedBps[selectedId],
  );
  const dlErr = $derived(
    !isDownloading
      ? (voiceState.downloadErrors[selectedId] ?? Object.values(voiceState.downloadErrors).find(Boolean) ?? null)
      : null,
  );

  const pct = $derived.by(() => {
    if (!progress) return 0;
    if (progress.phase === "verifying" || progress.phase === "extracting" || progress.phase === "done") return 100;
    const total = progress.total_bytes ?? activeDownload?.size_bytes ?? targetModel?.size_bytes ?? 0;
    if (!total || total <= 0) return 0;
    return Math.min(100, Math.round((progress.downloaded_bytes / total) * 100));
  });

  function modelTitle(m: VoiceModelInfo): string {
    if (m.id === "gigaam-v3") return t("voice.model.gigaam.name");
    if (m.id === "parakeet-v3") return t("voice.model.parakeet.name");
    return m.name;
  }

  function modelShortDesc(m: VoiceModelInfo): string {
    if (m.id === "gigaam-v3") return t("voice.model.gigaam.shortDesc");
    if (m.id === "parakeet-v3") return t("voice.model.parakeet.shortDesc");
    return m.description;
  }

  function progressLabel(): string {
    const m = activeDownload ?? modelList.find((x) => x.id === selectedId);
    const name = m ? modelTitle(m) : selectedId;
    if (progress?.phase === "verifying") return t("voice.dialogVerifying");
    if (progress?.phase === "extracting") return t("voice.dialogExtracting");
    if (progress?.phase === "done") return t("voice.dialogDoneStarting");
    return t("voice.dialogDownloading", { name });
  }

  function handleCancel() {
    if (activeDownload) {
      void cancelVoiceDownload(activeDownload.id);
    }
    closeVoiceModelDialog();
  }

  function handleStartDownload() {
    if (isDownloading) return;
    void downloadVoiceModel(selectedId);
  }
</script>

{#if voiceState.modelDialogOpen}
  <ModalDialog
    open={true}
    onclose={handleCancel}
    titleId="voice-model-dlg-title"
    maxWidthClass="max-w-md"
    lightDismiss={!isDownloading}
  >
    <div class="flex flex-col gap-3">
      <div class="flex items-center justify-between gap-2">
        <h3 id="voice-model-dlg-title" class="text-[15.5px] font-bold">
          {voiceState.modelDialogMode === "vault" ? t("voice.dialogVaultTitle") : t("voice.dialogTitle")}
        </h3>
        <button
          type="button"
          class="close-btn"
          aria-label={t("common.close")}
          onclick={handleCancel}
        >
          <X size={15} />
        </button>
      </div>

      {#if voiceState.modelDialogMode === "vault"}
        <div class="warn-card">
          <Lock size={15} class="mt-0.5 shrink-0" />
          <span>{t("voice.dialogVaultWarn")}</span>
        </div>
        <p class="m-0 text-[12.5px] leading-relaxed" style="color: var(--fg-dim)">
          {t("voice.dialogVaultPrompt")}
        </p>
      {:else}
        <p class="m-0 text-[12.5px] leading-relaxed" style="color: var(--fg-dim)">
          {t("voice.dialogOfflineDesc")}
        </p>
      {/if}

      <div class="flex flex-col gap-2" role="radiogroup" aria-labelledby="voice-model-dlg-title">
        {#each modelList as m (m.id)}
          {@const selected = selectedId === m.id}
          <button
            type="button"
            class="choice-card"
            class:selected
            role="radio"
            aria-checked={selected}
            disabled={isDownloading}
            onclick={() => (selectedId = m.id)}
          >
            <div class="flex items-center justify-between gap-2">
              <strong class="text-[13.5px]">{modelTitle(m)}</strong>
              <span class="badge" class:rec={m.recommended}>
                {#if m.recommended}
                  {t("voice.recBadge")} · {formatSize(m.size_bytes)}
                {:else}
                  {m.languages} · {formatSize(m.size_bytes)}
                {/if}
              </span>
            </div>
            <span class="text-xs leading-snug" style="color: var(--fg-dim)">{modelShortDesc(m)}</span>
          </button>
        {/each}
      </div>

      {#if isDownloading || progress?.phase === "done"}
        {@const dl = progress?.downloaded_bytes ?? 0}
        {@const total = progress?.total_bytes ?? targetModel?.size_bytes ?? 0}
        <div class="flex flex-col gap-1">
          <div class="flex items-center justify-between gap-2 text-[11.5px]" style="color: var(--fg-dim)">
            <span class="min-w-0 truncate tabular-nums">
              {#if isConnecting}
                {t("settings.voicePhaseConnecting")}
              {:else if !progress || progress.phase === "downloading"}
                {progressLabel()} {pct}%{speedBps ? ` · ${formatSpeed(speedBps)}` : ""}
              {:else}
                {progressLabel()}
              {/if}
            </span>
            <span class="shrink-0 tabular-nums">
              {#if isConnecting}
                {total > 0 ? formatSize(total) : ""}
              {:else if total > 0}
                {formatSize(dl)} / {formatSize(total)}
              {:else}
                {pct}%
              {/if}
            </span>
          </div>
          <progress
            class="np-progress"
            value={isConnecting || progress?.phase === "verifying" || progress?.phase === "extracting" ? undefined : pct}
            max={100}
          ></progress>
        </div>
      {:else if dlErr}
        <div
          class="rounded-lg px-2.5 py-2 text-[12px] leading-snug break-words"
          role="alert"
          style="background: var(--danger-soft); color: var(--danger-soft-fg)"
        >
          {dlErr}
        </div>
      {/if}

      <div class="mt-1 flex justify-end gap-2">
        <button
          type="button"
          class="btn-secondary"
          onclick={handleCancel}
        >
          {t("common.cancel")}
        </button>
        <button
          type="button"
          class="btn-primary"
          disabled={isDownloading}
          onclick={handleStartDownload}
        >
          {dlErr ? t("settings.voiceRetry") : t("voice.dialogDownloadStart")}
        </button>
      </div>
    </div>
  </ModalDialog>
{/if}

<style>
  .close-btn {
    width: 30px;
    height: 30px;
    border-radius: 9999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .close-btn:hover {
    color: var(--fg);
  }
  .warn-card {
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--warn-soft);
    color: var(--warn-soft-fg);
    padding: 9px 11px;
    font-size: 12px;
    line-height: 1.45;
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .choice-card {
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    text-align: left;
    background: var(--bg);
    transition: border-color 150ms, background 150ms;
  }
  .choice-card:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .choice-card.selected {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .choice-card:disabled {
    opacity: 0.72;
  }
  .badge {
    font-size: 11px;
    font-weight: 500;
    padding: 1px 7px;
    border-radius: 9999px;
    background: var(--bg-hover);
    color: var(--fg-dim);
    white-space: nowrap;
  }
  .badge.rec {
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }
  .btn-primary {
    height: 36px;
    padding: 0 14px;
    border-radius: 8px;
    background: var(--accent);
    color: var(--accent-fg);
    font-size: 13px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .btn-primary:hover:not(:disabled) {
    background: var(--accent-strong);
  }
  .btn-primary:disabled {
    opacity: 0.52;
  }
  .btn-secondary {
    height: 36px;
    padding: 0 13px;
    border-radius: 8px;
    background: var(--bg-elevated);
    color: var(--fg);
    border: 1px solid var(--border);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .btn-secondary:hover {
    background: var(--bg-hover);
  }
</style>
