//! Tauri shell: thin commands over `notes-core`. All logic lives in the core crate.

mod hud;
mod platform;
mod updater;
mod voice;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use notes_core::{
    backup::BackupStats, bitwarden::ImportStats, Config, Core, Device, Event, Folder,
    NoteChecklist, NoteRow, QuickTask, TagCount, VaultStatus,
};
use serde::Serialize;
use tauri::{
    ipc::{InvokeBody, Request, Response},
    Emitter, Manager, State,
};

struct AppState {
    core: Core,
}

type R<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn header(req: &Request<'_>, name: &str) -> R<String> {
    let raw = req
        .headers()
        .get(name)
        .ok_or_else(|| format!("missing header {name}"))?
        .to_str()
        .map_err(err)?;
    Ok(percent_decode(raw))
}

/// Binary payload of a command. Desktop webviews send the bytes raw; Android's IPC bridge only
/// carries JSON, so there the frontend sends `{ "b64": "..." }` instead.
fn raw_body<'a>(req: &'a Request<'_>) -> R<std::borrow::Cow<'a, [u8]>> {
    match req.body() {
        InvokeBody::Raw(b) => Ok(std::borrow::Cow::Borrowed(b)),
        InvokeBody::Json(v) => {
            let s = v.get("b64").and_then(|x| x.as_str()).ok_or("expected binary body")?;
            Ok(std::borrow::Cow::Owned(B64.decode(s).map_err(err)?))
        }
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Serialize)]
struct AppInfo {
    device_id: String,
    device_name: String,
    platform: &'static str,
    data_dir: String,
    version: &'static str,
}

