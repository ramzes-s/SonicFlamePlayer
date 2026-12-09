//! plugins.rs — Tauri IPC Commands for Plugins Subsystem & Integrated Music Downloaders

use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, State};
use serde::{Deserialize, Serialize};
use crate::commands::playback::AppState;
use crate::plugins::{
    get_loaded_plugin, get_plugins_dir, install_plugin_from_file, is_plugin_active,
    remove_plugin, scan_plugins, set_plugin_enabled, update_plugin_from_file, wasm_host,
    DiscoveredPlugin,
};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DeezerTrackDto {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: i64,
    pub cover_url: String,
    pub preview_url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct YmTrackDto {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: i64,
    pub cover_url: String,
    pub genre: String,
    pub year: i32,
}

#[derive(Deserialize)]
struct YmSearchResponse {
    success: bool,
    #[serde(default)]
    tracks: Vec<YmTrackDto>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct DownloadResponse {
    success: bool,
    #[serde(default)]
    file_path: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Serialize)]
pub struct PluginUiBundleDto {
    pub name: String,
    pub display_name: String,
    pub version: String,
    pub author: String,
    pub window_width: u32,
    pub window_height: u32,
    pub permissions: Vec<String>,
    pub mount_slot: Option<String>,
    pub ui_html: String,
}

#[tauri::command]
pub fn get_plugins_cmd(state: State<'_, AppState>) -> Result<Vec<DiscoveredPlugin>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    Ok(scan_plugins(&conn))
}

#[tauri::command]
pub fn install_plugin_cmd(state: State<'_, AppState>) -> Result<Option<DiscoveredPlugin>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("SonicFlame Plugin (*.sfp)", &["sfp"])
        .set_title("Выберите файл плагина (.sfp)")
        .pick_file();

    let Some(path) = file else {
        return Ok(None);
    };

    let conn = state.db.get().map_err(|e| e.to_string())?;
    install_plugin_from_file(&conn, &path).map(Some)
}

#[tauri::command]
pub fn update_plugin_cmd(
    state: State<'_, AppState>,
    name: String,
) -> Result<Option<DiscoveredPlugin>, String> {
    let file = rfd::FileDialog::new()
        .add_filter("SonicFlame Plugin (*.sfp)", &["sfp"])
        .set_file_name(format!("{}.sfp", name))
        .set_title(format!("Выберите файл обновления для «{}» (.sfp)", name))
        .pick_file();

    let Some(path) = file else {
        return Ok(None);
    };

    let conn = state.db.get().map_err(|e| e.to_string())?;
    update_plugin_from_file(&conn, &name, &path).map(Some)
}

#[tauri::command]
pub fn remove_plugin_cmd(app: AppHandle, state: State<'_, AppState>, name: String) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(&format!("plugin-host-{}", name)) {
        let _ = w.close();
    }
    let conn = state.db.get().map_err(|e| e.to_string())?;
    remove_plugin(&conn, &name)
}

#[tauri::command]
pub fn get_plugin_ui_bundle_cmd(
    state: State<'_, AppState>,
    name: String,
) -> Result<PluginUiBundleDto, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    if !is_plugin_active(&conn, &name) {
        return Err(format!("Плагин «{}» не установлен или отключен", name));
    }
    let runtime = get_loaded_plugin(&name)
        .ok_or_else(|| format!("Плагин «{}» не найден в памяти", name))?;
    let ui_html = runtime
        .ui_html
        .ok_or_else(|| format!("Плагин «{}» не содержит интерфейса", name))?;

    Ok(PluginUiBundleDto {
        name: runtime.manifest.name.clone(),
        display_name: if runtime.manifest.display_name.is_empty() {
            runtime.manifest.name
        } else {
            runtime.manifest.display_name
        },
        version: runtime.manifest.version,
        author: runtime.manifest.author,
        window_width: runtime.manifest.window_width,
        window_height: runtime.manifest.window_height,
        permissions: runtime.manifest.permissions,
        mount_slot: runtime.manifest.mount_slot,
        ui_html,
    })
}

#[tauri::command]
pub async fn call_plugin_action_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_name: String,
    action: String,
    payload: Option<String>,
) -> Result<String, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    if !is_plugin_active(&conn, &plugin_name) {
        return Err(format!("Плагин «{}» не установлен или отключен", plugin_name));
    }
    drop(conn);

    let runtime = get_loaded_plugin(&plugin_name)
        .ok_or_else(|| format!("Плагин «{}» не загружен", plugin_name))?;
    let wasm_bytes = runtime
        .wasm_bytes
        .ok_or_else(|| format!("Плагин «{}» не содержит WASM-модуля", plugin_name))?;

    let db_pool = state.db.clone();
    let payload_str = payload.unwrap_or_else(|| "{}".to_string());

    tauri::async_runtime::spawn_blocking(move || {
        wasm_host::execute_wasm_plugin_call(
            &plugin_name,
            &wasm_bytes,
            &runtime.manifest.permissions,
            runtime.secrets,
            db_pool,
            app,
            &action,
            &payload_str,
        )
    })
    .await
    .map_err(|e| format!("Plugin execution task error: {}", e))?
}

