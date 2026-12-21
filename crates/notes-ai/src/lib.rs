pub mod download;
pub mod models;
pub mod rules;
pub mod stt;
pub mod vad;
pub mod wav;

pub use download::{cleanup_stale_tmp_dirs, download_model};
pub use models::{
    active_model_id, delete_model, ensure_active_if_none, is_model_installed, list_models,
    model_dir, set_active_model, DownloadProgress, ModelCatalogEntry, ModelFileSpec,
    VoiceModelInfo, CATALOG, MODEL_ID_GIGAAM_V3, MODEL_ID_PARAKEET_V3,
};
pub use rules::{
    apply_voice_rules, clean_speech, default_rules_config, load_rules, reset_rules, save_rules,
    AppendMode, ParsedTaskItem, RuleAction, VoiceRule, VoiceRuleResult, VoiceRulesConfig,
};
pub use stt::{init_ort_dynamic_if_needed, LocalSttManager, SpeechBackend};
pub use vad::{trim_silence, VadConfig, VadState, VadTracker};
pub use wav::{
    decode_wav_to_16k_mono, encode_wav_16k_mono, f32_to_pcm16, pcm16_to_f32,
    resample_to_16k_mono, rms_level, TARGET_SAMPLE_RATE,
};