#[tauri::command]
fn app_info(s: State<'_, AppState>) -> AppInfo {
    AppInfo {
        device_id: s.core.device_id().to_string(),
        device_name: s.core.device_name(),
        platform: std::env::consts::OS,
        data_dir: s.core.data_dir().display().to_string(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command]
async fn list_notes(
    s: State<'_, AppState>,
    folder: Option<String>,
    query: Option<String>,
    trash: bool,
    include_subfolders: Option<bool>,
    tag: Option<String>,
) -> R<Vec<NoteRow>> {
    let core = s.core.clone();
    blocking(move || {
        core.list_notes(
            folder.as_deref(),
            query.as_deref(),
            trash,
            include_subfolders,
            tag.as_deref(),
        )
        .map_err(err)
    })
    .await
}

#[tauri::command]
async fn list_folders(s: State<'_, AppState>) -> R<Vec<Folder>> {
    let core = s.core.clone();
    blocking(move || core.folders().map_err(err)).await
}

#[tauri::command]
fn create_note(s: State<'_, AppState>, folder: String) -> R<String> {
    s.core.create_note(&folder).map_err(err)
}

#[tauri::command]
async fn note_snapshot(s: State<'_, AppState>, id: String) -> R<Response> {
    let core = s.core.clone();
    let bytes = blocking(move || core.note_snapshot(&id).map_err(err)).await?;
    Ok(Response::new(bytes))
}

#[tauri::command]
async fn push_note_update(s: State<'_, AppState>, request: Request<'_>) -> R<()> {
    let id = header(&request, "x-note-id")?;
    let bytes = raw_body(&request)?.into_owned();
    let core = s.core.clone();
    blocking(move || core.push_note_update(&id, &bytes).map_err(err)).await
}

#[tauri::command]
fn move_note(s: State<'_, AppState>, id: String, folder: String) -> R<()> {
    s.core.move_note(&id, &folder).map_err(err)
}

#[tauri::command]
fn pin_note(s: State<'_, AppState>, id: String, pinned: bool) -> R<()> {
    s.core.pin_note(&id, pinned).map_err(err)
}

#[tauri::command]
fn delete_note(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.delete_note(&id).map_err(err)
}

#[tauri::command]
fn restore_note(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.restore_note(&id).map_err(err)
}

#[tauri::command]
fn purge_note(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.purge_note(&id).map_err(err)
}

#[tauri::command]
fn create_folder(
    s: State<'_, AppState>,
    name: String,
    parent_id: Option<String>,
    color: Option<String>,
    icon: Option<String>,
) -> R<String> {
    s.core
        .create_folder(name.trim(), parent_id.as_deref(), color.as_deref(), icon.as_deref())
        .map_err(err)
}

#[tauri::command]
fn update_folder(
    s: State<'_, AppState>,
    id: String,
    name: Option<String>,
    color: Option<String>,
    clear_color: Option<bool>,
    icon: Option<String>,
    clear_icon: Option<bool>,
) -> R<()> {
    let color_opt = if clear_color == Some(true) {
        Some(None)
    } else {
        color.as_deref().map(Some)
    };
    let icon_opt = if clear_icon == Some(true) {
        Some(None)
    } else {
        icon.as_deref().map(Some)
    };
    s.core
        .update_folder(&id, name.as_deref(), color_opt, icon_opt)
        .map_err(err)
}

#[tauri::command]
fn move_folder(s: State<'_, AppState>, id: String, parent_id: String) -> R<()> {
    s.core.move_folder(&id, &parent_id).map_err(err)
}

#[tauri::command]
async fn list_tags(s: State<'_, AppState>) -> R<Vec<TagCount>> {
    let core = s.core.clone();
    blocking(move || core.list_tags().map_err(err)).await
}

#[tauri::command]
fn add_note_tag(s: State<'_, AppState>, id: String, tag: String, vault: Option<bool>) -> R<()> {
    s.core.add_note_tag(&id, &tag, vault).map_err(err)
}

#[tauri::command]
fn remove_note_tag(s: State<'_, AppState>, id: String, tag: String, vault: Option<bool>) -> R<()> {
    s.core.remove_note_tag(&id, &tag, vault).map_err(err)
}

#[tauri::command]
async fn move_note_to_vault(s: State<'_, AppState>, id: String) -> R<String> {
    let core = s.core.clone();
    blocking(move || core.move_note_to_vault(&id).map_err(err)).await
}

#[tauri::command]
async fn list_quick_tasks(s: State<'_, AppState>) -> R<Vec<QuickTask>> {
    let core = s.core.clone();
    blocking(move || core.list_quick_tasks().map_err(err)).await
}

#[tauri::command]
fn create_quick_task(s: State<'_, AppState>, text: String, due: Option<String>) -> R<String> {
    s.core.create_quick_task(&text, due.as_deref()).map_err(err)
}

#[tauri::command]
fn update_quick_task(
    s: State<'_, AppState>,
    id: String,
    text: Option<String>,
    due: Option<String>,
    clear_due: Option<bool>,
    done: Option<bool>,
) -> R<()> {
    s.core
        .update_quick_task(&id, text.as_deref(), due.as_deref(), clear_due, done)
        .map_err(err)
}

#[tauri::command]
fn delete_quick_task(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.delete_quick_task(&id).map_err(err)
}

#[tauri::command]
fn clear_completed_quick_tasks(s: State<'_, AppState>, scope: String, today: String) -> R<usize> {
    s.core.clear_completed_quick_tasks(&scope, &today).map_err(err)
}

#[tauri::command]
async fn list_note_checklists(s: State<'_, AppState>) -> R<Vec<NoteChecklist>> {
    let core = s.core.clone();
    blocking(move || core.list_note_checklists().map_err(err)).await
}

#[tauri::command]
fn toggle_note_check_item(s: State<'_, AppState>, note_id: String, item_idx: usize) -> R<()> {
    s.core.toggle_note_check_item(&note_id, item_idx).map_err(err)
}

#[tauri::command]
fn set_note_check_due(s: State<'_, AppState>, note_id: String, item_idx: usize, due: Option<String>) -> R<()> {
    s.core.set_note_check_due(&note_id, item_idx, due.as_deref()).map_err(err)
}

#[tauri::command]
fn add_note_check_item(s: State<'_, AppState>, note_id: String, text: String, due: Option<String>) -> R<()> {
    s.core.add_note_check_item(&note_id, &text, due.as_deref()).map_err(err)
}

#[tauri::command]
fn clear_note_completed_items(s: State<'_, AppState>, note_id: String) -> R<usize> {
    s.core.clear_note_completed_items(&note_id).map_err(err)
}

#[tauri::command]
fn create_note_list(s: State<'_, AppState>, title: String, folder: Option<String>) -> R<String> {
    s.core.create_note_list(&title, folder.as_deref()).map_err(err)
}

#[tauri::command]
async fn pdf_text_preview(s: State<'_, AppState>, hash: String) -> R<Option<String>> {
    let core = s.core.clone();
    blocking(move || core.pdf_text_preview(&hash).map_err(err)).await
}

#[tauri::command]
fn rename_folder(s: State<'_, AppState>, id: String, name: String) -> R<()> {
    s.core.rename_folder(&id, name.trim()).map_err(err)
}

#[tauri::command]
fn delete_folder(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.delete_folder(&id).map_err(err)
}

#[tauri::command]
fn devices(s: State<'_, AppState>) -> R<Vec<Device>> {
    s.core.devices().map_err(err)
}

#[tauri::command]
async fn sync_network_changed(s: State<'_, AppState>) -> R<()> {
    s.core.network_changed().await;
    Ok(())
}

#[tauri::command]
fn rename_device(s: State<'_, AppState>, name: String) -> R<()> {
    s.core.rename_device(name.trim()).map_err(err)
}

#[tauri::command]
fn remove_device(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.remove_device(&id).map_err(err)
}

#[tauri::command]
fn invite_code(s: State<'_, AppState>) -> R<String> {
    s.core.invite_code().map_err(err)
}

#[tauri::command]
async fn join(s: State<'_, AppState>, code: String) -> R<String> {
    let core = s.core.clone();
    core.join(&code).await.map_err(|e| format!("{e:#}"))
}

#[derive(Serialize)]
pub(crate) struct AttachmentInfo {
    pub hash: String,
    pub key: String,
    pub size: u64,
    pub name: String,
    pub mime: String,
}

#[tauri::command]
async fn add_attachment(s: State<'_, AppState>, request: Request<'_>) -> R<AttachmentInfo> {
    let name = header(&request, "x-name")?;
    let mime = header(&request, "x-mime").unwrap_or_default();
    let bytes = raw_body(&request)?.into_owned();
    let core = s.core.clone();
    let r = blocking(move || core.add_attachment(&bytes).map_err(err)).await?;
    Ok(AttachmentInfo { hash: r.hash, key: r.key, size: r.size, name, mime })
}

#[tauri::command]
async fn read_attachment(s: State<'_, AppState>, hash: String, key: String) -> R<Response> {
    let core = s.core.clone();
    let bytes = blocking(move || core.read_attachment(&hash, &key).map_err(err)).await?;
    Ok(Response::new(bytes))
}

#[tauri::command]
fn has_attachment(s: State<'_, AppState>, hash: String) -> bool {
    s.core.has_attachment(&hash)
}

#[tauri::command]
fn want_attachment(s: State<'_, AppState>, hash: String) {
    s.core.want_blob(&hash)
}

#[tauri::command]
fn open_attachment(app: tauri::AppHandle, s: State<'_, AppState>, hash: String, key: String, name: String) -> R<()> {
    let path = s.core.export_attachment(&hash, &key, &name).map_err(err)?;
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(err)
}

#[tauri::command]
fn drag_attachment(
    window: tauri::WebviewWindow,
    s: State<'_, AppState>,
    hash: String,
    key: String,
    name: String,
) -> R<()> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let path = s.core.export_attachment(&hash, &key, &name).map_err(err)?;
        let win = window.clone();
        window
            .run_on_main_thread(move || {
                // `drag` v2.2.0 panics on macOS if `Image::File` cannot be decoded by NSImage
                // (e.g. .txt, .zip, .docx) and does not resize large images, so always pass the
                // bundled 32x32 PNG icon as `Image::Raw`.
                let preview = drag::Image::Raw(include_bytes!("../icons/32x32.png").to_vec());
                let item = drag::DragItem::Files(vec![path]);
                let options = drag::Options::default();
                #[cfg(any(
                    target_os = "linux",
                    target_os = "dragonfly",
                    target_os = "freebsd",
                    target_os = "netbsd",
                    target_os = "openbsd"
                ))]
                let res = win.gtk_window().map_err(err).and_then(|gtk_win| {
                    drag::start_drag(&gtk_win, item, preview, |_, _| {}, options).map_err(err)
                });
                #[cfg(not(any(
                    target_os = "linux",
                    target_os = "dragonfly",
                    target_os = "freebsd",
                    target_os = "netbsd",
                    target_os = "openbsd"
                )))]
                let res = drag::start_drag(&win, item, preview, |_, _| {}, options).map_err(err);
                if let Err(e) = res {
                    tracing::warn!("drag_attachment failed: {e}");
                }
            })
            .map_err(err)?;
        Ok(())
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = (window, s, hash, key, name);
        Ok(())
    }
}

