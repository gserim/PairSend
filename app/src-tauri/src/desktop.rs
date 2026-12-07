//! Things only computers have: the tray icon, window behaviour and start at login.

use crate::App;
use std::panic::AssertUnwindSafe;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, Theme,
};
use tauri_plugin_autostart::ManagerExt;

const TRAY: &str = "main";
/// Passed by the start-at-login entry, so the window can stay out of the way.
pub const AUTOSTART_ARG: &str = "--autostart";

pub fn show_window(handle: &AppHandle) {
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// A request that needs an answer must not wait unseen in the tray.
pub fn surface(handle: &AppHandle) {
    if let Some(w) = handle.get_webview_window("main") {
        if !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false) {
            show_window(handle);
        }
    }
}

pub fn has_tray(handle: &AppHandle) -> bool {
    handle.tray_by_id(TRAY).is_some()
}

/// Creates, relabels or removes the tray icon to match the setting.
/// Must run on the main thread.
pub fn update_tray(handle: &AppHandle) -> Result<(), String> {
    let app = handle.state::<App>();
    if !app.settings.lock().unwrap().close_to_tray {
        handle.remove_tray_by_id(TRAY);
        return Ok(());
    }
    let (open, quit) = app.tray_labels.lock().unwrap().clone();
    // On Linux the tray library is loaded at run time and panics when it is missing.
    let built = std::panic::catch_unwind(AssertUnwindSafe(|| -> tauri::Result<()> {
        let menu = Menu::with_items(
            handle,
            &[
                &MenuItem::with_id(handle, "open", &open, true, None::<&str>)?,
                &MenuItem::with_id(handle, "quit", &quit, true, None::<&str>)?,
            ],
        )?;
        if let Some(tray) = handle.tray_by_id(TRAY) {
            return tray.set_menu(Some(menu));
        }
        let mut builder = TrayIconBuilder::with_id(TRAY)
            .menu(&menu)
            .tooltip("PairSend")
            .on_menu_event(|handle, event| match event.id().as_ref() {
                "open" => show_window(handle),
                "quit" => handle.exit(0),
                _ => {}
            });
        if let Some(icon) = handle.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(handle)?;
        Ok(())
    }));
    match built {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(_) => Err("This system has no tray area".into()),
    }
}

/// Applies the window related settings.
pub fn apply_window(handle: &AppHandle) {
    let (on_top, theme) = {
        let app = handle.state::<App>();
        let s = app.settings.lock().unwrap();
        let theme = match s.theme.as_str() {
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        };
        (s.always_on_top, theme)
    };
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.set_always_on_top(on_top);
        let _ = w.set_theme(theme);
    }
}

pub fn autostart(handle: &AppHandle) -> bool {
    handle.autolaunch().is_enabled().unwrap_or(false)
}

pub fn set_autostart(handle: &AppHandle, on: bool) -> Result<(), String> {
    let launcher = handle.autolaunch();
    let result = if on { launcher.enable() } else { launcher.disable() };
    result.map_err(|e| e.to_string())
}