#[tauri::command]
pub fn stop_plugin_preview_cmd() -> Result<(), String> {
    wasm_host::stop_plugin_preview();
    Ok(())
}

#[tauri::command]
pub fn toggle_plugin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    enabled: bool,
) -> Result<(), String> {
    crate::plugins::validate_plugin_id(&name)?;
    if !enabled {
        if let Some(w) = app.get_webview_window(&format!("plugin-host-{}", name)) {
            let _ = w.close();
        }
    }
    let conn = state.db.get().map_err(|e| e.to_string())?;
    set_plugin_enabled(&conn, &name, enabled).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn open_plugins_folder_cmd() -> Result<(), String> {
    let dir = get_plugins_dir();
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Unsupported OS".to_string())
    }
}

/// Helper to get user's library folder or fallback to default Music folder
fn get_target_library_folder(state: &State<'_, AppState>) -> PathBuf {
    if let Ok(conn) = state.db.get() {
        if let Ok(Some(folder)) = crate::db::queries::get_setting(&conn, "library_folder") {
            let p = PathBuf::from(&folder);
            if p.exists() {
                return p;
            }
        }
    }
    dirs::audio_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Search Deezer catalog via public REST API
#[tauri::command]
pub async fn search_deezer_tracks_cmd(query: String) -> Result<Vec<DeezerTrackDto>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let url = format!(
        "https://api.deezer.com/search?q={}&limit=30",
        urlencoding::encode(trimmed)
    );

    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Deezer request error: {}", e))?;

    let root: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Deezer JSON parse error: {}", e))?;

    let items = root.get("data").and_then(|d| d.as_array());
    let mut results = Vec::new();

    if let Some(array) = items {
        for item in array {
            let id = item.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("Без названия")
                .to_string();

            let artist = item
                .get("artist")
                .and_then(|a| a.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("Неизвестный исполнитель")
                .to_string();

            let album = item
                .get("album")
                .and_then(|a| a.get("title"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let duration = item
                .get("duration")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);

            let cover_url = item
                .get("album")
                .and_then(|a| a.get("cover_medium"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let preview_url = item
                .get("preview")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            results.push(DeezerTrackDto {
                id,
                title,
                artist,
                album,
                duration,
                cover_url,
                preview_url,
            });
        }
    }

    Ok(results)
}

/// Download FLAC track using Deezer resolver or audio stream fallback
#[tauri::command]
pub async fn download_flac_track_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: i64,
    title: String,
    artist: String,
    album: String,
    cover_url: Option<String>,
    preview_url: Option<String>,
    dest_folder: Option<String>,
) -> Result<String, String> {
    let dest_folder_path = match dest_folder {
        Some(ref d) if !d.trim().is_empty() => PathBuf::from(d.trim()),
        _ => get_target_library_folder(&state),
    };
    let plugins_dir = get_plugins_dir();
    let bridge_path = plugins_dir.join("downloader_bridge.py");

    let dest_folder_str = dest_folder_path.to_string_lossy().to_string();
    let cover_str = cover_url.clone().unwrap_or_default();

    // 1. Attempt full FLAC resolution via downloader_bridge.py
    let mut cmd = std::process::Command::new("python");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.arg(&bridge_path)
        .arg("download_flac")
        .arg(track_id.to_string())
        .arg(&dest_folder_str)
        .arg(&title)
        .arg(&artist)
        .arg(&album)
        .arg(&cover_str);

    let output = cmd.output().map_err(|e| format!("Failed to spawn python: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);

    if let Ok(resp) = serde_json::from_str::<DownloadResponse>(&stdout) {
        if resp.success && resp.file_path.is_some() {
            let saved_path = resp.file_path.unwrap();
            let _ = crate::scanner::scan_library_folder(Path::new(&dest_folder_str), &state.db);
            let _ = app.emit("library-changed", ());
            return Ok(saved_path);
        }
    }

    // 2. If resolver was challenged (e.g. Turnstile) and preview_url is present, download high quality MP3
    if let Some(ref p_url) = preview_url {
        if !p_url.is_empty() {
            let safe_title = title.replace(|c: char| r#"\/:*?"<>|"#.contains(c), "").trim().to_string();
            let safe_artist = artist.replace(|c: char| r#"\/:*?"<>|"#.contains(c), "").trim().to_string();
            let filename = format!("{} - {}.mp3", safe_artist, safe_title);
            let target_path = dest_folder_path.join(&filename);

            let client = reqwest::Client::new();
            if let Ok(resp) = client.get(p_url).send().await {
                if let Ok(bytes) = resp.bytes().await {
                    let _ = std::fs::write(&target_path, &bytes);
                    let _ = crate::scanner::scan_library_folder(Path::new(&dest_folder_str), &state.db);
                    let _ = app.emit("library-changed", ());
                    return Ok(target_path.to_string_lossy().to_string());
                }
            }
        }
    }

    Err("Не удалось загрузить трек с сервера Deezer".to_string())
}

/// Search Yandex Music catalog via python bridge
#[tauri::command]
pub async fn search_ym_tracks_cmd(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<YmTrackDto>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let token = {
        let mut t = String::new();
        if let Ok(conn) = state.db.get() {
            if let Ok(Some(tok)) = crate::db::queries::get_setting(&conn, "ym_token") {
                t = tok;
            }
        }
        t
    };

    let plugins_dir = get_plugins_dir();
    let bridge_path = plugins_dir.join("downloader_bridge.py");

    let mut cmd = std::process::Command::new("python");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.arg(&bridge_path)
        .arg("search_ym")
        .arg(trimmed)
        .arg(&token);

    let output = cmd.output().map_err(|e| format!("Failed to spawn python: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);

    let parsed: YmSearchResponse = serde_json::from_str(&stdout)
        .map_err(|e| format!("Yandex Music bridge error: {} (raw: {})", e, stdout))?;

    if parsed.success {
        Ok(parsed.tracks)
    } else {
        Err(parsed.error.unwrap_or_else(|| "Ошибка поиска в Yandex Music".to_string()))
    }
}

#[derive(Deserialize)]
struct YmStreamResponse {
    success: bool,
    stream_url: Option<String>,
    error: Option<String>,
}

/// Retrieve direct audio stream URL for preview playback
#[tauri::command]
pub async fn get_ym_preview_url_cmd(
    state: State<'_, AppState>,
    track_id: String,
) -> Result<String, String> {
    let token = {
        let mut t = String::new();
        if let Ok(conn) = state.db.get() {
            if let Ok(Some(tok)) = crate::db::queries::get_setting(&conn, "ym_token") {
                t = tok;
            }
        }
        t
    };

    let plugins_dir = get_plugins_dir();
    let bridge_path = plugins_dir.join("downloader_bridge.py");

    let mut cmd = std::process::Command::new("python");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.arg(&bridge_path)
        .arg("get_ym_stream_url")
        .arg(&track_id)
        .arg(&token);

    let output = cmd.output().map_err(|e| format!("Failed to spawn python: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);

    let parsed: YmStreamResponse = serde_json::from_str(&stdout)
        .map_err(|e| format!("Stream response parsing error: {} (raw: {})", e, stdout))?;

    if parsed.success && parsed.stream_url.is_some() {
        Ok(parsed.stream_url.unwrap())
    } else {
        Err(parsed.error.unwrap_or_else(|| "Аудиопоток недоступен".to_string()))
    }
}

/// Download track from Yandex Music to chosen or default library folder
#[tauri::command]
pub async fn download_ym_track_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: String,
    dest_folder: Option<String>,
) -> Result<String, String> {
    let dest_folder_path = match dest_folder {
        Some(ref d) if !d.trim().is_empty() => PathBuf::from(d.trim()),
        _ => get_target_library_folder(&state),
    };
    let dest_folder_str = dest_folder_path.to_string_lossy().to_string();

    let token = {
        let mut t = String::new();
        if let Ok(conn) = state.db.get() {
            if let Ok(Some(tok)) = crate::db::queries::get_setting(&conn, "ym_token") {
                t = tok;
            }
        }
        t
    };

    let plugins_dir = get_plugins_dir();
    let bridge_path = plugins_dir.join("downloader_bridge.py");

    let mut cmd = std::process::Command::new("python");
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    cmd.arg(&bridge_path)
        .arg("download_ym")
        .arg(&track_id)
        .arg(&dest_folder_str)
        .arg(&token);

    let output = cmd.output().map_err(|e| format!("Failed to spawn python: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout);

    let parsed: DownloadResponse = serde_json::from_str(&stdout)
        .map_err(|e| format!("Download parsing error: {} (raw: {})", e, stdout))?;

    if parsed.success && parsed.file_path.is_some() {
        let saved_path = parsed.file_path.unwrap();
        let _ = crate::scanner::scan_library_folder(Path::new(&dest_folder_str), &state.db);
        let _ = app.emit("library-changed", ());
        Ok(saved_path)
    } else {
        Err(parsed.error.unwrap_or_else(|| "Ошибка скачивания с Yandex Music".to_string()))
    }
}
