//! Local voice recording and offline speech-to-text Tauri integration.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

use notes_ai::{
    active_model_id, apply_voice_rules, delete_model, download_model, encode_wav_16k_mono,
    ensure_active_if_none, list_models, load_rules, pcm16_to_f32, reset_rules, save_rules,
    set_active_model, trim_silence, LocalSttManager, VoiceModelInfo, VoiceRuleResult,
    VoiceRulesConfig, TARGET_SAMPLE_RATE,
};
use serde::Serialize;
use tauri::{Emitter, State};
use zeroize::Zeroizing;

use crate::{blocking, err, AppState, AttachmentInfo, R};

#[derive(Serialize)]
pub struct VoiceStartResult {
    pub permission_prompted: bool,
}

#[derive(Serialize)]
pub struct VoiceResult {
    pub text: String,
    pub duration_ms: u64,
    pub model_id: String,
    pub attachment: Option<AttachmentInfo>,
    pub structured: Option<VoiceRuleResult>,
}

enum RecorderSlot {
    Idle,
    Starting,
    Active(RecorderHandle),
}

pub struct VoiceManager {
    models_dir: PathBuf,
    rules_path: PathBuf,
    stt: Arc<Mutex<LocalSttManager>>,
    rules: Arc<Mutex<VoiceRulesConfig>>,
    downloads: Mutex<HashMap<String, Arc<AtomicBool>>>,
    recorder: Mutex<RecorderSlot>,
}

impl VoiceManager {
    pub fn new(models_dir: PathBuf, rules_path: PathBuf) -> Self {
        notes_ai::cleanup_stale_tmp_dirs(&models_dir);
        let initial_rules = load_rules(&rules_path);
        Self {
            stt: Arc::new(Mutex::new(LocalSttManager::new(models_dir.clone()))),
            models_dir,
            rules_path,
            rules: Arc::new(Mutex::new(initial_rules)),
            downloads: Mutex::new(HashMap::new()),
            recorder: Mutex::new(RecorderSlot::Idle),
        }
    }
}

struct DownloadGuard<'a> {
    downloads: &'a Mutex<HashMap<String, Arc<AtomicBool>>>,
    id: String,
}

impl Drop for DownloadGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut map) = self.downloads.lock() {
            map.remove(&self.id);
        }
    }
}

fn voice_wav_filename() -> String {
    let ms = notes_core::now_ms();
    let date = notes_core::backup::date_string(ms);
    let secs_of_day = ms.div_euclid(1000).rem_euclid(86_400);
    let hh = secs_of_day / 3600;
    let mm = (secs_of_day % 3600) / 60;
    let ss = secs_of_day % 60;
    format!("voice_{date}_{hh:02}-{mm:02}-{ss:02}.wav")
}

