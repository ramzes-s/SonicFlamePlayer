//! window.rs — Tauri Subwindow Manager for Independent Native Windows

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use crate::commands::playback::AppState;

fn get_opening_set() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct MainWindowLockState {
    pub locked: bool,
    pub plugin_label: Option<String>,
    pub plugin_title: Option<String>,
}

fn get_locking_windows() -> &'static Mutex<Vec<(String, String)>> {
    static LOCKS: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();
    LOCKS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Checks if a subwindow label belongs to an external/built-in music downloader plugin
/// that runs its own preview audio and must pause/stop the main player & deactivate main UI.
pub fn is_exclusive_downloader_window(label: &str) -> bool {
    if label == "ym-downloader" || label == "flac-downloader" {
        return true;
    }
    if let Some(plugin_name) = label.strip_prefix("plugin-host-") {
        if let Some(runtime) = crate::plugins::get_loaded_plugin(plugin_name) {
            return crate::plugins::is_music_downloader_manifest(&runtime.manifest);
        }
        return plugin_name.to_lowercase().contains("downloader");
    }
    false
}

pub fn is_main_window_locked() -> bool {
    get_locking_windows()
        .lock()
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

pub fn get_active_locking_window_label() -> Option<String> {
    get_locking_windows()
        .lock()
        .ok()
        .and_then(|v| v.last().map(|(l, _)| l.clone()))
}

#[tauri::command]
pub fn get_main_window_lock_state_cmd() -> MainWindowLockState {
    let guard = get_locking_windows().lock().ok();
    if let Some(ref v) = guard {
        if let Some((label, title)) = v.last() {
            return MainWindowLockState {
                locked: true,
                plugin_label: Some(label.clone()),
                plugin_title: Some(title.clone()),
            };
        }
    }
    MainWindowLockState {
        locked: false,
        plugin_label: None,
        plugin_title: None,
    }
}

pub fn lock_main_window_for_subwindow(app: &AppHandle, label: &str, title: &str) {
    if !is_exclusive_downloader_window(label) {
        return;
    }

    let state = {
        let mut guard = get_locking_windows().lock().unwrap_or_else(|e| e.into_inner());
        if !guard.iter().any(|(l, _)| l == label) {
            guard.push((label.to_string(), title.to_string()));
        }
        MainWindowLockState {
            locked: true,
            plugin_label: Some(label.to_string()),
            plugin_title: Some(title.to_string()),
        }
    };

    // Force-stop main player playback immediately to prevent audio stream conflicts/overlap
    if let Some(app_state) = app.try_state::<AppState>() {
        let _ = app_state.player.stop();
        crate::windows_integration::disable_sleep_blocking();
    }
    let _ = app.emit(
        "main-playback-forced-stop",
        serde_json::json!({ "reason": label }),
    );

    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.set_enabled(false);
    }

    let _ = app.emit("main-window-lock-changed", &state);
}

pub fn unlock_main_window_for_subwindow(app: &AppHandle, label: &str) {
    let (was_removed, next_state) = {
        let mut guard = get_locking_windows().lock().unwrap_or_else(|e| e.into_inner());
        let prev_len = guard.len();
        guard.retain(|(l, _)| l != label);
        let removed = guard.len() != prev_len;
        let state = if let Some((rem_label, rem_title)) = guard.last() {
            MainWindowLockState {
                locked: true,
                plugin_label: Some(rem_label.clone()),
                plugin_title: Some(rem_title.clone()),
            }
        } else {
            MainWindowLockState {
                locked: false,
                plugin_label: None,
                plugin_title: None,
            }
        };
        (removed, state)
    };

    if !was_removed {
        return;
    }

    if !next_state.locked {
        crate::plugins::wasm_host::stop_plugin_preview();
        if let Some(main_win) = app.get_webview_window("main") {
            let _ = main_win.set_enabled(true);
            let _ = main_win.set_focus();
        }
    }

    let _ = app.emit("main-window-lock-changed", &next_state);
}