// ------------------------------------------------------------------------------ vault

/// Runs blocking core work (Argon2id, file I/O, system dialogs) off the async runtime.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> R<T> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

fn opened(app: &tauri::AppHandle) {
    if let Err(e) = platform::set_secure(app, true) {
        tracing::warn!("screen protection: {e}");
    }
}

#[tauri::command]
fn vault_status(s: State<'_, AppState>) -> VaultStatus {
    s.core.vault_status()
}

#[tauri::command]
async fn vault_create(app: tauri::AppHandle, s: State<'_, AppState>, password: String, words: Option<u8>) -> R<String> {
    let core = s.core.clone();
    let word_count = words.unwrap_or(12);
    let words = blocking(move || {
        core.vault_create_with_words(&password, notes_core::crypto::KdfParams::DEFAULT, word_count)
            .map_err(err)
    })
    .await?;
    opened(&app);
    Ok(words)
}

#[tauri::command]
async fn vault_regenerate_recovery(s: State<'_, AppState>, password: String, words: Option<u8>) -> R<String> {
    let core = s.core.clone();
    let word_count = words.unwrap_or(12);
    blocking(move || core.vault_regenerate_recovery(&password, word_count).map_err(err)).await
}

#[tauri::command]
async fn vault_unlock(app: tauri::AppHandle, s: State<'_, AppState>, password: String) -> R<()> {
    let core = s.core.clone();
    blocking(move || core.vault_unlock(&password).map_err(err)).await?;
    opened(&app);
    Ok(())
}