// --------------------------------------------------------------------------- desktop audio capture

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod platform_capture {
    use super::*;
    use std::{
        sync::Condvar,
        thread::JoinHandle,
        time::{Duration, Instant},
    };

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use notes_ai::{f32_to_pcm16, resample_to_16k_mono, rms_level, VadConfig, VadTracker};

    const MAX_RECORDING_SECS: usize = 15 * 60;
    const MAX_SAMPLES_16K: usize = TARGET_SAMPLE_RATE as usize * MAX_RECORDING_SECS;
    const LEVEL_INTERVAL: Duration = Duration::from_millis(55);

    #[derive(Clone, Serialize)]
    struct VoiceLevelPayload {
        level: f32,
    }

    struct CaptureShared {
        incoming: Vec<f32>,
        stopped: bool,
    }

    impl Drop for CaptureShared {
        fn drop(&mut self) {
            self.incoming.fill(0.0);
            self.incoming.clear();
        }
    }

    pub struct RecorderHandle {
        stop: Arc<AtomicBool>,
        cancel: Arc<AtomicBool>,
        shared: Arc<(Mutex<CaptureShared>, Condvar)>,
        join: JoinHandle<Result<(Zeroizing<Vec<i16>>, u64), String>>,
    }

    fn push_samples(shared: &Arc<(Mutex<CaptureShared>, Condvar)>, samples: &[f32]) {
        if samples.is_empty() {
            return;
        }
        let (lock, cvar) = &**shared;
        if let Ok(mut guard) = lock.lock() {
            if !guard.stopped {
                guard.incoming.extend_from_slice(samples);
                cvar.notify_one();
            }
        }
    }

    fn build_stream(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        format: cpal::SampleFormat,
        shared: Arc<(Mutex<CaptureShared>, Condvar)>,
    ) -> Result<cpal::Stream, String> {
        let err_cb = |e: cpal::StreamError| {
            tracing::warn!("voice input stream error: {e}");
        };
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_input_stream(
                config,
                move |data: &[f32], _| push_samples(&shared, data),
                err_cb,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                config,
                move |data: &[i16], _| {
                    let mut buf = Zeroizing::new(Vec::with_capacity(data.len()));
                    buf.extend(data.iter().map(|&s| s as f32 / 32768.0));
                    push_samples(&shared, &buf);
                },
                err_cb,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                config,
                move |data: &[u16], _| {
                    let mut buf = Zeroizing::new(Vec::with_capacity(data.len()));
                    buf.extend(data.iter().map(|&s| (s as f32 - 32768.0) / 32768.0));
                    push_samples(&shared, &buf);
                },
                err_cb,
                None,
            ),
            cpal::SampleFormat::I32 => device.build_input_stream(
                config,
                move |data: &[i32], _| {
                    let mut buf = Zeroizing::new(Vec::with_capacity(data.len()));
                    buf.extend(data.iter().map(|&s| (s as f64 / 2_147_483_648.0) as f32));
                    push_samples(&shared, &buf);
                },
                err_cb,
                None,
            ),
            cpal::SampleFormat::F64 => device.build_input_stream(
                config,
                move |data: &[f64], _| {
                    let mut buf = Zeroizing::new(Vec::with_capacity(data.len()));
                    buf.extend(data.iter().map(|&s| s as f32));
                    push_samples(&shared, &buf);
                },
                err_cb,
                None,
            ),
            other => return Err(format!("Unsupported microphone sample format: {other:?}")),
        };
        stream.map_err(|e| format!("Failed to open microphone stream: {e}"))
    }

    pub fn start_recording(
        app: tauri::AppHandle,
        auto_stop: bool,
    ) -> Result<(RecorderHandle, bool), String> {
        crate::platform::ensure_microphone_permission()?;

        let stop = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        let shared = Arc::new((
            Mutex::new(CaptureShared {
                incoming: Vec::new(),
                stopped: false,
            }),
            Condvar::new(),
        ));

        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);

        let thread_stop = stop.clone();
        let thread_cancel = cancel.clone();
        let thread_shared = shared.clone();

        let join = std::thread::Builder::new()
            .name("notes-voice-capture".into())
            .spawn(move || -> Result<(Zeroizing<Vec<i16>>, u64), String> {
                let host = cpal::default_host();
                let Some(device) = host.default_input_device() else {
                    let _ = init_tx.send(Err("No microphone input device found".into()));
                    return Err("No microphone input device found".into());
                };
                let supported = match device.default_input_config() {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        let msg = format!("Failed to query microphone config: {e}");
                        let _ = init_tx.send(Err(msg.clone()));
                        return Err(msg);
                    }
                };
                let sample_format = supported.sample_format();
                let stream_config: cpal::StreamConfig = supported.into();
                let sample_rate = stream_config.sample_rate.0;
                let channels = stream_config.channels;
                let dev_name = device.name().unwrap_or_else(|_| "unknown".into());
                tracing::info!(
                    "voice capture starting: device='{}', rate={} Hz, channels={}, format={:?}",
                    dev_name,
                    sample_rate,
                    channels,
                    sample_format
                );

                let stream = match build_stream(&device, &stream_config, sample_format, thread_shared.clone()) {
                    Ok(s) => s,
                    Err(msg) => {
                        let _ = init_tx.send(Err(msg.clone()));
                        return Err(msg);
                    }
                };
                if let Err(e) = stream.play() {
                    let msg = format!("Failed to start microphone capture: {e}");
                    let _ = init_tx.send(Err(msg.clone()));
                    return Err(msg);
                }
                let _ = init_tx.send(Ok(()));

                let mut samples_16k = Zeroizing::new(Vec::<f32>::new());
                let mut channel_residual = Zeroizing::new(Vec::<f32>::new());
                let mut vad = VadTracker::new(VadConfig::default());
                let mut autostop_emitted = false;
                let mut last_level_emit = Instant::now() - LEVEL_INTERVAL;

                let process_chunk = |raw_chunk: &mut Zeroizing<Vec<f32>>,
                                     channel_residual: &mut Zeroizing<Vec<f32>>,
                                     samples_16k: &mut Zeroizing<Vec<f32>>,
                                     vad: &mut VadTracker,
                                     autostop_emitted: &mut bool,
                                     last_level_emit: &mut Instant,
                                     emit_events: bool|
                 -> Result<bool, String> {
                    if raw_chunk.is_empty() {
                        return Ok(false);
                    }

                    let mut aligned = Zeroizing::new(Vec::new());
                    if channels > 1 {
                        if !channel_residual.is_empty() {
                            aligned.extend_from_slice(channel_residual);
                            channel_residual.fill(0.0);
                            channel_residual.clear();
                        }
                        aligned.extend_from_slice(raw_chunk);
                        let rem = aligned.len() % channels as usize;
                        if rem > 0 {
                            let split = aligned.len() - rem;
                            channel_residual.extend_from_slice(&aligned[split..]);
                            aligned[split..].fill(0.0);
                            aligned.truncate(split);
                        }
                    } else {
                        std::mem::swap(&mut *aligned, raw_chunk);
                    }

                    raw_chunk.fill(0.0);
                    raw_chunk.clear();

                    if aligned.is_empty() {
                        return Ok(false);
                    }

                    let resampled = Zeroizing::new(
                        resample_to_16k_mono(&aligned, sample_rate, channels)
                            .map_err(|e| e.to_string())?,
                    );
                    aligned.fill(0.0);
                    aligned.clear();

                    if resampled.is_empty() {
                        return Ok(false);
                    }

                    let remaining = MAX_SAMPLES_16K.saturating_sub(samples_16k.len());
                    let take = resampled.len().min(remaining);
                    if take > 0 {
                        samples_16k.extend_from_slice(&resampled[..take]);
                    }
                    let capped = samples_16k.len() >= MAX_SAMPLES_16K;

                    if emit_events {
                        let now = Instant::now();
                        if now.duration_since(*last_level_emit) >= LEVEL_INTERVAL {
                            *last_level_emit = now;
                            let level = rms_level(&resampled[..take.max(1).min(resampled.len())]);
                            let _ = app.emit("voice-level", VoiceLevelPayload { level });
                        }
                        if auto_stop && !*autostop_emitted && take > 0 {
                            if vad.push_samples(&resampled[..take]).should_auto_stop {
                                *autostop_emitted = true;
                                let _ = app.emit("voice-autostop", serde_json::json!({}));
                            }
                        }
                        if capped && !*autostop_emitted {
                            *autostop_emitted = true;
                            let _ = app.emit("voice-autostop", serde_json::json!({}));
                        }
                    }

                    Ok(capped)
                };

                loop {
                    let mut raw_chunk = Zeroizing::new(Vec::new());
                    {
                        let (lock, cvar) = &*thread_shared;
                        let mut guard = lock.lock().map_err(|_| "Capture lock poisoned".to_string())?;
                        if guard.incoming.is_empty() && !thread_stop.load(Ordering::Acquire) {
                            let (next_guard, _) = cvar
                                .wait_timeout(guard, LEVEL_INTERVAL)
                                .map_err(|_| "Capture lock poisoned".to_string())?;
                            guard = next_guard;
                        }
                        if !guard.incoming.is_empty() {
                            std::mem::swap(&mut guard.incoming, &mut *raw_chunk);
                        }
                    }

                    if thread_cancel.load(Ordering::Acquire) {
                        raw_chunk.fill(0.0);
                        break;
                    }

                    let capped = process_chunk(
                        &mut raw_chunk,
                        &mut channel_residual,
                        &mut samples_16k,
                        &mut vad,
                        &mut autostop_emitted,
                        &mut last_level_emit,
                        true,
                    )?;

                    if capped || thread_stop.load(Ordering::Acquire) {
                        break;
                    }
                }

                // Mark stopped and drop `stream` so CoreAudio/ALSA/WASAPI stops invoking the callback.
                {
                    let (lock, _) = &*thread_shared;
                    if let Ok(mut guard) = lock.lock() {
                        guard.stopped = true;
                    }
                }
                drop(stream);

                if thread_cancel.load(Ordering::Acquire) {
                    let (lock, _) = &*thread_shared;
                    if let Ok(mut guard) = lock.lock() {
                        guard.incoming.fill(0.0);
                        guard.incoming.clear();
                    }
                    return Ok((Zeroizing::new(Vec::new()), 0));
                }

                // Drain any samples written right before `stream` dropped.
                let mut tail = Zeroizing::new(Vec::new());
                {
                    let (lock, _) = &*thread_shared;
                    if let Ok(mut guard) = lock.lock() {
                        std::mem::swap(&mut guard.incoming, &mut *tail);
                    }
                }
                let _ = process_chunk(
                    &mut tail,
                    &mut channel_residual,
                    &mut samples_16k,
                    &mut vad,
                    &mut autostop_emitted,
                    &mut last_level_emit,
                    false,
                )?;

                let pcm = Zeroizing::new(f32_to_pcm16(&samples_16k));
                let duration_ms = (pcm.len() as u64).saturating_mul(1000) / TARGET_SAMPLE_RATE as u64;
                Ok((pcm, duration_ms))
            })
            .map_err(|e| format!("Failed to spawn capture thread: {e}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok((
                RecorderHandle {
                    stop,
                    cancel,
                    shared,
                    join,
                },
                false,
            )),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(_) => {
                let _ = join.join();
                Err("Capture thread exited before initialization".into())
            }
        }
    }

    pub fn stop_recording(handle: RecorderHandle) -> Result<(Zeroizing<Vec<i16>>, u64), String> {
        handle.stop.store(true, Ordering::Release);
        let (lock, cvar) = &*handle.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stopped = true;
            cvar.notify_all();
        }
        handle
            .join
            .join()
            .map_err(|_| "Voice capture thread panicked".to_string())?
    }

    pub fn cancel_recording(handle: RecorderHandle) {
        handle.cancel.store(true, Ordering::Release);
        handle.stop.store(true, Ordering::Release);
        let (lock, cvar) = &*handle.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stopped = true;
            cvar.notify_all();
        }
        let _ = handle.join.join();
    }
}