#[tauri::command]
pub async fn open_subwindow_cmd(
    app: AppHandle,
    label: String,
    title: String,
    url: String,
    width: f64,
    height: f64,
) -> Result<(), String> {
    {
        let mut opening = get_opening_set().lock().unwrap_or_else(|e| e.into_inner());
        if opening.contains(&label) {
            // Already in progress of being created
            return Ok(());
        }
        if let Some(w) = app.get_webview_window(&label) {
            lock_main_window_for_subwindow(&app, &label, &title);
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            if label.starts_with("tag-editor") || label.starts_with("tageditor") {
                if let Some(q_pos) = url.find("filepath=") {
                    let after = &url[q_pos + 9..];
                    let fp_encoded = after.split('&').next().unwrap_or("");
                    if let Ok(decoded) = urlencoding::decode(fp_encoded) {
                        let _ = w.emit("tag-editor-change-file", serde_json::json!({ "filePath": decoded.to_string() }));
                    }
                }
            }
            return Ok(());
        }
        opening.insert(label.clone());
    }

    lock_main_window_for_subwindow(&app, &label, &title);

    let (min_w, min_h) = if label == "playlists-window" {
        (860.0_f64, 480.0_f64)
    } else {
        (480.0_f64, 360.0_f64)
    };

    // Check if user previously resized and saved dimensions for this window, and resolve active UI theme
    let mut active_theme_id = "oled-black".to_string();
    let (target_w, target_h) = {
        let mut w_val = width.max(min_w);
        let mut h_val = height.max(min_h);
        let key = if label.starts_with("tageditor") || label.starts_with("tag-editor") {
            "tag_editor"
        } else {
            &label
        };
        if let Some(app_state) = app.try_state::<AppState>() {
            if let Ok(conn) = app_state.db.get() {
                if let Ok(Some(theme)) = crate::db::queries::get_setting(&conn, "ui_theme") {
                    if !theme.trim().is_empty() {
                        active_theme_id = theme;
                    }
                }
                if let Ok(Some(saved)) = crate::db::queries::get_setting(&conn, &format!("window_size_{}", key)) {
                    let parts: Vec<&str> = saved.split(',').collect();
                    if parts.len() == 2 {
                        if let (Ok(pw), Ok(ph)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                            if pw >= 400.0 && ph >= 300.0 {
                                // Reset old stale 840x620 default for settings window to golden 760x520
                                if key == "settings-window" && pw == 840.0 && ph == 620.0 {
                                    w_val = width;
                                    h_val = height;
                                } else {
                                    w_val = pw.max(min_w);
                                    h_val = ph.max(min_h);
                                }
                            }
                        }
                    }
                }
            }
        }
        (w_val, h_val)
    };

    let bg_color = match active_theme_id.as_str() {
        "nord-glass" => tauri::utils::config::Color(15, 20, 28, 255),
        "daylight-studio" => tauri::utils::config::Color(243, 241, 236, 255),
        "sapphire-glass" => tauri::utils::config::Color(8, 18, 36, 255),
        _ => tauri::utils::config::Color(0, 0, 0, 255),
    };

    let init_script = format!(
        r#"
        window.__SUBWINDOW_QUERY__ = {:?};
        window.__SUBWINDOW_LABEL__ = {:?};
        try {{ document.documentElement.setAttribute("data-theme", {:?}); }} catch (e) {{}}
        "#,
        url, label, active_theme_id
    );

    let app_for_unlock = app.clone();
    let label_for_unlock = label.clone();

    let build_label = label.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let r = WebviewWindowBuilder::new(&app, &build_label, WebviewUrl::App("index.html".into()))
            .title(&title)
            .inner_size(target_w, target_h)
            .min_inner_size(min_w, min_h)
            .center()
            .visible(false)
            .background_color(bg_color)
            .resizable(true)
            .maximizable(false)
            .decorations(false)
            .shadow(false)
            .initialization_script(&init_script)
            .build();
        if let Ok(mut set) = get_opening_set().lock() {
            set.remove(&build_label);
        }
        if let Ok(ref win) = r {
            apply_dwm_window_theme(win, &active_theme_id);

            let win_clone = win.clone();
            tauri::async_runtime::spawn_blocking(move || {
                std::thread::sleep(std::time::Duration::from_millis(300));
                let _ = win_clone.show();
                let _ = win_clone.set_focus();
            });
        }
        r.map_err(|e| e.to_string())
    })
    .await;

    match res {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => {
            if let Ok(mut set) = get_opening_set().lock() {
                set.remove(&label);
            }
            unlock_main_window_for_subwindow(&app_for_unlock, &label_for_unlock);
            Err(e)
        }
        Err(join_err) => {
            if let Ok(mut set) = get_opening_set().lock() {
                set.remove(&label);
            }
            unlock_main_window_for_subwindow(&app_for_unlock, &label_for_unlock);
            Err(join_err.to_string())
        }
    }
}

#[tauri::command]
pub async fn close_subwindow_cmd(app: AppHandle, label: String) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.close();
    }
    Ok(())
}

pub fn apply_dwm_window_theme(_win: &tauri::WebviewWindow, _theme_id: &str) {
    #[cfg(target_os = "windows")]
    {
        if let Ok(hwnd) = _win.hwnd() {
            use std::ffi::c_void;
            const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
            const DWMWA_BORDER_COLOR: u32 = 34;
            const DWMWA_COLOR_NONE: u32 = 0xFFFFFFFE;
            const DWMWCP_DONOTROUND: u32 = 1;
            const DWMWCP_ROUND: u32 = 2;

            extern "system" {
                fn DwmSetWindowAttribute(
                    hwnd: isize,
                    dwAttribute: u32,
                    pvAttribute: *const c_void,
                    cbAttribute: u32,
                ) -> i32;
            }
            let corner_pref: u32 = match _theme_id {
                "nord-glass" | "daylight-studio" | "sapphire-glass" | "milk-blush" | "monochrome-noir" | "crimson-gloss" => DWMWCP_ROUND,
                _ => DWMWCP_DONOTROUND,
            };
            unsafe {
                let color: u32 = DWMWA_COLOR_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd.0 as isize,
                    DWMWA_BORDER_COLOR,
                    &color as *const u32 as *const c_void,
                    std::mem::size_of::<u32>() as u32,
                );
                let _ = DwmSetWindowAttribute(
                    hwnd.0 as isize,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &corner_pref as *const u32 as *const c_void,
                    std::mem::size_of::<u32>() as u32,
                );
            }
        }
    }
}

