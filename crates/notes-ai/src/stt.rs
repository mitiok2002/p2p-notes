use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use transcribe_rs::{
    onnx::{
        gigaam::GigaAMModel,
        parakeet::{ParakeetModel, ParakeetParams, TimestampGranularity},
        Quantization,
    },
    SpeechModel, TranscribeOptions,
};
use zeroize::Zeroizing;

use crate::{
    models::{
        active_model_id, is_model_installed, model_dir, MODEL_ID_GIGAAM_V3, MODEL_ID_PARAKEET_V3,
    },
    vad::trim_silence,
    wav::{pcm16_to_f32, TARGET_SAMPLE_RATE},
};

#[cfg(target_os = "android")]
static ORT_DYNAMIC_READY: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// Initializes ONNX Runtime from a dynamic library path when `load-dynamic` is enabled (Android).
///
/// On desktop targets (which statically/prebuilt-link ORT), this is a no-op.
pub fn init_ort_dynamic_if_needed(dylib_path: Option<&Path>) -> Result<()> {
    #[cfg(target_os = "android")]
    {
        if ORT_DYNAMIC_READY.get().is_some() {
            return Ok(());
        }

        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = dylib_path.filter(|p| !p.as_os_str().is_empty()) {
            candidates.push(p.to_path_buf());
        }
        if let Some(env_path) = std::env::var_os("ORT_DYLIB_PATH").filter(|v| !v.is_empty()) {
            let p = PathBuf::from(env_path);
            if !candidates.contains(&p) {
                candidates.push(p);
            }
        }
        let bare = PathBuf::from("libonnxruntime.so");
        if !candidates.contains(&bare) {
            candidates.push(bare);
        }

        let mut attempted: Vec<String> = Vec::with_capacity(candidates.len());
        let mut last_err = String::new();
        for candidate in candidates {
            attempted.push(candidate.display().to_string());
            match ort::init_from(&candidate) {
                Ok(builder) => {
                    let _ = builder.commit();
                    let _ = ORT_DYNAMIC_READY.set(());
                    return Ok(());
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
        }

        bail!(
            "Failed to load ONNX Runtime from any of {:?}: {}",
            attempted,
            last_err
        );
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = dylib_path;
        Ok(())
    }
}

/// Synchronous speech-to-text backend operating on 16 kHz mono `f32` PCM samples.
pub trait SpeechBackend: Send {
    fn model_id(&self) -> &str;
    fn transcribe(&mut self, samples_16k: &[f32]) -> Result<String>;
}

enum LoadedOnnxEngine {
    GigaAm(GigaAMModel),
    Parakeet(ParakeetModel),
}

struct TranscribeRsBackend {
    id: String,
    engine: LoadedOnnxEngine,
}

impl TranscribeRsBackend {
    fn load(model_dir: &Path, id: &str) -> Result<Self> {
        init_ort_dynamic_if_needed(None)?;
        let engine = match id {
            MODEL_ID_GIGAAM_V3 => LoadedOnnxEngine::GigaAm(
                GigaAMModel::load(model_dir, &Quantization::Int8)
                    .with_context(|| format!("Failed to load GigaAM v3 from {}", model_dir.display()))?,
            ),
            MODEL_ID_PARAKEET_V3 => LoadedOnnxEngine::Parakeet(
                ParakeetModel::load(model_dir, &Quantization::Int8)
                    .with_context(|| format!("Failed to load Parakeet v3 from {}", model_dir.display()))?,
            ),
            _ => bail!("Unsupported voice model '{id}'"),
        };
        Ok(Self {
            id: id.to_string(),
            engine,
        })
    }
}

impl SpeechBackend for TranscribeRsBackend {
    fn model_id(&self) -> &str {
        &self.id
    }

    fn transcribe(&mut self, samples_16k: &[f32]) -> Result<String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }
        let result = match &mut self.engine {
            LoadedOnnxEngine::GigaAm(m) => {
                m.transcribe(samples_16k, &TranscribeOptions::default())?
            }
            LoadedOnnxEngine::Parakeet(m) => m.transcribe_with(
                samples_16k,
                &ParakeetParams {
                    timestamp_granularity: Some(TimestampGranularity::Segment),
                    ..Default::default()
                },
            )?,
        };
        Ok(result.text.trim().to_string())
    }
}

/// Manages a cached in-memory STT engine and securely zeroizes raw PCM buffers after inference.
pub struct LocalSttManager {
    models_dir: PathBuf,
    loaded: Option<Box<dyn SpeechBackend>>,
}

impl LocalSttManager {
    pub fn new(models_dir: PathBuf) -> Self {
        Self {
            models_dir,
            loaded: None,
        }
    }

