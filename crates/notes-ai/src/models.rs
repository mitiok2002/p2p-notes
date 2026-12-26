use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

pub const MODEL_ID_GIGAAM_V3: &str = "gigaam-v3";
pub const MODEL_ID_PARAKEET_V3: &str = "parakeet-v3";
const ACTIVE_FILE: &str = "active.txt";

/// Public model descriptor matching the shared frontend/Tauri contract.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VoiceModelInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub languages: String,
    pub size_bytes: u64,
    pub disk_bytes: u64,
    pub recommended: bool,
    pub installed: bool,
    pub active: bool,
    pub downloading: bool,
}

/// Progress update emitted while downloading/verifying/extracting a voice model.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DownloadProgress {
    pub id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub phase: String,
    pub error: Option<String>,
}

/// Downloadable source file for a model.
#[derive(Debug, Clone, Copy)]
pub struct ModelFileSpec {
    pub url: &'static str,
    pub relative_path: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    pub is_tar_gz: bool,
}

/// Static catalog entry for a supported local STT model.
#[derive(Debug, Clone, Copy)]
pub struct ModelCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub languages: &'static str,
    pub recommended: bool,
    pub required_files: &'static [&'static str],
    pub files: &'static [ModelFileSpec],
}

impl ModelCatalogEntry {
    pub fn total_size_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size_bytes).sum()
    }
}

pub const CATALOG: &[ModelCatalogEntry] = &[
    ModelCatalogEntry {
        id: MODEL_ID_PARAKEET_V3,
        name: "Parakeet v3 (EN / 25 EU)",
        description: "Английский и 24 европейских языка (NVIDIA Parakeet TDT 0.6B v3 INT8)",
        languages: "en, de, fr, es, ru, ...",
        recommended: true,
        required_files: &[
            "encoder-model.int8.onnx",
            "decoder_joint-model.int8.onnx",
            "nemo128.onnx",
            "vocab.txt",
        ],
        files: &[
            ModelFileSpec {
                url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/encoder-model.int8.onnx",
                relative_path: "encoder-model.int8.onnx",
                size_bytes: 636_386_400,
                sha256: "9aae7296cc0207f48dab8f983a8a359ec21cf7bdc224d0e70af1a817681cc441",
                is_tar_gz: false,
            },
            ModelFileSpec {
                url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/decoder_joint-model.int8.onnx",
                relative_path: "decoder_joint-model.int8.onnx",
                size_bytes: 23_543_873,
                sha256: "4a4a463225c6fb65618ce2d26b4a38e825a372a170b7dcbc1cd23a3e6d6dc5b0",
                is_tar_gz: false,
            },
            ModelFileSpec {
                url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/nemo128.onnx",
                relative_path: "nemo128.onnx",
                size_bytes: 138_778,
                sha256: "52a876971ab68a567d3654ae5790234601146ca2808381204e00fdc5b99a3c07",
                is_tar_gz: false,
            },
            ModelFileSpec {
                url: "https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/14bad591109f9512ad41f964d38c55b3c5d4a67e/vocab.txt",
                relative_path: "vocab.txt",
                size_bytes: 93_939,
                sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
                is_tar_gz: false,
            },
        ],
    },
    ModelCatalogEntry {
        id: MODEL_ID_GIGAAM_V3,
        name: "GigaAM v3 (RU)",
        description: "Быстрая офлайн-модель для русского языка с пунктуацией (GigaAM v3 e2e INT8)",
        languages: "RU",
        recommended: false,
        required_files: &["model.int8.onnx", "vocab.txt"],
        files: &[
            ModelFileSpec {
                url: "https://huggingface.co/istupakov/gigaam-v3-onnx/resolve/7f6d12bba540bd0b3bb1c198ad18d7e5b0f043c2/v3_e2e_ctc.int8.onnx",
                relative_path: "model.int8.onnx",
                size_bytes: 224_893_347,
                sha256: "2e3fcb7a7b66030336fd10c2fcfb033bd1dc7e1bf238fe5cfd83b1d0cfc9d28e",
                is_tar_gz: false,
            },
            ModelFileSpec {
                url: "https://huggingface.co/istupakov/gigaam-v3-onnx/resolve/7f6d12bba540bd0b3bb1c198ad18d7e5b0f043c2/v3_e2e_ctc_vocab.txt",
                relative_path: "vocab.txt",
                size_bytes: 2_007,
                sha256: "142de7570b3de5b3035ce111a89c228e80e6085273731d944093ddf24fa539cd",
                is_tar_gz: false,
            },
        ],
    },
];