#[tauri::command]
async fn vault_unlock_recovery(app: tauri::AppHandle, s: State<'_, AppState>, words: String, password: String) -> R<()> {
    let core = s.core.clone();
    blocking(move || core.vault_unlock_recovery(&words, &password).map_err(err)).await?;
    // the stored biometric key still works: VK did not change
    opened(&app);
    Ok(())
}

#[tauri::command]
async fn vault_change_password(s: State<'_, AppState>, old: String, new: String) -> R<()> {
    let core = s.core.clone();
    blocking(move || core.vault_change_password(&old, &new).map_err(err)).await
}

#[tauri::command]
fn vault_lock(s: State<'_, AppState>) {
    s.core.vault_lock()
}

#[tauri::command]
fn vault_touch(s: State<'_, AppState>) {
    s.core.vault_touch()
}

#[tauri::command]
fn vault_set_autolock(s: State<'_, AppState>, secs: u64) -> R<()> {
    s.core.vault_set_autolock(secs).map_err(err)
}

#[tauri::command]
async fn vault_list(s: State<'_, AppState>, query: Option<String>, trash: bool) -> R<Vec<NoteRow>> {
    let core = s.core.clone();
    blocking(move || core.vault_list(query.as_deref(), trash).map_err(err)).await
}

#[tauri::command]
fn vault_create_note(s: State<'_, AppState>) -> R<String> {
    s.core.vault_create_note().map_err(err)
}

