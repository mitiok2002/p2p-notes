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

#[cfg(any(target_os = "macos", test))]
fn parse_has_team_id(stderr: &str) -> bool {
    stderr.lines().any(|line| {
        line.trim()
            .strip_prefix("TeamIdentifier=")
            .is_some_and(|val| {
                let val = val.trim();
                !val.is_empty() && val != "not set"
            })
    })
}

#[cfg(target_os = "macos")]
fn has_apple_team_id() -> bool {
    static HAS_APPLE_TEAM_ID: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS_APPLE_TEAM_ID.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let Ok(output) = std::process::Command::new("/usr/bin/codesign")
            .arg("-dv")
            .arg(&exe)
            .output()
        else {
            return false;
        };
        if !output.status.success() {
            return false;
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let has_id = parse_has_team_id(&stderr);
        tracing::debug!("macOS codesign TeamIdentifier present: {}", has_id);
        has_id
    })
}

#[allow(dead_code)]
fn use_file_backend() -> bool {
    #[cfg(target_os = "macos")]
    {
        !has_apple_team_id()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[allow(dead_code)]
fn data_dir<Rt: Runtime>(app: &AppHandle<Rt>) -> R<std::path::PathBuf> {
    match std::env::var_os("NOTES_DATA_DIR") {
        Some(d) => Ok(d.into()),
        None => app.path().app_data_dir().map_err(|e| e.to_string()),
    }
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn write_key_file_at(path: &std::path::Path, key: &[u8]) -> R<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.write_all(key).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn read_key_file_at(path: &std::path::Path) -> Option<Zeroizing<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) if !bytes.is_empty() => Some(Zeroizing::new(bytes)),
        Ok(_) => None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            tracing::warn!("Could not read key file {}: {}", path.display(), e);
            None
        }
    }
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn delete_key_file_at(path: &std::path::Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("Could not delete key file {}: {}", path.display(), e),
    }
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
        let dir = data_dir(_app)?;
        let key_file = dir.join("db-key.bin");
        if use_file_backend() {
            if let Some(bytes) = read_key_file_at(&key_file) {
                if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
                    return Ok(Some(arr));
                }
            }
            if dir.join("notes.db").exists() {
                let entry = keychain("database-key")?;
                return match entry.get_secret() {
                    Ok(v) => {
                        let v = Zeroizing::new(v);
                        let arr: [u8; 32] = v
                            .as_slice()
                            .try_into()
                            .map_err(|_| "bad database key in Keychain")?;
                        write_key_file_at(&key_file, &arr)?;
                        let _ = entry.delete_credential();
                        Ok(Some(arr))
                    }
                    Err(keyring::Error::NoEntry) => {
                        let mut k = [0u8; 32];
                        getrandom(&mut k);
                        write_key_file_at(&key_file, &k)?;
                        Ok(Some(k))
                    }
                    Err(e) => Err(format!("Keychain: {e}")),
                };
            }
            let mut k = [0u8; 32];
            getrandom(&mut k);
            write_key_file_at(&key_file, &k)?;
            return Ok(Some(k));
        }

        let entry = keychain("database-key")?;
        return match entry.get_secret() {
            Ok(v) => {
                let v = Zeroizing::new(v);
                Ok(Some(v.as_slice().try_into().map_err(|_| "bad database key in Keychain")?))
            }
            Err(keyring::Error::NoEntry) => {
                if let Some(bytes) = read_key_file_at(&key_file) {
                    if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
                        entry.set_secret(&arr).map_err(|e| format!("Keychain: {e}"))?;
                        delete_key_file_at(&key_file);
                        return Ok(Some(arr));
                    }
                }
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

#[cfg(target_os = "macos")]
fn vault_bio_path<Rt: Runtime>(app: &AppHandle<Rt>) -> R<std::path::PathBuf> {
    data_dir(app).map(|d| d.join("vault-bio.bin"))
}

#[cfg(target_os = "macos")]
fn vault_bio_flag_path<Rt: Runtime>(app: &AppHandle<Rt>) -> R<std::path::PathBuf> {
    data_dir(app).map(|d| d.join("vault-bio.enabled"))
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
        let enabled = if use_file_backend() {
            vault_bio_path(_app).map(|p| p.exists()).unwrap_or(false)
        } else {
            vault_bio_flag_path(_app).map(|p| p.exists()).unwrap_or(false)
        };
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
        if use_file_backend() {
            write_key_file_at(&vault_bio_path(_app)?, _vk)?;
            if let Ok(flag) = vault_bio_flag_path(_app) {
                delete_key_file_at(&flag);
            }
            return Ok(());
        }
        keychain("vault-bio")?.set_secret(_vk).map_err(|e| format!("Keychain: {e}"))?;
        write_key_file_at(&vault_bio_flag_path(_app)?, &[])?;
        if let Ok(bin) = vault_bio_path(_app) {
            delete_key_file_at(&bin);
        }
        return Ok(());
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
        touch_id("открыть сейф")?;
        if use_file_backend() {
            return read_key_file_at(&vault_bio_path(_app)?)
                .ok_or_else(|| "Вход по Touch ID не включён".into());
        }
        return keychain("vault-bio")?.get_secret().map(Zeroizing::new).map_err(|e| format!("Keychain: {e}"));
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
        if let Ok(bin) = vault_bio_path(_app) {
            delete_key_file_at(&bin);
        }
        if let Ok(flag) = vault_bio_flag_path(_app) {
            delete_key_file_at(&flag);
        }
        if !use_file_backend() {
            return match keychain("vault-bio")?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            };
        }
        return Ok(());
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

/// Launches the native Android QR scanner. Blocking.
pub fn scan_qr<Rt: Runtime>(app: &AppHandle<Rt>) -> R<Option<String>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return app.native().scan_qr();
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Err("QR-сканер доступен только на Android".into())
    }
}