pub fn find_catalog_entry(id: &str) -> Result<&'static ModelCatalogEntry> {
    CATALOG
        .iter()
        .find(|entry| entry.id == id)
        .with_context(|| format!("Unknown voice model: {id}"))
}

pub fn model_dir(models_dir: &Path, id: &str) -> Result<PathBuf> {
    let entry = find_catalog_entry(id)?;
    Ok(models_dir.join(entry.id))
}

pub fn is_model_installed(models_dir: &Path, id: &str) -> bool {
    let Ok(entry) = find_catalog_entry(id) else {
        return false;
    };
    let dir = models_dir.join(entry.id);
    if !dir.is_dir() {
        return false;
    }
    entry.required_files.iter().all(|rel| {
        let p = dir.join(rel);
        fs::metadata(&p).map(|m| m.is_file() && m.len() > 0).unwrap_or(false)
    })
}

pub fn dir_disk_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                total = total.saturating_add(dir_disk_bytes(&path));
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn write_active_file(models_dir: &Path, id: Option<&str>) -> Result<()> {
    let active_path = models_dir.join(ACTIVE_FILE);
    match id {
        Some(val) => {
            fs::create_dir_all(models_dir)?;
            let tmp = models_dir.join(format!("{ACTIVE_FILE}.part"));
            fs::write(&tmp, val.as_bytes())?;
            fs::rename(&tmp, &active_path)?;
        }
        None => {
            if active_path.exists() {
                let _ = fs::remove_file(&active_path);
            }
        }
    }
    Ok(())
}

/// Returns the active installed model ID, persisting an auto-selected fallback if needed.
pub fn active_model_id(models_dir: &Path) -> Option<String> {
    let active_path = models_dir.join(ACTIVE_FILE);
    if let Ok(raw) = fs::read_to_string(&active_path) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && is_model_installed(models_dir, trimmed) {
            return Some(trimmed.to_string());
        }
    }

    let fallback = CATALOG
        .iter()
        .find(|entry| is_model_installed(models_dir, entry.id))
        .map(|entry| entry.id.to_string());

    if let Some(ref id) = fallback {
        let _ = write_active_file(models_dir, Some(id));
    } else if active_path.exists() {
        let _ = write_active_file(models_dir, None);
    }
    fallback
}

/// Persists `id` as active if no valid installed model is currently active.
pub fn ensure_active_if_none(models_dir: &Path, id: &str) -> Result<Option<String>> {
    if let Some(current) = active_model_id(models_dir) {
        return Ok(Some(current));
    }
    if is_model_installed(models_dir, id) {
        write_active_file(models_dir, Some(id))?;
        return Ok(Some(id.to_string()));
    }
    Ok(None)
}

pub fn set_active_model(models_dir: &Path, id: &str) -> Result<()> {
    let entry = find_catalog_entry(id)?;
    if !is_model_installed(models_dir, entry.id) {
        bail!("Voice model '{}' is not installed", entry.id);
    }
    write_active_file(models_dir, Some(entry.id))
}

pub fn delete_model(models_dir: &Path, id: &str) -> Result<Option<String>> {
    let entry = find_catalog_entry(id)?;
    let dir = models_dir.join(entry.id);
    if dir.exists() {
        fs::remove_dir_all(&dir)
            .with_context(|| format!("Failed to remove model directory {}", dir.display()))?;
    }

    // Also clean up any leftover staging directory for this model.
    if let Ok(entries) = fs::read_dir(models_dir) {
        let prefix = format!(".tmp-{}-", entry.id);
        for item in entries.flatten() {
            if let Some(name) = item.file_name().to_str() {
                if name.starts_with(&prefix) {
                    let _ = fs::remove_dir_all(item.path());
                }
            }
        }
    }

    let active_path = models_dir.join(ACTIVE_FILE);
    let was_active = fs::read_to_string(&active_path)
        .map(|s| s.trim() == entry.id)
        .unwrap_or(false);
    if was_active {
        write_active_file(models_dir, None)?;
    }

    Ok(active_model_id(models_dir))
}

