//! Platform secrets and UI protections: the database key (Keychain / Android Keystore),
//! biometric unlock of the vault, screen-capture protection and a clipboard that forgets.

use tauri::{AppHandle, Manager, Runtime};
use zeroize::Zeroizing;

pub type R<T> = Result<T, String>;

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct BioStatus {
    pub available: bool,
    pub enabled: bool,
    /// "touch_id" or "fingerprint", for the button label
    pub kind: &'static str,
}

/// A file the user picked, copied where the core can read it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PickedFile {
    pub path: String,
    pub name: String,
    /// What to pass to `delete_picked` to remove the original (path on desktop, URI on Android).
    pub origin: String,
}

/// Separates Keychain items of several app copies on one Mac (NOTES_DATA_DIR testing).
#[cfg(target_os = "macos")]
fn account(base: &str) -> String {
    match std::env::var("NOTES_DATA_DIR") {
        Ok(d) => format!("{base}:{}", &blake_hex(d.as_bytes())[..12]),
        Err(_) => base.to_string(),
    }
}

#[cfg(target_os = "macos")]
fn blake_hex(b: &[u8]) -> String {
    use std::fmt::Write;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(b, &mut h);
    let mut s = String::new();
    let _ = write!(s, "{:016x}", std::hash::Hasher::finish(&h));
    s
}

#[cfg(target_os = "macos")]
const SERVICE: &str = "com.mitiok2002.notesp2p";

#[cfg(target_os = "macos")]
fn keychain(base: &str) -> R<keyring::Entry> {
    keyring::Entry::new(SERVICE, &account(base)).map_err(|e| e.to_string())
}

/// The SQLCipher key. Created on first run.
pub fn database_key<Rt: Runtime>(_app: &AppHandle<Rt>) -> R<Option<[u8; 32]>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        let k = Zeroizing::new(_app.native().database_key()?);
        return Ok(Some(k.as_slice().try_into().map_err(|_| "bad database key")?));
    }
    #[cfg(target_os = "macos")]
    {
        // a key file instead of the Keychain, for automated testing of unsigned builds only
        if std::env::var_os("NOTES_INSECURE_KEY_FILE").is_some() {
            return Ok(None);
        }
        let entry = keychain("database-key")?;
        return match entry.get_secret() {
            Ok(v) => {
                let v = Zeroizing::new(v);
                Ok(Some(v.as_slice().try_into().map_err(|_| "bad database key in Keychain")?))
            }
            Err(keyring::Error::NoEntry) => {
                let mut k = [0u8; 32];
                getrandom(&mut k);
                entry.set_secret(&k).map_err(|e| format!("Keychain: {e}"))?;
                Ok(Some(k))
            }
            Err(e) => Err(format!("Keychain: {e}")),
        };
    }
    #[allow(unreachable_code)]
    Ok(None)
}

#[cfg(target_os = "macos")]
fn getrandom(buf: &mut [u8]) {
    use std::io::Read;
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(buf)).expect("urandom");
}

// ---------------------------------------------------------------------------- biometrics

#[cfg(target_os = "macos")]
fn touch_id_available() -> bool {
    use objc2_local_authentication::{LAContext, LAPolicy};
    unsafe {
        let ctx = LAContext::new();
        ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthenticationWithBiometrics).is_ok()
    }
}

/// Shows the Touch ID sheet; blocks until the user answers. Call off the main thread.
#[cfg(target_os = "macos")]
fn touch_id(reason: &str) -> R<()> {
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let block = RcBlock::new(move |ok: Bool, err: *mut NSError| {
        let r = if ok.as_bool() {
            Ok(())
        } else {
            let msg = unsafe { err.as_ref() }
                .map(|e| e.localizedDescription().to_string())
                .unwrap_or_else(|| "отменено".into());
            Err(msg)
        };
        let _ = tx.send(r);
    });
    unsafe {
        let ctx = LAContext::new();
        ctx.evaluatePolicy_localizedReason_reply(
            LAPolicy::DeviceOwnerAuthenticationWithBiometrics,
            &NSString::from_str(reason),
            &block,
        );
    }
    rx.recv().map_err(|_| "Touch ID не ответил".to_string())?
}

pub fn bio_status<Rt: Runtime>(_app: &AppHandle<Rt>) -> BioStatus {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        let s = _app.native().bio_status().unwrap_or_default();
        return BioStatus { available: s.available, enabled: s.enabled, kind: "fingerprint" };
    }
    #[cfg(target_os = "macos")]
    {
        let enabled = keychain("vault-bio").and_then(|e| e.get_secret().map_err(|e| e.to_string())).is_ok();
        return BioStatus { available: touch_id_available(), enabled, kind: "touch_id" };
    }
    #[allow(unreachable_code)]
    BioStatus::default()
}

/// Stores VK behind biometrics. Blocking.
pub fn bio_enable<Rt: Runtime>(_app: &AppHandle<Rt>, _vk: &[u8]) -> R<()> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return _app.native().bio_enable(_vk);
    }
    #[cfg(target_os = "macos")]
    {
        touch_id("включить вход в сейф по Touch ID")?;
        return keychain("vault-bio")?.set_secret(_vk).map_err(|e| format!("Keychain: {e}"));
    }
    #[allow(unreachable_code)]
    Err("Биометрия недоступна".into())
}