#[cfg(target_os = "android")]
mod platform_capture {
    use super::*;
    use tauri_plugin_native::NativeExt;

    pub struct RecorderHandle;

    pub fn start_recording(
        app: tauri::AppHandle,
        auto_stop: bool,
    ) -> Result<(RecorderHandle, bool), String> {
        let permission_prompted = app.native().voice_start_recording(auto_stop)?;
        Ok((RecorderHandle, permission_prompted))
    }

    pub fn stop_recording(
        app: &tauri::AppHandle,
        _handle: RecorderHandle,
    ) -> Result<(Zeroizing<Vec<i16>>, u64), String> {
        let (raw_bytes, duration_ms) = app.native().voice_stop_recording()?;
        let raw_bytes = Zeroizing::new(raw_bytes);
        let mut pcm = Zeroizing::new(Vec::with_capacity(raw_bytes.len() / 2));
        for pair in raw_bytes.chunks_exact(2) {
            pcm.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        Ok((pcm, duration_ms))
    }

    pub fn cancel_recording(app: &tauri::AppHandle) {
        let _ = app.native().voice_cancel_recording();
    }
}

#[cfg(target_os = "ios")]
mod platform_capture {
    use super::*;

    pub struct RecorderHandle;

    pub fn start_recording(
        _app: tauri::AppHandle,
        _auto_stop: bool,
    ) -> Result<(RecorderHandle, bool), String> {
        Err("Voice recording is not supported on iOS yet".into())
    }