pub fn list_models(models_dir: &Path, downloading_ids: &HashSet<String>) -> Vec<VoiceModelInfo> {
    let active = active_model_id(models_dir);
    CATALOG
        .iter()
        .map(|entry| {
            let installed = is_model_installed(models_dir, entry.id);
            let disk_bytes = if installed {
                dir_disk_bytes(&models_dir.join(entry.id))
            } else {
                0
            };
            VoiceModelInfo {
                id: entry.id.to_string(),
                name: entry.name.to_string(),
                description: entry.description.to_string(),
                languages: entry.languages.to_string(),
                size_bytes: entry.total_size_bytes(),
                disk_bytes,
                recommended: entry.recommended,
                installed,
                active: active.as_deref() == Some(entry.id),
                downloading: downloading_ids.contains(entry.id),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_fake_model(models_dir: &Path, id: &str) {
        let entry = find_catalog_entry(id).unwrap();
        let dir = models_dir.join(entry.id);
        fs::create_dir_all(&dir).unwrap();
        for rel in entry.required_files {
            fs::write(dir.join(rel), b"dummy-onnx-data").unwrap();
        }
    }

    #[test]
    fn catalog_has_expected_ids_and_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let models = list_models(tmp.path(), &HashSet::new());
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].id, "parakeet-v3");
        assert!(models[0].recommended);
        assert!(!models[0].installed);
        assert!(!models[0].active);
        assert_eq!(models[1].id, "gigaam-v3");
        assert!(!models[1].recommended);
    }

    #[test]
    fn active_model_persists_and_auto_selects_on_delete() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(active_model_id(tmp.path()), None);

        create_fake_model(tmp.path(), MODEL_ID_PARAKEET_V3);
        assert_eq!(
            active_model_id(tmp.path()).as_deref(),
            Some(MODEL_ID_PARAKEET_V3)
        );
        assert_eq!(
            fs::read_to_string(tmp.path().join("active.txt")).unwrap(),
            MODEL_ID_PARAKEET_V3
        );

        create_fake_model(tmp.path(), MODEL_ID_GIGAAM_V3);
        set_active_model(tmp.path(), MODEL_ID_GIGAAM_V3).unwrap();
        assert_eq!(
            active_model_id(tmp.path()).as_deref(),
            Some(MODEL_ID_GIGAAM_V3)
        );

        let next = delete_model(tmp.path(), MODEL_ID_GIGAAM_V3).unwrap();
        assert_eq!(next.as_deref(), Some(MODEL_ID_PARAKEET_V3));
        assert!(!tmp.path().join(MODEL_ID_GIGAAM_V3).exists());

        let none_left = delete_model(tmp.path(), MODEL_ID_PARAKEET_V3).unwrap();
        assert_eq!(none_left, None);
        assert!(!tmp.path().join("active.txt").exists());
    }

    #[test]
    fn set_active_rejects_uninstalled_or_unknown() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(set_active_model(tmp.path(), MODEL_ID_GIGAAM_V3).is_err());
        assert!(set_active_model(tmp.path(), "../escape").is_err());
    }

    #[test]
    fn list_models_tracks_downloading_and_disk_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        create_fake_model(tmp.path(), MODEL_ID_GIGAAM_V3);
        let mut dl = HashSet::new();
        dl.insert(MODEL_ID_PARAKEET_V3.to_string());

        let models = list_models(tmp.path(), &dl);
        let parakeet = models.iter().find(|m| m.id == MODEL_ID_PARAKEET_V3).unwrap();
        assert!(!parakeet.installed);
        assert!(!parakeet.active);
        assert_eq!(parakeet.disk_bytes, 0);
        assert!(parakeet.downloading);

        let gigaam = models.iter().find(|m| m.id == MODEL_ID_GIGAAM_V3).unwrap();
        assert!(gigaam.installed);
        assert!(gigaam.active);
        assert!(gigaam.disk_bytes > 0);
        assert!(!gigaam.downloading);
    }
}
