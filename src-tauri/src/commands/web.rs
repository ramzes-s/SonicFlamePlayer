//! web.rs — Tauri IPC Commands for Remote Control Web Server

use std::sync::atomic::Ordering;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::commands::playback::AppState;
use crate::web::{get_local_ip, start_web_server, stop_web_server, WebPlaylistTrack};

#[derive(Serialize)]
pub struct WebServerStatusDto {
    pub is_running: bool,
    pub port: u16,
    pub allow_remote_shutdown: bool,
    pub local_ip: String,
    pub url: String,
}

#[derive(Deserialize)]
pub struct SyncWebStatePayload {
    pub playlist: Option<Vec<WebPlaylistTrack>>,
    pub playlist_title: Option<String>,
    pub sort_mode: Option<String>,
    pub repeat_mode: Option<String>,
    pub accent_color: Option<String>,
    pub current_index: Option<i32>,
    pub allow_remote_shutdown: Option<bool>,
}

#[tauri::command]
pub fn start_web_server_cmd(
    state: State<'_, AppState>,
    port: Option<u16>,
    allow_remote_shutdown: Option<bool>,
) -> Result<WebServerStatusDto, String> {
    let p = port.unwrap_or(8080);
    let shutdown = allow_remote_shutdown.unwrap_or(false);

    start_web_server(
        state.player.clone(),
        state.db.clone(),
        state.web_server.clone(),
        p,
        shutdown,
    )?;

    let local_ip = get_local_ip();
    let url = format!("http://{}:{}", local_ip, p);

    Ok(WebServerStatusDto {
        is_running: true,
        port: p,
        allow_remote_shutdown: shutdown,
        local_ip,
        url,
    })
}

#[tauri::command]
pub fn stop_web_server_cmd(state: State<'_, AppState>) -> Result<(), String> {
    stop_web_server(state.web_server.clone());
    Ok(())
}

#[tauri::command]
pub fn get_web_server_status_cmd(state: State<'_, AppState>) -> Result<WebServerStatusDto, String> {
    let is_running = state.web_server.is_running.load(Ordering::SeqCst);
    let port = state.web_server.port.load(Ordering::SeqCst);
    let allow_remote_shutdown = state.web_server.allow_remote_shutdown.load(Ordering::SeqCst);
    let local_ip = get_local_ip();
    let url = format!("http://{}:{}", local_ip, port);

    Ok(WebServerStatusDto {
        is_running,
        port,
        allow_remote_shutdown,
        local_ip,
        url,
    })
}

#[tauri::command]
pub fn get_local_ip_cmd() -> String {
    get_local_ip()
}

#[tauri::command]
pub fn sync_web_server_state_cmd(
    state: State<'_, AppState>,
    payload: SyncWebStatePayload,
) -> Result<(), String> {
    if let Some(allow_shutdown) = payload.allow_remote_shutdown {
        state
            .web_server
            .allow_remote_shutdown
            .store(allow_shutdown, Ordering::SeqCst);
    }

    let mut snap = state.web_server.snapshot.lock();
    if let Some(pl) = payload.playlist {
        snap.playlist = pl;
    }
    if let Some(title) = payload.playlist_title {
        snap.playlist_title = title;
    }
    if let Some(sort) = payload.sort_mode {
        snap.sort_mode = sort;
    }
    if let Some(repeat) = payload.repeat_mode {
        snap.repeat_mode = repeat;
    }
    if let Some(color) = payload.accent_color {
        snap.accent_color = color;
    }
    if let Some(idx) = payload.current_index {
        snap.current_index = idx;
    }

    Ok(())
}

#[tauri::command]
pub fn open_external_url_cmd(app: tauri::AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_shell::ShellExt;

    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Unsupported URL scheme".to_string());
    }

    app.shell()
        .open(trimmed, None)
        .map_err(|e| format!("Failed to open URL in browser: {}", e))
}
