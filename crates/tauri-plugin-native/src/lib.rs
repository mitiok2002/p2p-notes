//! Android glue for Notes P2P (Kotlin in `android/`). On other platforms the plugin is empty and
//! the app uses its own desktop code.

use serde::{Deserialize, Serialize};
use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BioStatus {
    pub available: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BgSyncStatus {
    pub supported: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Picked {
    pub path: String,
    pub name: String,
    pub uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallUpdateResult {
    pub started: bool,
    pub needs_install_permission: bool,
    pub message: Option<String>,
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use serde_json::{json, Value};
    use tauri::{plugin::PluginHandle, AppHandle, Manager};

    pub struct Native<R: Runtime>(pub(crate) PluginHandle<R>);

    #[derive(Deserialize)]
    struct KeyResp {
        key: String,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PickResp {
        cancelled: bool,
        path: Option<String>,
        name: Option<String>,
        uri: Option<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ScanResp {
        cancelled: bool,
        text: Option<String>,
    }

    #[derive(Deserialize)]
    struct ManifestResp {
        body: String,
    }

    #[derive(Deserialize)]
    struct NativeLibDirResp {
        dir: String,
    }

    #[derive(Deserialize)]
    struct OrtPathResp {
        path: String,
    }

    #[derive(Deserialize, Default)]
    #[serde(rename_all = "camelCase")]
    struct VoiceStartResp {
        #[serde(default)]
        permission_prompted: bool,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct VoiceStopResp {
        pcm_b64: String,
        duration_ms: u64,
    }

    fn b64(s: &str) -> Result<Vec<u8>, String> {
        use base64_lite::decode;
        decode(s).ok_or_else(|| "bad base64 from Android".to_string())
    }

    impl<R: Runtime> Native<R> {
        fn call<T: serde::de::DeserializeOwned>(&self, cmd: &str, args: Value) -> Result<T, String> {
            self.0.run_mobile_plugin(cmd, args).map_err(|e| e.to_string())
        }

        pub fn database_key(&self) -> Result<Vec<u8>, String> {
            b64(&self.call::<KeyResp>("getDatabaseKey", json!({}))?.key)
        }
        pub fn bio_status(&self) -> Result<BioStatus, String> {
            self.call("bioStatus", json!({}))
        }
        pub fn bio_enable(&self, key: &[u8]) -> Result<(), String> {
            self.call::<Value>("bioEnable", json!({ "key": base64_lite::encode(key) })).map(|_| ())
        }
        pub fn bio_unlock(&self) -> Result<Vec<u8>, String> {
            b64(&self.call::<KeyResp>("bioUnlock", json!({}))?.key)
        }
        pub fn bio_disable(&self) -> Result<(), String> {
            self.call::<Value>("bioDisable", json!({})).map(|_| ())
        }
        pub fn set_secure(&self, on: bool) -> Result<(), String> {
            self.call::<Value>("setSecure", json!({ "on": on })).map(|_| ())
        }
        pub fn copy_sensitive(&self, text: &str, clear_after_ms: u64) -> Result<(), String> {
            self.call::<Value>("copySensitive", json!({ "text": text, "clearAfterMs": clear_after_ms })).map(|_| ())
        }
        pub fn pick_file(&self, mime: &str) -> Result<Option<Picked>, String> {
            let r: PickResp = self.call("pickFile", json!({ "mime": mime }))?;
            if r.cancelled {
                return Ok(None);
            }
            Ok(Some(Picked {
                path: r.path.unwrap_or_default(),
                name: r.name.unwrap_or_default(),
                uri: r.uri.unwrap_or_default(),
            }))
        }
        pub fn save_file(&self, path: &str, name: &str, mime: &str) -> Result<bool, String> {
            let v: Value = self.call("saveFile", json!({ "path": path, "name": name, "mime": mime }))?;
            Ok(v.get("saved").and_then(Value::as_bool).unwrap_or(false))
        }
        pub fn delete_document(&self, uri: &str) -> Result<bool, String> {
            let v: Value = self.call("deleteDocument", json!({ "uri": uri }))?;
            Ok(v.get("deleted").and_then(Value::as_bool).unwrap_or(false))
        }
        pub fn scan_qr(&self) -> Result<Option<String>, String> {
            let r: ScanResp = self.call("scanQr", json!({}))?;
            if r.cancelled {
                return Ok(None);
            }
            Ok(r.text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
        }
        pub fn fetch_update_manifest(&self, url: &str) -> Result<String, String> {
            self.call::<ManifestResp>("fetchUpdateManifest", json!({ "url": url }))
                .map(|r| r.body)
        }
        pub fn install_android_update(
            &self,
            url: &str,
            sha256: &str,
            version: &str,
        ) -> Result<InstallUpdateResult, String> {
            self.call(
                "installAndroidUpdate",
                json!({ "url": url, "sha256": sha256, "version": version }),
            )
        }
        pub fn cleanup_stale_updates(&self) -> Result<(), String> {
            self.call::<Value>("cleanupStaleUpdates", json!({})).map(|_| ())
        }
        pub fn native_lib_dir(&self) -> Result<String, String> {
            self.call::<NativeLibDirResp>("getNativeLibDir", json!({}))
                .map(|r| r.dir)
        }
        pub fn load_onnx_runtime(&self) -> Result<String, String> {
            self.call::<OrtPathResp>("loadOnnxRuntime", json!({}))
                .map(|r| r.path)
        }
        pub fn voice_start_recording(&self, auto_stop: bool) -> Result<bool, String> {
            let v: Value = self.call("voiceStartRecording", json!({ "autoStop": auto_stop }))?;
            if v.is_null() {
                return Ok(false);
            }
            let resp: VoiceStartResp = serde_json::from_value(v).unwrap_or_default();
            Ok(resp.permission_prompted)
        }
        pub fn voice_stop_recording(&self) -> Result<(Vec<u8>, u64), String> {
            let r: VoiceStopResp = self.call("voiceStopRecording", json!({}))?;
            let pcm = b64(&r.pcm_b64)?;
            Ok((pcm, r.duration_ms))
        }
        pub fn voice_cancel_recording(&self) -> Result<(), String> {
            self.call::<Value>("voiceCancelRecording", json!({}))
                .map(|_| ())
        }
        pub fn bg_sync_status(&self) -> Result<BgSyncStatus, String> {
            self.call("bgSyncStatus", json!({}))
        }
        pub fn set_bg_sync(&self, enabled: bool, title: &str, text: &str) -> Result<(), String> {
            self.call::<Value>(
                "setBgSync",
                json!({ "enabled": enabled, "title": title, "text": text }),
            )
            .map(|_| ())
        }
    }

    pub trait NativeExt<R: Runtime> {
        fn native(&self) -> &Native<R>;
    }

    impl<R: Runtime> NativeExt<R> for AppHandle<R> {
        fn native(&self) -> &Native<R> {
            self.state::<Native<R>>().inner()
        }
    }

    /// Tiny base64 so the plugin needs no extra dependency.
    mod base64_lite {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

        pub fn encode(data: &[u8]) -> String {
            let mut out = String::new();
            for c in data.chunks(3) {
                let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
                let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
                for i in 0..4 {
                    if i <= c.len() {
                        out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
                    } else {
                        out.push('=');
                    }
                }
            }
            out
        }

        pub fn decode(s: &str) -> Option<Vec<u8>> {
            let mut out = Vec::with_capacity(s.len() / 4 * 3);
            let mut buf = 0u32;
            let mut bits = 0;
            for ch in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
                let v = A.iter().position(|&a| a == ch)? as u32;
                buf = buf << 6 | v;
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    out.push((buf >> bits) as u8);
                }
            }
            Some(out)
        }
    }
}

#[cfg(target_os = "android")]
pub use android::{Native, NativeExt};

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("native")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;
                let handle = _api.register_android_plugin("com.mitiok2002.notesp2p.nativebridge", "NativePlugin")?;
                _app.manage(Native(handle));
            }
            Ok(())
        })
        .build()
}
