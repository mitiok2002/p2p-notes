//! Tauri shell: thin commands over `notes-core`. All logic lives in the core crate.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use notes_core::{Config, Core, Device, Event, Folder, NoteRow};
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
}

#[tauri::command]
fn app_info(s: State<'_, AppState>) -> AppInfo {
    AppInfo {
        device_id: s.core.device_id().to_string(),
        device_name: s.core.device_name(),
        platform: std::env::consts::OS,
        data_dir: s.core.data_dir().display().to_string(),
    }
}

#[tauri::command]
fn list_notes(s: State<'_, AppState>, folder: Option<String>, query: Option<String>, trash: bool) -> R<Vec<NoteRow>> {
    s.core.list_notes(folder.as_deref(), query.as_deref(), trash).map_err(err)
}

#[tauri::command]
fn list_folders(s: State<'_, AppState>) -> R<Vec<Folder>> {
    s.core.folders().map_err(err)
}

#[tauri::command]
fn create_note(s: State<'_, AppState>, folder: String) -> R<String> {
    s.core.create_note(&folder).map_err(err)
}

#[tauri::command]
fn note_snapshot(s: State<'_, AppState>, id: String) -> R<Response> {
    Ok(Response::new(s.core.note_snapshot(&id).map_err(err)?))
}

#[tauri::command]
fn push_note_update(s: State<'_, AppState>, request: Request<'_>) -> R<()> {
    let id = header(&request, "x-note-id")?;
    s.core.push_note_update(&id, &raw_body(&request)?).map_err(err)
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
fn create_folder(s: State<'_, AppState>, name: String) -> R<String> {
    s.core.create_folder(name.trim()).map_err(err)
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
struct AttachmentInfo {
    hash: String,
    key: String,
    size: u64,
    name: String,
    mime: String,
}

#[tauri::command]
fn add_attachment(s: State<'_, AppState>, request: Request<'_>) -> R<AttachmentInfo> {
    let name = header(&request, "x-name")?;
    let mime = header(&request, "x-mime").unwrap_or_default();
    let r = s.core.add_attachment(&raw_body(&request)?).map_err(err)?;
    Ok(AttachmentInfo { hash: r.hash, key: r.key, size: r.size, name, mime })
}

#[tauri::command]
fn read_attachment(s: State<'_, AppState>, hash: String, key: String) -> R<Response> {
    Ok(Response::new(s.core.read_attachment(&hash, &key).map_err(err)?))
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

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum UiEvent {
    NoteUpdated { id: String, data: String },
    NotesChanged,
    DevicesChanged,
    BlobReady { hash: String },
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
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "notes_core=info,notes_p2p_lib=info".into()),
        )
        .try_init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // NOTES_DATA_DIR lets a second copy run on the same machine (sync testing).
            let data_dir = match std::env::var_os("NOTES_DATA_DIR") {
                Some(d) => d.into(),
                None => app.path().app_data_dir()?,
            };
            let device_name = std::env::var("NOTES_DEVICE_NAME").unwrap_or_else(|_| default_device_name());
            let core = Core::open(&Config { data_dir, device_name, public_network: true })?;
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
            app.manage(AppState { core });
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
            rename_folder,
            delete_folder,
            devices,
            rename_device,
            remove_device,
            invite_code,
            join,
            add_attachment,
            read_attachment,
            has_attachment,
            want_attachment,
            open_attachment,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