    pub fn stop_recording(
        _app: &tauri::AppHandle,
        _handle: RecorderHandle,
    ) -> Result<(Zeroizing<Vec<i16>>, u64), String> {
        Err("Voice recording is not supported on iOS yet".into())
    }
}

use platform_capture::RecorderHandle;

// --------------------------------------------------------------------------- Tauri commands

#[tauri::command]
pub fn voice_models(v: State<'_, VoiceManager>) -> R<Vec<VoiceModelInfo>> {
    let downloads = v
        .downloads
        .lock()
        .map_err(|_| "Download state lock poisoned".to_string())?;
    let active: HashSet<String> = downloads.keys().cloned().collect();
    drop(downloads);
    Ok(list_models(&v.models_dir, &active))
}

#[tauri::command]
pub async fn voice_download_model(
    app: tauri::AppHandle,
    v: State<'_, VoiceManager>,
    id: String,
) -> R<()> {
    notes_ai::models::find_catalog_entry(&id).map_err(err)?;

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = v
            .downloads
            .lock()
            .map_err(|_| "Download state lock poisoned".to_string())?;
        if downloads.contains_key(&id) {
            return Err(format!("Model '{id}' is already downloading"));
        }
        downloads.insert(id.clone(), cancel.clone());
    }

    let _guard = DownloadGuard {
        downloads: &v.downloads,
        id: id.clone(),
    };