#[tauri::command]
pub fn set_windows_theme_corners_cmd(app: AppHandle, theme_id: String) -> Result<(), String> {
    for (lbl, win) in app.webview_windows() {
        if lbl == "mini-widget-window" {
            apply_dwm_window_theme(&win, "oled-black");
        } else {
            apply_dwm_window_theme(&win, &theme_id);
        }
    }
    Ok(())
}

fn disable_dwm_border(_win: &tauri::WebviewWindow) {
    apply_dwm_window_theme(_win, "oled-black");
}

pub fn minimize_to_mini_widget_impl(app: &AppHandle) {
    // 1. Show system tray icon
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_visible(true);
    }

    // 2. Hide main player window (and clear Windows minimized state if triggered via taskbar)
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.unminimize();
        let _ = main_win.hide();
    }

    // 3. Close any open modal/subwindows (matching MusicPlayer2's ipc_server.send_close())
    for (lbl, w) in app.webview_windows() {
        if lbl != "main" && lbl != "mini-widget-window" {
            let _ = w.close();
        }
    }

    // 4. Show or build the Mini Player Widget (480x56, transparent, always on top, bottom-right)
    if let Some(mini) = app.get_webview_window("mini-widget-window") {
        let _ = mini.set_always_on_top(true);
        let _ = mini.show();
        let _ = mini.emit("mini-widget-refresh", ());
        return;
    }

    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (pos_x, pos_y) = if let Some(main_win) = app_clone.get_webview_window("main") {
            if let Ok(Some(mon)) = main_win.primary_monitor() {
                let scale = mon.scale_factor();
                let wa = mon.work_area();
                let right_logical = (wa.position.x + wa.size.width as i32) as f64 / scale;
                let bottom_logical = (wa.position.y + wa.size.height as i32) as f64 / scale;
                (
                    (right_logical - 480.0 - 1.0).max(0.0),
                    (bottom_logical - 56.0 - 1.0).max(0.0),
                )
            } else {
                (100.0, 100.0)
            }
        } else {
            (100.0, 100.0)
        };

        let initial_opacity: i32 = app_clone
            .try_state::<AppState>()
            .and_then(|st| st.db.get().ok())
            .and_then(|conn| crate::db::queries::get_setting(&conn, "mini_widget_opacity").ok().flatten())
            .and_then(|v| v.parse::<i32>().ok())
            .map(|v| v.clamp(0, 80))
            .unwrap_or(40);

        let url = "index.html?window=mini-widget";
        let init_script = format!(
            r#"
            window.__SUBWINDOW_QUERY__ = {:?};
            window.__SUBWINDOW_LABEL__ = "mini-widget-window";
            window.__MINI_WIDGET_OPACITY__ = {};
            try {{ document.documentElement.classList.add("mini-widget-mode"); }} catch (e) {{}}
            "#,
            url, initial_opacity
        );

        let res = WebviewWindowBuilder::new(&app_clone, "mini-widget-window", WebviewUrl::App("index.html".into()))
            .title("SonicFlame Mini")
            .inner_size(480.0, 56.0)
            .position(pos_x, pos_y)
            .visible(false)
            .transparent(true)
            .background_color(tauri::window::Color(0, 0, 0, 0))
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .initialization_script(&init_script)
            .build();

        if let Ok(mini_win) = res {
            disable_dwm_border(&mini_win);
            let mini_clone = mini_win.clone();
            tauri::async_runtime::spawn_blocking(move || {
                std::thread::sleep(std::time::Duration::from_millis(120));
                let _ = mini_clone.show();
            });
        }
    });
}

pub fn restore_from_mini_widget_impl(app: &AppHandle) {
    if let Some(mini) = app.get_webview_window("mini-widget-window") {
        let _ = mini.hide();
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.show();
        let _ = main_win.unminimize();
        let _ = main_win.set_focus();
    }
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_visible(false);
    }
}

#[tauri::command]
pub async fn minimize_to_mini_widget_cmd(app: AppHandle) -> Result<(), String> {
    minimize_to_mini_widget_impl(&app);
    Ok(())
}

#[tauri::command]
pub async fn restore_from_mini_widget_cmd(app: AppHandle) -> Result<(), String> {
    restore_from_mini_widget_impl(&app);
    Ok(())
}