#[tauri::command]
async fn vault_note_snapshot(s: State<'_, AppState>, id: String) -> R<Response> {
    let core = s.core.clone();
    let bytes = blocking(move || core.vault_note_snapshot(&id).map_err(err)).await?;
    Ok(Response::new(bytes))
}

#[tauri::command]
async fn vault_push_update(s: State<'_, AppState>, request: Request<'_>) -> R<()> {
    let id = header(&request, "x-note-id")?;
    let bytes = raw_body(&request)?.into_owned();
    let core = s.core.clone();
    blocking(move || core.vault_push_update(&id, &bytes).map_err(err)).await
}

#[tauri::command]
fn vault_pin(s: State<'_, AppState>, id: String, pinned: bool) -> R<()> {
    s.core.vault_pin(&id, pinned).map_err(err)
}

#[tauri::command]
fn vault_delete(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.vault_delete(&id).map_err(err)
}

#[tauri::command]
fn vault_restore(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.vault_restore(&id).map_err(err)
}

#[tauri::command]
fn vault_purge(s: State<'_, AppState>, id: String) -> R<()> {
    s.core.vault_purge(&id).map_err(err)
}

#[tauri::command]
fn bio_status(app: tauri::AppHandle) -> platform::BioStatus {
    platform::bio_status(&app)
}

#[tauri::command]
async fn bio_enable(app: tauri::AppHandle, s: State<'_, AppState>) -> R<()> {
    let vk = s.core.vault_key().map_err(err)?;
    blocking(move || platform::bio_enable(&app, &vk)).await
}

#[tauri::command]
async fn bio_unlock(app: tauri::AppHandle, s: State<'_, AppState>) -> R<()> {
    let core = s.core.clone();
    let a = app.clone();
    blocking(move || {
        let vk = platform::bio_unlock(&a)?;
        core.vault_unlock_with_key(&vk).map_err(err)
    })
    .await?;
    opened(&app);
    Ok(())
}

#[tauri::command]
fn bio_disable(app: tauri::AppHandle) -> R<()> {
    platform::bio_disable(&app)
}

#[tauri::command]
fn bg_sync_status(_app: tauri::AppHandle) -> R<tauri_plugin_native::BgSyncStatus> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return _app.native().bg_sync_status();
    }
    #[cfg(not(target_os = "android"))]
    Ok(tauri_plugin_native::BgSyncStatus { supported: false, enabled: false })
}

#[tauri::command]
fn set_bg_sync(_app: tauri::AppHandle, _enabled: bool, _title: String, _text: String) -> R<()> {
    #[cfg(target_os = "android")]
    {
        use tauri_plugin_native::NativeExt;
        return _app.native().set_bg_sync(_enabled, &_title, &_text);
    }
    #[cfg(not(target_os = "android"))]
    Ok(())
}

#[tauri::command]
async fn copy_secret(app: tauri::AppHandle, s: State<'_, AppState>, text: String) -> R<()> {
    s.core.vault_touch();
    blocking(move || platform::copy_secret(&app, text)).await
}

#[tauri::command]
async fn set_screen_protected(app: tauri::AppHandle, on: bool) -> R<()> {
    blocking(move || platform::set_secure(&app, on)).await
}

// ------------------------------------------------------------------------------ files, backups

#[tauri::command]
async fn pick_file(app: tauri::AppHandle, kind: String) -> R<Option<platform::PickedFile>> {
    blocking(move || match kind.as_str() {
        "backup" => platform::pick_file(&app, "Резервная копия Notes P2P", &[notes_core::backup::EXTENSION], "*/*"),
        "bitwarden" => platform::pick_file(&app, "Экспорт Bitwarden (.json)", &["json"], "application/json"),
        _ => Err("unknown file kind".into()),
    })
    .await
}

/// Removes our private copy of a picked file (Android copies picks into the cache).
fn forget_copy(p: &platform::PickedFile) {
    if p.path != p.origin {
        let _ = std::fs::remove_file(&p.path);
    }
}

#[tauri::command]
fn delete_picked(app: tauri::AppHandle, file: platform::PickedFile) -> R<()> {
    forget_copy(&file);
    platform::delete_picked(&app, &file.origin)
}