/// Returns VK after a successful biometric check. Blocking.
pub fn bio_unlock<Rt: Runtime>(_app: &AppHandle<Rt>) -> R<Zeroizing<Vec<u8>>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return _app.native().bio_unlock().map(Zeroizing::new);
    }
    #[cfg(target_os = "macos")]
    {
        let entry = keychain("vault-bio")?;
        touch_id("открыть сейф")?;
        return entry.get_secret().map(Zeroizing::new).map_err(|e| format!("Keychain: {e}"));
    }
    #[allow(unreachable_code)]
    Err("Биометрия недоступна".into())
}

pub fn bio_disable<Rt: Runtime>(_app: &AppHandle<Rt>) -> R<()> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return _app.native().bio_disable();
    }
    #[cfg(target_os = "macos")]
    {
        return match keychain("vault-bio")?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    #[allow(unreachable_code)]
    Ok(())
}

// ---------------------------------------------------------------------------- screen, clipboard

/// Hides the window from screenshots, screen recording and the app switcher preview.
pub fn set_secure<Rt: Runtime>(app: &AppHandle<Rt>, on: bool) -> R<()> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        let _ = app;
        return app.native().set_secure(on);
    }
    #[cfg(not(target_os = "android"))]
    {
        for w in app.webview_windows().values() {
            w.set_content_protected(on).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

pub const CLIPBOARD_CLEAR_MS: u64 = 30_000;

/// Copies a secret marked as sensitive (clipboard managers skip it) and clears it after 30 s
/// unless something else was copied meanwhile.
pub fn copy_secret<Rt: Runtime>(app: &AppHandle<Rt>, text: String) -> R<()> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return app.native().copy_sensitive(&text, CLIPBOARD_CLEAR_MS);
    }
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
            use objc2_foundation::NSString;
            let pb = NSPasteboard::generalPasteboard();
            pb.clearContents();
            let ok = pb.setString_forType(&NSString::from_str(&text), unsafe { NSPasteboardTypeString });
            // http://nspasteboard.org: clipboard managers do not record concealed items
            pb.setString_forType(&NSString::from_str(""), &NSString::from_str("org.nspasteboard.ConcealedType"));
            let _ = tx.send((ok, pb.changeCount()));
        })
        .map_err(|e| e.to_string())?;
        let (ok, count) = rx.recv().map_err(|e| e.to_string())?;
        if !ok {
            return Err("Не удалось скопировать".into());
        }
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(CLIPBOARD_CLEAR_MS));
            let _ = app.run_on_main_thread(move || {
                let pb = objc2_app_kit::NSPasteboard::generalPasteboard();
                if pb.changeCount() == count {
                    pb.clearContents();
                }
            });
        });
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        let _ = (app, text);
        Err("not supported".into())
    }
}

// ---------------------------------------------------------------------------- files

/// Lets the user pick a file. Blocking.
pub fn pick_file<Rt: Runtime>(app: &AppHandle<Rt>, title: &str, ext: &[&str], mime: &str) -> R<Option<PickedFile>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        let _ = (title, ext);
        return Ok(app.native().pick_file(mime)?.map(|p| PickedFile { path: p.path, name: p.name, origin: p.uri }));
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let _ = mime;
        let mut d = app.dialog().file().set_title(title);
        if !ext.is_empty() {
            d = d.add_filter(title, ext);
        }
        let Some(p) = d.blocking_pick_file() else { return Ok(None) };
        let path = p.into_path().map_err(|e| e.to_string())?;
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let s = path.display().to_string();
        Ok(Some(PickedFile { path: s.clone(), name, origin: s }))
    }
}

pub fn delete_picked<Rt: Runtime>(_app: &AppHandle<Rt>, origin: &str) -> R<()> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return match _app.native().delete_document(origin)? {
            true => Ok(()),
            false => Err("Файл не удалён".into()),
        };
    }
    #[cfg(not(target_os = "android"))]
    {
        std::fs::remove_file(origin).map_err(|e| e.to_string())
    }
}

/// Asks where to save `name`; returns the chosen path (desktop) — or, on Android, copies
/// `src` there itself and returns a description.
pub fn save_file<Rt: Runtime>(app: &AppHandle<Rt>, src: &std::path::Path, name: &str) -> R<Option<String>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        let saved = app.native().save_file(&src.display().to_string(), name, "application/octet-stream")?;
        return Ok(saved.then(|| name.to_string()));
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let Some(p) = app.dialog().file().set_file_name(name).blocking_save_file() else { return Ok(None) };
        let path = p.into_path().map_err(|e| e.to_string())?;
        std::fs::rename(src, &path).or_else(|_| std::fs::copy(src, &path).map(|_| ())).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(src);
        Ok(Some(path.display().to_string()))
    }
}

/// Lets the user choose a folder (desktop only).
pub fn pick_folder<Rt: Runtime>(app: &AppHandle<Rt>) -> R<Option<String>> {
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let Some(p) = app.dialog().file().set_title("Папка для резервных копий").blocking_pick_folder() else {
            return Ok(None);
        };
        Ok(Some(p.into_path().map_err(|e| e.to_string())?.display().to_string()))
    }
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Err("Автоматические копии на Android пока не поддерживаются".into())
    }
}

#[allow(dead_code)]
fn _unused<Rt: Runtime>(a: &AppHandle<Rt>) {
    let _ = a.path();
}