/// Asks where to save `name` with an explicit MIME type; returns the chosen path (desktop) — or,
/// on Android, copies `src` there itself and returns a description.
pub fn save_file_with_mime<Rt: Runtime>(
    app: &AppHandle<Rt>,
    src: &std::path::Path,
    name: &str,
    mime: &str,
) -> R<Option<String>> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        let saved = app.native().save_file(&src.display().to_string(), name, mime)?;
        return Ok(saved.then(|| name.to_string()));
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_dialog::DialogExt;
        let _ = mime;
        let Some(p) = app.dialog().file().set_file_name(name).blocking_save_file() else { return Ok(None) };
        let path = p.into_path().map_err(|e| e.to_string())?;
        std::fs::rename(src, &path).or_else(|_| std::fs::copy(src, &path).map(|_| ())).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(src);
        Ok(Some(path.display().to_string()))
    }
}

/// Asks where to save `name`; returns the chosen path (desktop) — or, on Android, copies
/// `src` there itself and returns a description.
pub fn save_file<Rt: Runtime>(app: &AppHandle<Rt>, src: &std::path::Path, name: &str) -> R<Option<String>> {
    save_file_with_mime(app, src, name, "application/octet-stream")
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
pub fn ensure_microphone_permission() -> R<()> {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "AVFoundation", kind = "framework")]
        extern "C" {}

        use block2::RcBlock;
        use objc2::msg_send;
        use objc2::runtime::{AnyClass, Bool};
        use objc2_foundation::NSString;

        const DENIED_MSG: &str = "Нет доступа к микрофону. Разрешите доступ для Notes P2P в Системных настройках → Конфиденциальность и безопасность → Микрофон.";

        let cls = AnyClass::get(c"AVCaptureDevice")
            .ok_or_else(|| "AVCaptureDevice недоступен".to_string())?;
        let media_type = NSString::from_str("soun");
        // AVAuthorizationStatus: 0 = NotDetermined, 1 = Restricted, 2 = Denied, 3 = Authorized
        let status: isize = unsafe { msg_send![cls, authorizationStatusForMediaType: &*media_type] };
        match status {
            3 => return Ok(()),
            0 => {
                let (tx, rx) = std::sync::mpsc::sync_channel::<bool>(1);
                let block = RcBlock::new(move |granted: Bool| {
                    let _ = tx.send(granted.as_bool());
                });
                unsafe {
                    let _: () = msg_send![cls, requestAccessForMediaType: &*media_type, completionHandler: &*block];
                }
                let granted = rx
                    .recv()
                    .map_err(|_| "Не удалось получить ответ на запрос доступа к микрофону".to_string())?;
                if granted {
                    return Ok(());
                }
                return Err(DENIED_MSG.to_string());
            }
            _ => return Err(DENIED_MSG.to_string()),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

#[allow(dead_code)]
fn _unused<Rt: Runtime>(a: &AppHandle<Rt>) {
    let _ = a.path();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_has_team_id_recognizes_real_team_id_and_rejects_not_set() {
        let apple_signed = "\
Executable=/Applications/NotesP2P.app/Contents/MacOS/notes-p2p
Identifier=com.mitiok2002.notesp2p
TeamIdentifier=ABCDE12345
Runtime Version=26.5.0
";
        assert!(parse_has_team_id(apple_signed));

        let ad_hoc_signed = "\
Executable=/Applications/NotesP2P.app/Contents/MacOS/notes-p2p
Identifier=com.mitiok2002.notesp2p
TeamIdentifier=not set
Runtime Version=26.5.0
";
        assert!(!parse_has_team_id(ad_hoc_signed));

        assert!(!parse_has_team_id("TeamIdentifier=\n"));
        assert!(!parse_has_team_id("TeamIdentifier=   \n"));
        assert!(!parse_has_team_id("code object is not signed at all\n"));
    }

    #[cfg(unix)]
    #[test]
    fn key_file_roundtrip_sets_0600_permissions_and_deletes() {
        use std::os::unix::fs::PermissionsExt;

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "notes-p2p-key-test-{}-{}",
            std::process::id(),
            unique
        ));
        let path = root.join("nested").join("db-key.bin");

        assert!(read_key_file_at(&path).is_none());

        let key = b"0123456789abcdef0123456789abcdef";
        write_key_file_at(&path, key).expect("write_key_file_at should succeed");

        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(read_key_file_at(&path).as_deref().map(Vec::as_slice), Some(key.as_slice()));

        let key2 = b"fedcba9876543210fedcba9876543210";
        write_key_file_at(&path, key2).expect("overwrite should succeed");
        let mode2 = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode2, 0o600);
        assert_eq!(read_key_file_at(&path).as_deref().map(Vec::as_slice), Some(key2.as_slice()));

        delete_key_file_at(&path);
        assert!(!path.exists());
        assert!(read_key_file_at(&path).is_none());
        delete_key_file_at(&path);

        let _ = std::fs::remove_dir_all(&root);
    }
}