#[tauri::command]
async fn import_bitwarden(s: State<'_, AppState>, file: platform::PickedFile) -> R<ImportStats> {
    let core = s.core.clone();
    blocking(move || {
        let r = std::fs::read_to_string(&file.path)
            .map_err(err)
            .map(zeroize::Zeroizing::new)
            .and_then(|json| core.import_bitwarden(&json).map_err(err));
        forget_copy(&file);
        r
    })
    .await
}

#[tauri::command]
async fn restore_backup(s: State<'_, AppState>, file: platform::PickedFile, password: String) -> R<BackupStats> {
    let core = s.core.clone();
    blocking(move || {
        let r = core.restore_backup(std::path::Path::new(&file.path), &password).map_err(err);
        if r.is_ok() {
            forget_copy(&file);
        }
        r
    })
    .await
}

#[tauri::command]
async fn backup_now(app: tauri::AppHandle, s: State<'_, AppState>) -> R<Option<String>> {
    let core = s.core.clone();
    blocking(move || {
        let name = format!("Notes P2P {}.{}", notes_core::backup::date_string(notes_core::now_ms()), notes_core::backup::EXTENSION);
        let dir = app.path().app_cache_dir().map_err(err)?;
        std::fs::create_dir_all(&dir).map_err(err)?;
        let tmp = dir.join(&name);
        core.write_backup(&tmp).map_err(err)?;
        let r = platform::save_file(&app, &tmp, &name);
        let _ = std::fs::remove_file(&tmp);
        if matches!(r, Ok(Some(_))) {
            let _ = core.set_setting("last_backup", &notes_core::now_ms().to_string());
        }
        r
    })
    .await
}

#[derive(Serialize)]
struct BackupSettings {
    dir: Option<String>,
    last: Option<i64>,
    auto_supported: bool,
}

#[tauri::command]
fn backup_settings(s: State<'_, AppState>) -> BackupSettings {
    BackupSettings {
        dir: s.core.setting("backup_dir").filter(|d| !d.is_empty()),
        last: s.core.setting("last_backup").and_then(|v| v.parse().ok()),
        auto_supported: cfg!(not(target_os = "android")),
    }
}

#[tauri::command]
async fn set_backup_dir(app: tauri::AppHandle, s: State<'_, AppState>, clear: bool) -> R<Option<String>> {
    let core = s.core.clone();
    blocking(move || {
        let dir = if clear { None } else { platform::pick_folder(&app)? };
        if clear || dir.is_some() {
            core.set_setting("backup_dir", dir.as_deref().unwrap_or("")).map_err(err)?;
        }
        if dir.is_some() {
            auto_backup_if_due(&core, true);
        }
        Ok(dir)
    })
    .await
}

#[tauri::command]
async fn scan_qr(app: tauri::AppHandle) -> R<Option<String>> {
    blocking(move || platform::scan_qr(&app)).await
}

#[tauri::command]
async fn check_for_update(app: tauri::AppHandle) -> R<Option<updater::UpdateInfo>> {
    updater::check_for_update(&app).await
}

#[tauri::command]
async fn install_update(app: tauri::AppHandle) -> R<updater::InstallUpdateResult> {
    updater::install_update(&app).await
}

#[tauri::command]
async fn save_text_file(
    app: tauri::AppHandle,
    name: String,
    content: String,
    mime: Option<String>,
) -> R<Option<String>> {
    blocking(move || {
        let dir = app.path().app_cache_dir().map_err(err)?;
        std::fs::create_dir_all(&dir).map_err(err)?;
        let safe_name = std::path::Path::new(&name)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "export.html".to_string());
        let tmp = dir.join(format!("save-{}-{safe_name}", notes_core::now_ms()));
        std::fs::write(&tmp, content.as_bytes()).map_err(err)?;
        let r = platform::save_file_with_mime(&app, &tmp, &safe_name, mime.as_deref().unwrap_or("text/html"));
        let _ = std::fs::remove_file(&tmp);
        r
    })
    .await
}

