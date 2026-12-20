//! library.rs — Tauri IPC Commands for Library Scanning, Queries & Playlists

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;
use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use crate::commands::playback::AppState;
use crate::db::{queries, TrackRecord};
use crate::scanner::scan_library_folder;

static ARTISTS_CACHE: OnceLock<Mutex<Option<Vec<LibraryArtistDto>>>> = OnceLock::new();
static SCAN_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static CURRENT_SCAN_PROGRESS: OnceLock<Mutex<Option<ScanProgressPayloadDto>>> = OnceLock::new();

fn set_current_scan_progress(progress: Option<ScanProgressPayloadDto>) {
    let lock = CURRENT_SCAN_PROGRESS.get_or_init(|| Mutex::new(None));
    *lock.lock() = progress;
}

struct ScanActiveGuard;
impl Drop for ScanActiveGuard {
    fn drop(&mut self) {
        SCAN_IN_PROGRESS.store(false, Ordering::SeqCst);
        set_current_scan_progress(None);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanProgressPayloadDto {
    pub phase: String,
    pub scanned: usize,
    pub total: usize,
    pub current_file: String,
    pub is_startup: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanStatusDto {
    pub is_scanning: bool,
    pub progress: Option<ScanProgressPayloadDto>,
}

#[tauri::command]
pub fn get_scan_status_cmd() -> ScanStatusDto {
    let is_scanning = SCAN_IN_PROGRESS.load(Ordering::SeqCst);
    let progress = if is_scanning {
        CURRENT_SCAN_PROGRESS
            .get()
            .and_then(|m| m.lock().clone())
    } else {
        None
    };
    ScanStatusDto {
        is_scanning,
        progress,
    }
}

pub fn invalidate_artists_cache() {
    if let Some(m) = ARTISTS_CACHE.get() {
        *m.lock() = None;
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FrontendTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    #[serde(rename = "formattedDuration")]
    pub formatted_duration: String,
    #[serde(rename = "coverUrl")]
    pub cover_url: String,
    #[serde(rename = "isLossless")]
    pub is_lossless: bool,
    pub genres: Vec<String>,
    #[serde(rename = "isFavorite")]
    pub is_favorite: bool,
    #[serde(rename = "filePath")]
    pub file_path: String,
    pub year: Option<i32>,
    #[serde(rename = "trackNumber")]
    pub track_number: Option<i32>,
    pub comment: Option<String>,
    #[serde(rename = "dateAdded")]
    pub date_added: i64,
    pub bitrate: Option<i32>,
}

impl From<TrackRecord> for FrontendTrack {
    fn from(r: TrackRecord) -> Self {
        let mins = (r.duration / 60.0).floor() as u64;
        let secs = (r.duration % 60.0).floor() as u64;
        let formatted_duration = format!("{}:{:02}", mins, secs);

        let genres: Vec<String> = crate::tags::parse_and_normalize_genres(&r.genre);

        Self {
            id: r.filepath.clone(),
            title: r.title,
            artist: r.artist,
            album: r.album,
            duration: r.duration,
            formatted_duration,
            cover_url: "".to_string(), // populated on frontend or from local cache
            is_lossless: r.is_lossless,
            genres,
            is_favorite: r.is_favorite,
            file_path: r.filepath,
            year: r.year,
            track_number: r.track_number,
            comment: r.comment,
            date_added: r.date_added,
            bitrate: r.bitrate,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanResultDto {
    pub total_found: usize,
    pub updated: usize,
    #[serde(default)]
    pub removed: usize,
    pub elapsed_ms: u128,
    #[serde(default)]
    pub silent_if_unchanged: bool,
}

#[tauri::command]
pub async fn pick_folder_cmd() -> Result<Option<String>, String> {
    let folder = tauri::async_runtime::spawn_blocking(|| {
        rfd::FileDialog::new()
            .set_title("Выберите папку с музыкой")
            .pick_folder()
    })
    .await
    .map_err(|e| e.to_string())?;

    Ok(folder.map(|p| p.to_string_lossy().to_string()))
}

#[tauri::command]
pub fn start_background_scan_cmd(
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    folder_path: String,
    clear_existing: Option<bool>,
    silent_if_unchanged: Option<bool>,
) -> Result<(), String> {
    use tauri::Emitter;

    if !Path::new(&folder_path).is_dir() {
        return Err(format!("Выбранная папка не существует: {}", folder_path));
    }

    let silent = silent_if_unchanged.unwrap_or(false) && !clear_existing.unwrap_or(false);
    if SCAN_IN_PROGRESS
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        if silent {
            return Ok(());
        }
        return Err("Сканирование библиотеки уже выполняется".into());
    }

    let pool = state.db.clone();
    let cancel_flag = state.scan_cancel_flag.clone();
    cancel_flag.store(false, Ordering::Relaxed);

    if let Ok(mut conn) = pool.get() {
        if clear_existing.unwrap_or(false) {
            if let Err(e) = queries::reset_database(&mut conn) {
                SCAN_IN_PROGRESS.store(false, Ordering::SeqCst);
                return Err(e.to_string());
            }
            invalidate_artists_cache();
            crate::commands::tags::clear_covers_cache_dir();
            let _ = app_handle.emit("library-reset", ());
        }
        // Save library_folder to settings table right away
        let _ = queries::save_setting(&conn, "library_folder", &folder_path);
    }

    let p_str = folder_path.clone();
    let app = app_handle.clone();

    let spawn_res = std::thread::Builder::new()
        .name("bg-library-scanner".into())
        .spawn(move || {
            let _guard = ScanActiveGuard;
            let path = Path::new(&p_str);
            let cancel_for_scan = cancel_flag.clone();

            let summary_res = crate::scanner::scan_library_folder_streaming(
                path,
                &pool,
                cancel_for_scan,
                |progress| {
                    let payload = ScanProgressPayloadDto {
                        phase: progress.phase,
                        scanned: progress.scanned,
                        total: progress.total,
                        current_file: progress.current_file,
                        is_startup: silent,
                    };
                    if payload.phase == "finished" {
                        set_current_scan_progress(None);
                    } else {
                        set_current_scan_progress(Some(payload.clone()));
                    }
                    let _ = app.emit("scan-progress", payload);
                },
            );

            match summary_res {
                Ok(summary) => {
                    let has_changes = summary.updated > 0 || summary.removed > 0;
                    if !silent || has_changes {
                        invalidate_artists_cache();
                        let _ = app.emit(
                            "scan-completed",
                            ScanResultDto {
                                total_found: summary.total_found,
                                updated: summary.updated,
                                removed: summary.removed,
                                elapsed_ms: summary.elapsed_ms,
                                silent_if_unchanged: silent,
                            },
                        );
                        if !(silent && summary.updated == 0 && summary.removed == 0) {
                            let _ = app.emit("library-updated", ());
                        }
                    }
                }
                Err(err) => {
                    let _ = app.emit("scan-error", err.to_string());
                }
            }
        });

    if let Err(e) = spawn_res {
        SCAN_IN_PROGRESS.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }

    Ok(())
}

#[tauri::command]
pub fn cancel_scan_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.scan_cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryFolderDto {
    pub path: String,
    pub name: String,
    pub track_count: usize,
    pub parent_path: String,
}

#[tauri::command]
pub fn get_library_folders_cmd(
    state: State<'_, AppState>,
) -> Result<Vec<LibraryFolderDto>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let root = queries::get_setting(&conn, "library_folder")
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    if root.is_empty() {
        return Ok(vec![]);
    }

    let folders = queries::get_all_library_folders(&conn, &root).map_err(|e| e.to_string())?;

    let dtos: Vec<LibraryFolderDto> = folders
        .into_iter()
        .map(|(p, count)| {
            let path_obj = Path::new(&p);
            let name = path_obj
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.clone());
            let parent_path = path_obj
                .parent()
                .map(|pr| pr.to_string_lossy().to_string())
                .unwrap_or_default();
            LibraryFolderDto {
                path: p,
                name,
                track_count: count,
                parent_path,
            }
        })
        .collect();

    Ok(dtos)
}

#[tauri::command]
pub fn get_folder_tracks_cmd(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<Vec<FrontendTrack>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let records = queries::get_folder_tracks(&conn, &folder_path).map_err(|e| e.to_string())?;
    Ok(records.into_iter().map(FrontendTrack::from).collect())
}

#[tauri::command]
pub fn get_library_folder_cmd(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::get_setting(&conn, "library_folder").map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_setting_cmd(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::save_setting(&conn, &key, &value).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_setting_cmd(state: State<'_, AppState>, key: String) -> Result<Option<String>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::get_setting(&conn, &key).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_all_settings_cmd(state: State<'_, AppState>) -> Result<std::collections::HashMap<String, String>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::get_all_settings(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_library_stats_cmd(state: State<'_, AppState>) -> Result<queries::LibraryStatsDto, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::get_library_stats(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reset_database_cmd(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let mut conn = state.db.get().map_err(|e| e.to_string())?;
    queries::reset_database(&mut conn).map_err(|e| e.to_string())?;
    invalidate_artists_cache();
    crate::commands::tags::clear_covers_cache_dir();
    let _ = app.emit("library-reset", ());
    Ok(())
}

#[tauri::command]
pub async fn cleanup_missing_tracks_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let paths = {
            let conn = db.get().map_err(|e| e.to_string())?;
            queries::get_all_track_filepaths(&conn).map_err(|e| e.to_string())?
        };

        let total = paths.len();
        let _ = app.emit(
            "cleanup-progress",
            serde_json::json!({ "checked": 0usize, "total": total }),
        );

        let checked = AtomicUsize::new(0);
        let missing: Vec<String> = paths
            .into_par_iter()
            .filter(|p| {
                let exists = Path::new(p).exists();
                let done = checked.fetch_add(1, Ordering::Relaxed) + 1;
                if done % 250 == 0 || done == total {
                    let _ = app.emit(
                        "cleanup-progress",
                        serde_json::json!({ "checked": done, "total": total }),
                    );
                }
                !exists
            })
            .collect();

        if missing.is_empty() {
            return Ok(0);
        }

        let mut conn = db.get().map_err(|e| e.to_string())?;
        let removed = queries::delete_tracks_by_filepaths(&mut conn, &missing)
            .map_err(|e| e.to_string())?;
        if removed > 0 {
            invalidate_artists_cache();
            let _ = app.emit("library-changed", ());
        }
        Ok(removed)
    })
    .await
    .map_err(|e| format!("Cleanup task error: {}", e))?
}

#[tauri::command]
pub fn scan_folder_cmd(state: State<'_, AppState>, folder_path: String) -> Result<ScanResultDto, String> {
    let summary = scan_library_folder(Path::new(&folder_path), &state.db)
        .map_err(|e| e.to_string())?;
    invalidate_artists_cache();

    Ok(ScanResultDto {
        total_found: summary.total_found,
        updated: summary.updated,
        removed: summary.removed,
        elapsed_ms: summary.elapsed_ms,
        silent_if_unchanged: false,
    })
}

fn resolve_playlist_tracks(
    conn: &rusqlite::Connection,
    kind: &str,
    limit: Option<usize>,
) -> Result<Vec<TrackRecord>, String> {
    match kind {
        "all" => queries::get_all_tracks(conn),
        "favorites" => queries::get_favorite_tracks(conn),
        "top" => queries::get_top_tracks(conn, limit.unwrap_or(100)),
        "similar" => {
            let final_limit = limit.unwrap_or_else(|| {
                queries::get_setting(conn, "max_similar_tracks")
                    .ok()
                    .flatten()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(100)
            });
            let final_precision = queries::get_setting(conn, "similarity_precision")
                .ok()
                .flatten()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(20);
            let final_lang = queries::get_setting(conn, "language_filter")
                .ok()
                .flatten()
                .unwrap_or_else(|| "off".to_string());

            let seed_path = queries::get_setting(conn, "similar_seed_filepath")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    queries::get_session_state(conn)
                        .ok()
                        .flatten()
                        .and_then(|s| s.active_track_filepath)
                });

            if let Some(fp) = seed_path {
                if let Some(target) = queries::get_track_by_filepath(conn, &fp).map_err(|e| e.to_string())? {
                    let all_tracks = queries::get_all_tracks(conn).map_err(|e| e.to_string())?;
                    Ok(crate::analysis::find_similar_tracks(
                        &target,
                        &all_tracks,
                        final_limit,
                        final_precision,
                        &final_lang,
                    ))
                } else {
                    queries::get_recently_added_tracks(conn, final_limit)
                }
            } else {
                queries::get_recently_added_tracks(conn, final_limit)
            }
        }
        k if k.starts_with("custom:") => {
            let id = k.trim_start_matches("custom:");
            queries::get_custom_playlist_tracks(conn, id)
        }
        k if k.starts_with("artist:") => {
            let artist = k.trim_start_matches("artist:");
            queries::get_tracks_by_artist(conn, artist)
        }
        k if k.starts_with("genre:") => {
            let genre = k.trim_start_matches("genre:");
            queries::get_tracks_by_genre(conn, genre)
        }
        _ => queries::get_recently_added_tracks(conn, limit.unwrap_or(200)),
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_playlist_tracks(
    state: State<'_, AppState>,
    kind: String,
    limit: Option<usize>,
) -> Result<Vec<FrontendTrack>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let records = resolve_playlist_tracks(&conn, &kind, limit)?;
    Ok(records.into_iter().map(FrontendTrack::from).collect())
}

#[tauri::command]
pub fn get_track_by_filepath_cmd(
    state: State<'_, AppState>,
    filepath: String,
) -> Result<Option<FrontendTrack>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let rec = queries::get_track_by_filepath(&conn, &filepath).map_err(|e| e.to_string())?;
    Ok(rec.map(FrontendTrack::from))
}

#[tauri::command]
pub fn create_custom_playlist_cmd(
    state: State<'_, AppState>,
    name: String,
) -> Result<queries::PlaylistHeader, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::create_custom_playlist(&conn, &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_custom_playlist_cmd(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::delete_custom_playlist(&conn, &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn rename_custom_playlist_cmd(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::rename_custom_playlist(&conn, &id, &name).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_custom_playlists_cmd(
    state: State<'_, AppState>,
) -> Result<Vec<queries::PlaylistHeader>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::get_custom_playlists(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_track_to_custom_playlist_cmd(
    state: State<'_, AppState>,
    playlist_id: String,
    filepath: String,
) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::add_track_to_custom_playlist(&conn, &playlist_id, &filepath).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_track_from_custom_playlist_cmd(
    state: State<'_, AppState>,
    playlist_id: String,
    filepath: String,
) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::remove_track_from_custom_playlist(&conn, &playlist_id, &filepath).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_session_state_cmd(
    state: State<'_, AppState>,
    session: queries::SessionStateDto,
) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::save_session_state(&conn, &session).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_session_state_cmd(
    state: State<'_, AppState>,
) -> Result<Option<queries::SessionStateDto>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::get_session_state(&conn).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_track_favorite_cmd(state: State<'_, AppState>, filepath: String) -> Result<bool, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::toggle_track_favorite(&conn, &filepath).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn search_library_cmd(state: State<'_, AppState>, query: String) -> Result<Vec<FrontendTrack>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let records = queries::search_tracks(&conn, &query).map_err(|e| e.to_string())?;
    Ok(records.into_iter().map(FrontendTrack::from).collect())
}

#[tauri::command]
pub fn show_in_folder(filepath: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let clean_path = filepath.replace('/', "\\");
        let path = std::path::Path::new(&clean_path);
        if path.exists() {
            std::process::Command::new("explorer")
                .raw_arg(format!(r#"/select,"{}""#, clean_path))
                .spawn()
                .map_err(|e| e.to_string())?;
        } else if let Some(parent) = path.parent() {
            if parent.exists() {
                std::process::Command::new("explorer")
                    .raw_arg(format!(r#""{}""#, parent.to_string_lossy()))
                    .spawn()
                    .map_err(|e| e.to_string())?;
            } else {
                return Err(format!("File does not exist: {}", clean_path));
            }
        } else {
            return Err(format!("File does not exist: {}", clean_path));
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err("Unsupported OS".to_string())
    }
}

#[tauri::command]
pub fn delete_file_to_trash(state: State<'_, AppState>, filepath: String) -> Result<(), String> {
    let p = std::path::Path::new(&filepath);
    if p.exists() {
        trash::delete(p).map_err(|e| e.to_string())?;
    }
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let artist_name: Option<String> = conn
        .query_row(
            "SELECT artist FROM tracks WHERE filepath = ?1",
            rusqlite::params![filepath],
            |r| r.get(0),
        )
        .ok();
    conn.execute("DELETE FROM tracks WHERE filepath = ?1", rusqlite::params![filepath])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM playlist_tracks WHERE track_filepath = ?1", rusqlite::params![filepath])
        .ok();
    if let Some(ref art) = artist_name {
        crate::commands::tags::invalidate_artist_collage_cache(art);
    }
    invalidate_artists_cache();
    Ok(())
}

pub(crate) fn move_track_in_library(
    conn: &mut rusqlite::Connection,
    player: Option<&crate::audio::AudioPlayer>,
    old_filepath: &str,
    dest_folder: &str,
    create_dest_dir: bool,
    auto_rename: bool,
) -> Result<String, String> {
    let src = Path::new(old_filepath);
    if !src.exists() {
        return Err("Исходный файл не существует".to_string());
    }

    let file_name = src
        .file_name()
        .ok_or_else(|| "Не удалось определить имя файла".to_string())?;

    let dest_dir = Path::new(dest_folder);
    if create_dest_dir {
        if !dest_dir.exists() {
            std::fs::create_dir_all(dest_dir)
                .map_err(|e| format!("Не удалось создать целевую папку: {}", e))?;
        }
    }
    if !dest_dir.is_dir() {
        return Err("Целевая папка не существует".to_string());
    }

    // Check restriction: destination must be inside main music library folder
    let library_root = queries::get_setting(conn, "library_folder")
        .map_err(|e| e.to_string())?
        .unwrap_or_default();

    if !library_root.is_empty() {
        let allowed = match (
            std::fs::canonicalize(&library_root),
            std::fs::canonicalize(dest_dir),
        ) {
            (Ok(canon_root), Ok(canon_dest)) => canon_dest.starts_with(&canon_root),
            _ => false,
        };
        if !allowed {
            return Err("Перемещение запрещено: целевая папка находится вне основной библиотеки музыки".to_string());
        }
    }

    // Check whether destination folder is identical to source folder
    if let Some(src_parent) = src.parent() {
        let norm_parent = src_parent.to_string_lossy().replace('/', "\\").trim_end_matches(['/', '\\']).to_lowercase();
        let norm_dest = dest_folder.replace('/', "\\").trim_end_matches(['/', '\\']).to_lowercase();
        if norm_parent == norm_dest {
            return Err("Файл уже находится в указанной папке".to_string());
        }
    }

    let mut new_path = dest_dir.join(file_name);
    if new_path.exists() {
        if !auto_rename {
            return Err(format!(
                "Файл «{}» уже существует в целевой папке",
                file_name.to_string_lossy()
            ));
        }
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("track");
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
        let mut counter = 1usize;
        loop {
            let candidate_name = if ext.is_empty() {
                format!("{}_{}", stem, counter)
            } else {
                format!("{}_{}.{}", stem, counter, ext)
            };
            let candidate = dest_dir.join(candidate_name);
            if !candidate.exists() {
                new_path = candidate;
                break;
            }
            counter += 1;
        }
    }

    // Move file physically on disk (rename or fallback to copy + delete)
    let mut moved_via_copy = false;
    if std::fs::rename(src, &new_path).is_err() {
        std::fs::copy(src, &new_path).map_err(|e| format!("Не удалось скопировать файл: {}", e))?;
        if let Err(e) = std::fs::remove_file(src) {
            let _ = std::fs::remove_file(&new_path);
            return Err(format!("Не удалось удалить исходный файл после копирования: {}", e));
        }
        moved_via_copy = true;
    }

    let new_filepath = new_path.to_string_lossy().to_string();

    // Update database records inside an atomic transaction with all other metadata preserved
    let artist_name: Option<String> = conn
        .query_row(
            "SELECT artist FROM tracks WHERE filepath = ?1",
            rusqlite::params![old_filepath],
            |r| r.get(0),
        )
        .ok();

    let db_res: Result<(), String> = (|| {
        conn.execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(|e| e.to_string())?;
        let tx_res: Result<(), String> = (|| {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "UPDATE tracks SET filepath = ?1 WHERE filepath = ?2",
                rusqlite::params![new_filepath, old_filepath],
            )
            .map_err(|e| format!("Ошибка обновления пути в tracks: {}", e))?;
            tx.execute(
                "UPDATE playlist_tracks SET track_filepath = ?1 WHERE track_filepath = ?2",
                rusqlite::params![new_filepath, old_filepath],
            )
            .map_err(|e| format!("Ошибка обновления пути в playlist_tracks: {}", e))?;
            tx.commit().map_err(|e| e.to_string())
        })();
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        tx_res
    })();

    if let Err(err) = db_res {
        if moved_via_copy {
            if std::fs::copy(&new_path, src).is_ok() {
                let _ = std::fs::remove_file(&new_path);
            }
        } else {
            let _ = std::fs::rename(&new_path, src);
        }
        return Err(err);
    }

    if let Some(pl) = player {
        pl.update_active_filepath(old_filepath, &new_filepath);
    }
    if let Some(ref art) = artist_name {
        crate::commands::tags::invalidate_artist_collage_cache(art);
    }
    invalidate_artists_cache();

    // If session_state contains old_filepath, update it via JSON traversal (handles Windows backslash escaping)
    if let Ok(Some(sess)) = queries::get_setting(conn, "session_state") {
        if let Ok(mut json_val) = serde_json::from_str::<serde_json::Value>(&sess) {
            fn replace_json_str(val: &mut serde_json::Value, old_s: &str, new_s: &str) -> bool {
                match val {
                    serde_json::Value::String(s) if s == old_s => {
                        *s = new_s.to_string();
                        true
                    }
                    serde_json::Value::Array(arr) => {
                        let mut changed = false;
                        for item in arr {
                            changed |= replace_json_str(item, old_s, new_s);
                        }
                        changed
                    }
                    serde_json::Value::Object(map) => {
                        let mut changed = false;
                        for (_, v) in map.iter_mut() {
                            changed |= replace_json_str(v, old_s, new_s);
                        }
                        changed
                    }
                    _ => false,
                }
            }
            if replace_json_str(&mut json_val, old_filepath, &new_filepath) {
                if let Ok(updated_sess) = serde_json::to_string(&json_val) {
                    let _ = queries::save_setting(conn, "session_state", &updated_sess);
                }
            }
        }
    }

    Ok(new_filepath)
}

#[tauri::command]
pub fn move_track_to_folder_cmd(
    state: State<'_, AppState>,
    old_filepath: String,
    dest_folder: String,
) -> Result<String, String> {
    let mut conn = state.db.get().map_err(|e| e.to_string())?;
    move_track_in_library(
        &mut conn,
        Some(&state.player),
        &old_filepath,
        &dest_folder,
        false,
        false,
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryTrackDto {
    pub filepath: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub folder: String,
    pub duration: f64,
    pub formatted_duration: String,
    pub bitrate: Option<i32>,
    pub play_count: i64,
    pub is_favorite: bool,
    pub year: Option<i32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryArtistDto {
    pub name: String,
    pub track_count: usize,
    pub sample_filepaths: Vec<String>,
}

#[tauri::command]
pub fn get_library_tracks_cmd(state: State<'_, AppState>) -> Result<Vec<LibraryTrackDto>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT filepath, title, artist, album, genre, duration, bitrate, play_count, is_favorite, year
             FROM tracks ORDER BY LOWER(title) ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            let filepath: String = row.get(0)?;
            let title: String = row.get(1)?;
            let artist: String = row.get(2)?;
            let album: String = row.get(3)?;
            let genre: String = row.get(4)?;
            let duration: f64 = row.get(5)?;
            let bitrate: Option<i32> = row.get(6)?;
            let play_count: i64 = row.get(7)?;
            let is_favorite: bool = row.get(8)?;
            let year: Option<i32> = row.get(9)?;

            let mins = (duration / 60.0).floor() as u64;
            let secs = (duration % 60.0).floor() as u64;
            let formatted_duration = format!("{}:{:02}", mins, secs);

            let folder = std::path::Path::new(&filepath)
                .parent()
                .and_then(|p| p.file_name())
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();

            Ok(LibraryTrackDto {
                filepath,
                title,
                artist,
                album,
                genre,
                folder,
                duration,
                formatted_duration,
                bitrate,
                play_count,
                is_favorite,
                year,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut list = Vec::new();
    for r in rows {
        if let Ok(item) = r {
            list.push(item);
        }
    }
    Ok(list)
}

#[tauri::command]
pub fn get_library_artists_cmd(state: State<'_, AppState>) -> Result<Vec<LibraryArtistDto>, String> {
    let cache = ARTISTS_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock();
        if let Some(ref cached) = *guard {
            return Ok(cached.clone());
        }
    }

    let conn = state.db.get().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT artist, album, filepath FROM tracks")
        .map_err(|e| e.to_string())?;

    // key -> (display_name, track_count, seen_albums, album_distinct_paths, fallback_paths)
    let mut artist_map: HashMap<String, (String, usize, HashSet<String>, Vec<String>, Vec<String>)> =
        HashMap::new();

    let rows = stmt
        .query_map([], |row| {
            let artist_raw: String = row.get(0)?;
            let album_raw: String = row.get(1)?;
            let filepath: String = row.get(2)?;
            Ok((artist_raw, album_raw, filepath))
        })
        .map_err(|e| e.to_string())?;

    for r in rows {
        if let Ok((artist_raw, album_raw, filepath)) = r {
            let trimmed = artist_raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let primary = trimmed.split(&[';', ',', '/'][..]).next().unwrap_or(trimmed).trim();
            if primary.is_empty() {
                continue;
            }
            let key = primary.to_lowercase();
            let entry = artist_map
                .entry(key)
                .or_insert_with(|| (primary.to_string(), 0, HashSet::new(), Vec::new(), Vec::new()));
            entry.1 += 1;

            let album_key = album_raw.trim().to_lowercase();
            if !album_key.is_empty() && album_key != "unknown album" && entry.3.len() < 6 {
                if entry.2.insert(album_key) {
                    entry.3.push(filepath.clone());
                }
            }
            if entry.4.len() < 8 {
                entry.4.push(filepath);
            }
        }
    }

    let mut list: Vec<LibraryArtistDto> = artist_map
        .into_values()
        .filter(|(_, track_count, _, _, _)| *track_count >= 3)
        .map(|(name, track_count, _, album_paths, fallback_paths)| {
            let mut samples = album_paths;
            for fp in fallback_paths {
                if samples.len() >= 8 {
                    break;
                }
                if !samples.contains(&fp) {
                    samples.push(fp);
                }
            }
            LibraryArtistDto {
                name,
                track_count,
                sample_filepaths: samples,
            }
        })
        .collect();

    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    *cache.lock() = Some(list.clone());
    Ok(list)
}

#[tauri::command]
pub fn get_all_genres_cmd(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare("SELECT DISTINCT genre FROM tracks WHERE genre != ''")
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;

    let mut set = std::collections::BTreeSet::new();
    for r in rows {
        if let Ok(g) = r {
            for sub in crate::tags::parse_and_normalize_genres(&g) {
                set.insert(sub);
            }
        }
    }
    Ok(set.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::resolve_playlist_tracks;
    use rusqlite::Connection;

    #[test]
    fn all_playlist_returns_full_library_without_recent_200_cap() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::schema::init_schema(&conn).unwrap();

        let tx = conn.unchecked_transaction().unwrap();
        for i in 0..235 {
            tx.execute(
                "INSERT INTO tracks (filepath, mtime, size, title, artist, album, duration, genre, date_added)
                 VALUES (?1, 100, 1000, ?2, 'Artist', 'Album', 180.0, 'Rock', ?3)",
                rusqlite::params![format!("C:\\Music\\t{i}.flac"), format!("Track {i}"), i as i64],
            )
            .unwrap();
        }
        tx.commit().unwrap();

        let all = resolve_playlist_tracks(&conn, "all", None).unwrap();
        assert_eq!(all.len(), 235);

        let recent = resolve_playlist_tracks(&conn, "recently_added", None).unwrap();
        assert_eq!(recent.len(), 200);
    }
}