    let models_dir = v.models_dir.clone();
    let app_handle = app.clone();
    let cancel_for_progress = cancel.clone();
    tracing::info!("voice model download started: {id}");
    let res = download_model(&models_dir, &id, &cancel, move |progress| {
        if progress.phase == "error" && cancel_for_progress.load(Ordering::Relaxed) {
            return;
        }
        let _ = app_handle.emit("voice-download-progress", progress);
    })
    .await;

    match res {
        Ok(()) => {
            tracing::info!("voice model download finished: {id}");
            ensure_active_if_none(&models_dir, &id).map_err(err)?;
            Ok(())
        }
        Err(_) if cancel.load(Ordering::Relaxed) => Ok(()),
        Err(e) => {
            tracing::warn!("voice model download failed ({id}): {e:#}");
            Err(err(e))
        }
    }
}

#[tauri::command]
pub fn voice_cancel_download(v: State<'_, VoiceManager>, id: String) -> R<()> {
    let downloads = v
        .downloads
        .lock()
        .map_err(|_| "Download state lock poisoned".to_string())?;
    if let Some(flag) = downloads.get(&id) {
        flag.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[tauri::command]
pub fn voice_delete_model(v: State<'_, VoiceManager>, id: String) -> R<()> {
    {
        let downloads = v
            .downloads
            .lock()
            .map_err(|_| "Download state lock poisoned".to_string())?;
        if let Some(flag) = downloads.get(&id) {
            flag.store(true, Ordering::Relaxed);
            return Err("Cannot delete model while download is in progress".into());
        }
    }
    v.stt
        .lock()
        .map_err(|_| "STT lock poisoned".to_string())?
        .unload_if(&id);
    delete_model(&v.models_dir, &id).map_err(err)?;
    Ok(())
}

#[tauri::command]
pub fn voice_select_model(v: State<'_, VoiceManager>, id: String) -> R<()> {
    set_active_model(&v.models_dir, &id).map_err(err)?;
    let mut stt = v.stt.lock().map_err(|_| "STT lock poisoned".to_string())?;
    if stt.loaded_model_id().is_some_and(|loaded| loaded != id) {
        stt.unload();
    }
    Ok(())
}

#[tauri::command]
pub async fn voice_start(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    v: State<'_, VoiceManager>,
    vault: bool,
    auto_stop: bool,
) -> R<VoiceStartResult> {
    if active_model_id(&v.models_dir).is_none() {
        return Err("NO_LOCAL_MODEL".to_string());
    }
    if vault && !s.core.vault_status().unlocked {
        return Err("Vault is locked".to_string());
    }

    {
        let mut rec = v
            .recorder
            .lock()
            .map_err(|_| "Recorder lock poisoned".to_string())?;
        if !matches!(*rec, RecorderSlot::Idle) {
            return Err("Voice recording is already active".to_string());
        }
        *rec = RecorderSlot::Starting;
    }

    let app_for_cancel = app.clone();
    let start_res = blocking(move || platform_capture::start_recording(app, auto_stop)).await;
    match start_res {
        Ok((handle, permission_prompted)) => {
            let cancelled_handle = {
                let mut rec = v
                    .recorder
                    .lock()
                    .map_err(|_| "Recorder lock poisoned".to_string())?;
                if matches!(*rec, RecorderSlot::Starting) {
                    *rec = RecorderSlot::Active(handle);
                    None
                } else {
                    Some(handle)
                }
            };
            if let Some(handle) = cancelled_handle {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                {
                    let _ = &app_for_cancel;
                    blocking(move || {
                        platform_capture::cancel_recording(handle);
                        Ok(())
                    })
                    .await?;
                }
                #[cfg(target_os = "android")]
                {
                    let _ = handle;
                    blocking(move || {
                        platform_capture::cancel_recording(&app_for_cancel);
                        Ok(())
                    })
                    .await?;
                }
                #[cfg(target_os = "ios")]
                {
                    let _ = (&app_for_cancel, handle);
                }
                Err("Voice recording cancelled".to_string())
            } else {
                Ok(VoiceStartResult { permission_prompted })
            }
        }
        Err(e) => {
            if let Ok(mut rec) = v.recorder.lock() {
                if matches!(*rec, RecorderSlot::Starting) {
                    *rec = RecorderSlot::Idle;
                }
            }
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn voice_stop(
    app: tauri::AppHandle,
    s: State<'_, AppState>,
    v: State<'_, VoiceManager>,
    save_audio: bool,
    vault: bool,
    today_iso: Option<String>,
) -> R<VoiceResult> {
    let handle = {
        let mut rec = v
            .recorder
            .lock()
            .map_err(|_| "Recorder lock poisoned".to_string())?;
        match std::mem::replace(&mut *rec, RecorderSlot::Idle) {
            RecorderSlot::Idle => return Err("No active voice recording".to_string()),
            RecorderSlot::Starting => {
                *rec = RecorderSlot::Starting;
                return Err("Voice recording is still starting".to_string());
            }
            RecorderSlot::Active(h) => h,
        }
    };

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let (pcm, duration_ms) = blocking(move || platform_capture::stop_recording(handle)).await?;
    #[cfg(target_os = "android")]
    let (pcm, duration_ms) = {
        let app_handle = app.clone();
        blocking(move || platform_capture::stop_recording(&app_handle, handle)).await?
    };
    #[cfg(target_os = "ios")]
    let (pcm, duration_ms) = {
        let app_handle = app.clone();
        blocking(move || platform_capture::stop_recording(&app_handle, handle)).await?
    };
    let _ = &app;

    if vault && !s.core.vault_status().unlocked {
        return Err("Vault is locked".to_string());
    }

    let model_id = active_model_id(&v.models_dir).ok_or_else(|| "NO_LOCAL_MODEL".to_string())?;
    let stt = v.stt.clone();
    let rules = v.rules.clone();
    let core = s.core.clone();
    let model_id_job = model_id.clone();
    #[cfg(target_os = "android")]
    let app_for_ort = app.clone();

    blocking(move || {
        #[cfg(target_os = "android")]
        {
            use tauri_plugin_native::NativeExt;
            let need_path = std::env::var_os("ORT_DYLIB_PATH").is_none_or(|v| v.is_empty());
            let explicit_path = if need_path {
                match app_for_ort.native().load_onnx_runtime() {
                    Ok(path) if !path.is_empty() => {
                        std::env::set_var("ORT_DYLIB_PATH", &path);
                        Some(PathBuf::from(path))
                    }
                    Ok(_) => None,
                    Err(e) => {
                        tracing::warn!("load_onnx_runtime failed in voice_stop: {e}");
                        None
                    }
                }
            } else {
                None
            };
            if let Err(e) = notes_ai::init_ort_dynamic_if_needed(explicit_path.as_deref()) {
                tracing::warn!("onnxruntime lazy init failed in voice_stop: {e:#}");
            }
        }
        let text = {
            let mut guard = stt.lock().map_err(|_| "STT lock poisoned".to_string())?;
            guard.transcribe_pcm16(&pcm, Some(&model_id_job)).map_err(err)?
        };

        let structured = if !text.trim().is_empty() {
            let cfg = rules
                .lock()
                .map_err(|_| "Voice rules lock poisoned".to_string())?
                .clone();
            Some(apply_voice_rules(&text, &cfg, today_iso.as_deref()))
        } else {
            None
        };

        let attachment = if save_audio && !pcm.is_empty() {
            let floats = Zeroizing::new(pcm16_to_f32(&pcm));
            let has_audio = !text.trim().is_empty()
                || !trim_silence(&floats, TARGET_SAMPLE_RATE).is_empty();
            if has_audio {
                let wav = Zeroizing::new(encode_wav_16k_mono(&floats).map_err(err)?);
                let size = wav.len() as u64;
                let blob = core.add_attachment(&wav).map_err(err)?;
                Some(AttachmentInfo {
                    hash: blob.hash,
                    key: blob.key,
                    size,
                    name: voice_wav_filename(),
                    mime: "audio/wav".to_string(),
                })
            } else {
                None
            }
        } else {
            None
        };

        Ok(VoiceResult {
            text,
            duration_ms,
            model_id: model_id_job,
            attachment,
            structured,
        })
    })
    .await
}

#[tauri::command]
pub async fn voice_cancel(app: tauri::AppHandle, v: State<'_, VoiceManager>) -> R<()> {
    let taken = {
        let mut rec = v
            .recorder
            .lock()
            .map_err(|_| "Recorder lock poisoned".to_string())?;
        match std::mem::replace(&mut *rec, RecorderSlot::Idle) {
            RecorderSlot::Idle | RecorderSlot::Starting => None,
            RecorderSlot::Active(h) => Some(h),
        }
    };

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        if let Some(handle) = taken {
            blocking(move || {
                platform_capture::cancel_recording(handle);
                Ok(())
            })
            .await?;
        }
    }

    #[cfg(target_os = "android")]
    {
        let _ = taken;
        blocking(move || {
            platform_capture::cancel_recording(&app);
            Ok(())
        })
        .await?;
    }

    #[cfg(target_os = "ios")]
    {
        let _ = (app, taken);
    }

    Ok(())
}

#[tauri::command]
pub fn voice_get_rules(v: State<'_, VoiceManager>) -> R<VoiceRulesConfig> {
    let guard = v
        .rules
        .lock()
        .map_err(|_| "Voice rules lock poisoned".to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
pub fn voice_save_rules(
    v: State<'_, VoiceManager>,
    config: VoiceRulesConfig,
) -> R<VoiceRulesConfig> {
    let mut guard = v
        .rules
        .lock()
        .map_err(|_| "Voice rules lock poisoned".to_string())?;
    let saved = save_rules(&v.rules_path, &config).map_err(err)?;
    *guard = saved.clone();
    Ok(saved)
}

#[tauri::command]
pub fn voice_reset_rules(v: State<'_, VoiceManager>) -> R<VoiceRulesConfig> {
    let mut guard = v
        .rules
        .lock()
        .map_err(|_| "Voice rules lock poisoned".to_string())?;
    let defaults = reset_rules(&v.rules_path).map_err(err)?;
    *guard = defaults.clone();
    Ok(defaults)
}

#[tauri::command]
pub fn voice_test_rules(
    v: State<'_, VoiceManager>,
    text: String,
    today_iso: Option<String>,
) -> R<VoiceRuleResult> {
    let cfg = v
        .rules
        .lock()
        .map_err(|_| "Voice rules lock poisoned".to_string())?
        .clone();
    Ok(apply_voice_rules(&text, &cfg, today_iso.as_deref()))
}

#[tauri::command]
pub fn set_note_source(
    s: State<'_, AppState>,
    id: String,
    source: String,
    vault: bool,
) -> R<()> {
    if vault {
        s.core.vault_set_note_source(&id, &source).map_err(err)
    } else {
        s.core.set_note_source(&id, &source).map_err(err)
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn normalize_shortcut(raw: &str) -> String {
    raw.split('+')
        .map(|part| {
            if part == " " {
                return "Space".to_string();
            }
            let token = part.trim();
            match token.to_ascii_lowercase().as_str() {
                "meta" | "cmd" | "command" | "super" => "Super".to_string(),
                "ctrl" | "control" => "Control".to_string(),
                "alt" | "option" => "Alt".to_string(),
                "shift" => "Shift".to_string(),
                "space" => "Space".to_string(),
                _ => {
                    if token.len() == 1 && token.chars().all(|c| c.is_ascii_alphanumeric()) {
                        token.to_ascii_uppercase()
                    } else if (2..=3).contains(&token.len())
                        && matches!(token.as_bytes()[0], b'f' | b'F')
                        && token[1..].bytes().all(|b| b.is_ascii_digit())
                    {
                        token.to_ascii_uppercase()
                    } else {
                        token.to_string()
                    }
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[tauri::command]
pub async fn set_global_voice_hotkey(
    app: tauri::AppHandle,
    enabled: bool,
    shortcut: String,
) -> R<()> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        blocking(move || {
            use std::str::FromStr;
            use tauri::Manager;
            use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

            if let Err(e) = app.global_shortcut().unregister_all() {
                tracing::warn!("failed to unregister existing global shortcuts: {e}");
            }

            if !enabled {
                return Ok(());
            }

            let normalized = normalize_shortcut(&shortcut);
            if normalized.is_empty() {
                return Err("Global shortcut cannot be empty".to_string());
            }
            let parsed = Shortcut::from_str(&normalized)
                .map_err(|e| format!("Invalid global shortcut '{shortcut}': {e}"))?;

            app.global_shortcut()
                .on_shortcut(parsed, move |app, _sc, event| {
                    let state = match event.state() {
                        ShortcutState::Pressed => "pressed",
                        ShortcutState::Released => "released",
                    };
                    let app_focused = app
                        .get_webview_window("main")
                        .map(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
                        .unwrap_or(false);
                    let _ = app.emit_to(
                        "main",
                        "global-voice-hotkey",
                        serde_json::json!({
                            "state": state,
                            "appFocused": app_focused,
                        }),
                    );
                })
                .map_err(|e| format!("Failed to register global shortcut '{shortcut}': {e}"))?;

            Ok(())
        })
        .await
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (app, enabled, shortcut);
        Ok(())
    }
}

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::normalize_shortcut;

    #[test]
    fn normalize_shortcut_maps_modifiers_and_keys() {
        assert_eq!(normalize_shortcut("Meta+Shift+Space"), "Super+Shift+Space");
        assert_eq!(normalize_shortcut("Cmd+Option+v"), "Super+Alt+V");
        assert_eq!(normalize_shortcut("Ctrl+Alt+space"), "Control+Alt+Space");
        assert_eq!(normalize_shortcut("Control+Shift+f5"), "Control+Shift+F5");
        assert_eq!(normalize_shortcut("Alt+ "), "Alt+Space");
        assert_eq!(normalize_shortcut("Cmd+1"), "Super+1");
    }
}