const AUTO_BACKUP_EVERY_MS: i64 = 7 * 24 * 3600 * 1000;

/// Weekly backup into the chosen folder (desktop). Needs a vault, not an open one.
fn auto_backup_if_due(core: &Core, force: bool) {
    let Some(dir) = core.setting("backup_dir").filter(|d| !d.is_empty()) else { return };
    let last: i64 = core.setting("last_backup").and_then(|v| v.parse().ok()).unwrap_or(0);
    if !force && notes_core::now_ms() - last < AUTO_BACKUP_EVERY_MS {
        return;
    }
    if !core.vault_status().exists {
        return;
    }
    match core.auto_backup(std::path::Path::new(&dir)) {
        Ok(p) => tracing::info!("backup written to {}", p.display()),
        Err(e) => tracing::warn!("automatic backup failed: {e:#}"),
    }
}

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum UiEvent {
    NoteUpdated { id: String, data: String },
    NotesChanged,
    DevicesChanged,
    BlobReady { hash: String },
    VaultNoteUpdated { id: String, data: String },
    VaultChanged,
    VaultLocked,
    TasksChanged,
}

fn default_device_name() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output() {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !name.is_empty() {
                return name;
            }
        }
        "Mac".into()
    }
    #[cfg(target_os = "android")]
    {
        "Android".into()
    }
    #[cfg(not(any(target_os = "macos", target_os = "android")))]
    {
        std::env::consts::OS.into()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "notes_core=info,notes_p2p_lib=info".into());
    #[cfg(target_os = "android")]
    {
        use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
        if let Ok(layer) = tracing_android::layer("notes-p2p") {
            let _ = tracing_subscriber::registry().with(env_filter).with(layer).try_init();
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = tracing_subscriber::fmt().with_env_filter(env_filter).try_init();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_native::init());
    #[cfg(not(target_os = "android"))]
    let builder = builder.plugin(tauri_plugin_dialog::init());
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(target_os = "macos")]
    let builder = builder.on_window_event(|window, event| {
        if window.label() == "main" {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        }
    });
    builder
        .setup(|app| {
            // NOTES_DATA_DIR lets a second copy run on the same machine (sync testing).
            let data_dir = match std::env::var_os("NOTES_DATA_DIR") {
                Some(d) => d.into(),
                None => app.path().app_data_dir()?,
            };
            let device_name = std::env::var("NOTES_DEVICE_NAME").unwrap_or_else(|_| default_device_name());
            let db_key = platform::database_key(app.handle())?;
            let core = Core::open(&Config { data_dir, device_name, public_network: true, db_key })?;
            app.manage(voice::VoiceManager::new(
                core.data_dir().join("models"),
                core.data_dir().join("voice_rules.json"),
            ));
            app.manage(AppState { core: core.clone() });
            let handle = app.handle().clone();
            let mut events = core.subscribe();
            tauri::async_runtime::spawn(async move {
                loop {
                    let ev = match events.recv().await {
                        Ok(e) => e,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    };
                    let ui = match ev {
                        Event::NoteUpdated { id, data } => UiEvent::NoteUpdated { id, data: B64.encode(data) },
                        Event::NotesChanged => UiEvent::NotesChanged,
                        Event::DevicesChanged => UiEvent::DevicesChanged,
                        Event::BlobReady { hash } => UiEvent::BlobReady { hash },
                        Event::VaultNoteUpdated { id, data } => {
                            UiEvent::VaultNoteUpdated { id, data: B64.encode(data) }
                        }
                        Event::VaultChanged => UiEvent::VaultChanged,
                        Event::VaultLocked => {
                            let _ = platform::set_secure(&handle, false);
                            UiEvent::VaultLocked
                        }
                        Event::TasksChanged => UiEvent::TasksChanged,
                    };
                    let _ = handle.emit("core-event", ui);
                }
            });
            let sync_core = core.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = sync_core.start_sync(true).await {
                    tracing::error!("sync failed to start: {e:#}");
                }
            });
            #[cfg(not(target_os = "android"))]
            {
                let backup_core = core.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(std::time::Duration::from_secs(60));
                    auto_backup_if_due(&backup_core, false);
                    std::thread::sleep(std::time::Duration::from_secs(3600 - 60));
                });
            }
            #[cfg(target_os = "android")]
            {
                let ort_handle = app.handle().clone();
                std::thread::spawn(move || {
                    use tauri_plugin_native::NativeExt;
                    match ort_handle.native().load_onnx_runtime() {
                        Ok(path) if !path.is_empty() => {
                            std::env::set_var("ORT_DYLIB_PATH", &path);
                            if let Err(e) =
                                notes_ai::init_ort_dynamic_if_needed(Some(std::path::Path::new(&path)))
                            {
                                tracing::warn!("onnxruntime init failed at {path}: {e:#}");
                            } else {
                                tracing::info!("onnxruntime initialized from {path}");
                            }
                        }
                        Ok(_) => {
                            tracing::warn!("load_onnx_runtime returned empty path; trying fallback");
                            if let Err(e) = notes_ai::init_ort_dynamic_if_needed(None) {
                                tracing::warn!("onnxruntime fallback init failed: {e:#}");
                            } else {
                                tracing::info!("onnxruntime initialized via fallback");
                            }
                        }
                        Err(e) => {
                            tracing::warn!("load_onnx_runtime failed: {e}");
                            if let Err(e) = notes_ai::init_ort_dynamic_if_needed(None) {
                                tracing::warn!("onnxruntime fallback init failed: {e:#}");
                            } else {
                                tracing::info!("onnxruntime initialized via fallback");
                            }
                        }
                    }
                    let _ = ort_handle.native().cleanup_stale_updates();
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_notes,
            list_folders,
            create_note,
            note_snapshot,
            push_note_update,
            move_note,
            pin_note,
            delete_note,
            restore_note,
            purge_note,
            create_folder,
            update_folder,
            move_folder,
            rename_folder,
            delete_folder,
            list_tags,
            add_note_tag,
            remove_note_tag,
            move_note_to_vault,
            list_quick_tasks,
            create_quick_task,
            update_quick_task,
            delete_quick_task,
            clear_completed_quick_tasks,
            list_note_checklists,
            toggle_note_check_item,
            set_note_check_due,
            add_note_check_item,
            clear_note_completed_items,
            create_note_list,
            pdf_text_preview,
            devices,
            sync_network_changed,
            rename_device,
            remove_device,
            invite_code,
            join,
            add_attachment,
            read_attachment,
            has_attachment,
            want_attachment,
            open_attachment,
            drag_attachment,
            vault_status,
            vault_create,
            vault_regenerate_recovery,
            vault_unlock,
            vault_unlock_recovery,
            vault_change_password,
            vault_lock,
            vault_touch,
            vault_set_autolock,
            vault_list,
            vault_create_note,
            vault_note_snapshot,
            vault_push_update,
            vault_pin,
            vault_delete,
            vault_restore,
            vault_purge,
            bio_status,
            bio_enable,
            bio_unlock,
            bio_disable,
            bg_sync_status,
            set_bg_sync,
            copy_secret,
            set_screen_protected,
            pick_file,
            delete_picked,
            import_bitwarden,
            restore_backup,
            backup_now,
            backup_settings,
            set_backup_dir,
            scan_qr,
            save_text_file,
            check_for_update,
            install_update,
            voice::voice_models,
            voice::voice_download_model,
            voice::voice_cancel_download,
            voice::voice_delete_model,
            voice::voice_select_model,
            voice::voice_start,
            voice::voice_stop,
            voice::voice_cancel,
            voice::voice_get_rules,
            voice::voice_save_rules,
            voice::voice_reset_rules,
            voice::voice_test_rules,
            voice::set_note_source,
            voice::set_global_voice_hotkey,
            hud::show_voice_hud,
            hud::hide_voice_hud,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows, .. } = event {
                if !has_visible_windows {
                    if let Some(win) = app_handle.get_webview_window("main") {
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}