    pub fn loaded_model_id(&self) -> Option<&str> {
        self.loaded.as_deref().map(|b| b.model_id())
    }

    /// Explicitly sets a backend (primarily for testing).
    pub fn set_backend(&mut self, backend: Box<dyn SpeechBackend>) {
        self.loaded = Some(backend);
    }

    /// Unloads any currently cached engine from memory.
    pub fn unload(&mut self) {
        self.loaded = None;
    }

    /// Unloads the cached engine if it matches `model_id` (e.g. before deleting model files).
    pub fn unload_if(&mut self, model_id: &str) {
        if self.loaded_model_id() == Some(model_id) {
            self.loaded = None;
        }
    }

    fn resolve_target_id(&self, model_id: Option<&str>) -> Result<String> {
        if let Some(id) = model_id {
            if !is_model_installed(&self.models_dir, id) {
                bail!("Voice model '{id}' is not installed");
            }
            return Ok(id.to_string());
        }
        active_model_id(&self.models_dir)
            .context("No voice recognition model is installed")
    }

    fn ensure_loaded(&mut self, id: &str) -> Result<&mut dyn SpeechBackend> {
        let needs_load = self.loaded_model_id() != Some(id);
        if needs_load {
            self.loaded = None;
            let dir = model_dir(&self.models_dir, id)?;
            let backend = TranscribeRsBackend::load(&dir, id)?;
            self.loaded = Some(Box::new(backend));
        }
        Ok(self.loaded.as_deref_mut().expect("backend just loaded"))
    }

    /// Transcribes 16 kHz mono signed 16-bit PCM, zeroizing intermediate float PCM buffers.
    pub fn transcribe_pcm16(&mut self, samples_16k: &[i16], model_id: Option<&str>) -> Result<String> {
        let floats = Zeroizing::new(pcm16_to_f32(samples_16k));
        self.transcribe_samples(&floats, model_id)
    }

    /// Transcribes 16 kHz mono `f32` PCM, trimming silence and zeroizing copied buffers after inference.
    pub fn transcribe_samples(
        &mut self,
        samples_16k: &[f32],
        model_id: Option<&str>,
    ) -> Result<String> {
        if samples_16k.is_empty() {
            return Ok(String::new());
        }
        let trimmed = Zeroizing::new(trim_silence(samples_16k, TARGET_SAMPLE_RATE));
        if trimmed.is_empty() {
            return Ok(String::new());
        }

        // In tests or custom backends, reuse an already injected backend if no explicit switch
        // is requested and no model directory is populated.
        if let Some(backend) = self.loaded.as_deref_mut() {
            let matches_requested = model_id.is_none_or(|id| backend.model_id() == id);
            let dir_installed = is_model_installed(&self.models_dir, backend.model_id());
            if matches_requested && !dir_installed {
                return backend.transcribe(&trimmed);
            }
        }

        let target_id = self.resolve_target_id(model_id)?;
        let backend = self.ensure_loaded(&target_id)?;
        backend.transcribe(&trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockBackend {
        id: String,
        calls: usize,
    }

    impl SpeechBackend for MockBackend {
        fn model_id(&self) -> &str {
            &self.id
        }

        fn transcribe(&mut self, samples_16k: &[f32]) -> Result<String> {
            self.calls += 1;
            Ok(format!("len={}", samples_16k.len()))
        }
    }

    #[test]
    fn manager_handles_silence_and_unload() {
        let tmp = tempfile::tempdir().unwrap();
        let mut mgr = LocalSttManager::new(tmp.path().to_path_buf());
        mgr.set_backend(Box::new(MockBackend {
            id: MODEL_ID_GIGAAM_V3.into(),
            calls: 0,
        }));
        assert_eq!(mgr.loaded_model_id(), Some(MODEL_ID_GIGAAM_V3));

        // Pure silence skips backend inference and returns empty text.
        let silence = vec![0i16; 16000];
        assert_eq!(mgr.transcribe_pcm16(&silence, None).unwrap(), "");

        // Non-silent audio reaches backend.
        let mut tone = vec![0i16; 4000];
        for (i, slot) in tone.iter_mut().enumerate() {
            *slot = ((i as f32 * 0.1).sin() * 8000.0) as i16;
        }
        let text = mgr.transcribe_pcm16(&tone, None).unwrap();
        assert!(text.starts_with("len="));

        mgr.unload_if(MODEL_ID_PARAKEET_V3);
        assert_eq!(mgr.loaded_model_id(), Some(MODEL_ID_GIGAAM_V3));
        mgr.unload_if(MODEL_ID_GIGAAM_V3);
        assert_eq!(mgr.loaded_model_id(), None);
    }
}
