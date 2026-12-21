//! Floating desktop voice HUD overlay window.

use crate::R;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
const HUD_LABEL: &str = "voice-hud";
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const HUD_WIDTH: f64 = 400.0;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const HUD_HEIGHT: f64 = 96.0;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const HUD_BOTTOM_MARGIN: f64 = 48.0;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn position_hud_bottom_center(app: &tauri::AppHandle, win: &tauri::WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|cursor| {
            app.available_monitors().ok().and_then(|monitors| {
                monitors.into_iter().find(|m| {
                    let pos = m.position();
                    let size = m.size();
                    let x0 = pos.x as f64;
                    let y0 = pos.y as f64;
                    let x1 = x0 + size.width as f64;
                    let y1 = y0 + size.height as f64;
                    cursor.x >= x0 && cursor.x < x1 && cursor.y >= y0 && cursor.y < y1
                })
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten());

    let Some(monitor) = monitor else {
        return;
    };

    let scale = monitor.scale_factor();
    let hud_phys_w = HUD_WIDTH * scale;
    let hud_phys_h = HUD_HEIGHT * scale;
    let margin_phys = HUD_BOTTOM_MARGIN * scale;
    let pos = monitor.position();
    let size = monitor.size();

    let x = pos.x as f64 + (size.width as f64 - hud_phys_w) / 2.0;
    let y = pos.y as f64 + size.height as f64 - hud_phys_h - margin_phys;
    let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
        x.round() as i32,
        y.round() as i32,
    )));
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn get_or_create_hud(app: &tauri::AppHandle) -> R<tauri::WebviewWindow> {
    use tauri::Manager;

    if let Some(existing) = app.get_webview_window(HUD_LABEL) {
        return Ok(existing);
    }

    tauri::WebviewWindowBuilder::new(
        app,
        HUD_LABEL,
        tauri::WebviewUrl::App("index.html?hud=1".into()),
    )
    .title("Notes P2P Voice")
    .inner_size(HUD_WIDTH, HUD_HEIGHT)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .focused(false)
    .visible(false)
    .accept_first_mouse(true)
    .build()
    .map_err(crate::err)
}

#[tauri::command]
pub async fn show_voice_hud(app: tauri::AppHandle) -> R<()> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let win = get_or_create_hud(&app)?;
        position_hud_bottom_center(&app, &win);

        #[cfg(target_os = "macos")]
        {
            let w = win.clone();
            app.run_on_main_thread(move || {
                use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
                match w.ns_window() {
                    Ok(ptr) if !ptr.is_null() => {
                        // SAFETY: Tauri returns a valid autoreleased NSWindow pointer on the main thread.
                        let ns_win = unsafe { &*(ptr as *mut NSWindow) };
                        let behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
                            | NSWindowCollectionBehavior::FullScreenAuxiliary;
                        ns_win.setCollectionBehavior(behavior);
                        ns_win.orderFrontRegardless();
                    }
                    Ok(_) => tracing::warn!("voice-hud ns_window() returned null"),
                    Err(e) => tracing::warn!("voice-hud ns_window() failed: {e}"),
                }
            })
            .map_err(crate::err)?;
        }

        #[cfg(not(target_os = "macos"))]
        {
            win.show().map_err(crate::err)?;
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
    }
    Ok(())
}

#[tauri::command]
pub async fn hide_voice_hud(app: tauri::AppHandle) -> R<()> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use tauri::Manager;
        if let Some(win) = app.get_webview_window(HUD_LABEL) {
            win.hide().map_err(crate::err)?;
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
    }
    Ok(())
}
