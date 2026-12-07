//! playback.rs — Tauri IPC Commands for Playback, Equalizer & DSP

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tauri::State;
use crate::audio::{AudioPlayer, EqPreset, LoudnessNormalizationMode, PlaybackStatus};
use crate::db::DbPool;

pub struct AppState {
    pub player: Arc<AudioPlayer>,
    pub db: DbPool,
    pub scan_cancel_flag: Arc<AtomicBool>,
    pub web_server: Arc<crate::web::WebServerState>,
}

#[tauri::command]
pub fn play_track(
    state: State<'_, AppState>,
    path: String,
    start_ms: Option<u64>,
    expected_duration_ms: Option<u64>,
    is_auto_advance: Option<bool>,
) -> Result<(), String> {
    if crate::commands::window::is_main_window_locked() {
        return Err("Воспроизведение в основном плеере заблокировано, пока открыт плагин скачивания музыки".into());
    }
    crate::windows_integration::enable_sleep_blocking();
    let start_pos_ms = start_ms.unwrap_or(0);
    let track_meta = state
        .db
        .get()
        .ok()
        .and_then(|conn| crate::db::queries::get_track_by_filepath(&conn, &path).ok().flatten());

    let (loudness_gain, loudness_gain_quiet) = match track_meta {
        Some(ref tr) => (
            crate::analysis::compute_loudness_gain(tr.loudness_lufs, tr.peak_amplitude),
            crate::analysis::compute_quiet_only_loudness_gain(tr.loudness_lufs, tr.peak_amplitude),
        ),
        None => (1.0, 1.0),
    };

    let (smtc_title, smtc_artist, smtc_album, smtc_dur_ms) = match track_meta {
        Some(ref tr) => (
            tr.title.clone(),
            tr.artist.clone(),
            tr.album.clone(),
            expected_duration_ms
                .filter(|&ed| ed > 0)
                .unwrap_or_else(|| (tr.duration.max(0.0) * 1000.0).round() as u64),
        ),
        None => {
            let fallback_title = std::path::Path::new(&path)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "SonicFlame Player".to_string());
            (
                fallback_title,
                String::new(),
                String::new(),
                expected_duration_ms.unwrap_or(0),
            )
        }
    };

    state
        .player
        .play_with_gains(
            path.clone(),
            start_pos_ms,
            expected_duration_ms,
            is_auto_advance.unwrap_or(false),
            loudness_gain,
            loudness_gain_quiet,
        )
        .map(|_| {
            crate::windows_integration::smtc_update_track(
                smtc_title,
                smtc_artist,
                smtc_album,
                path,
                smtc_dur_ms,
                start_pos_ms,
                true,
            );
        })
        .map_err(|e| {
            let err_str = e.to_string();
            if err_str.contains("unsupported codec") || err_str.contains("No supported audio track") {
                format!("Формат или кодек аудиофайла не поддерживается: {}", err_str)
            } else if err_str.contains("No such file") || err_str.contains("cannot find the path") || err_str.contains("cannot find the file") {
                format!("Файл не найден на диске: {}", err_str)
            } else {
                format!("Ошибка воспроизведения: {}", err_str)
            }
        })
}

#[tauri::command]
pub fn pause(state: State<'_, AppState>) -> Result<(), String> {
    crate::windows_integration::disable_sleep_blocking();
    let pos_ms = state.player.get_status().position_ms;
    crate::windows_integration::smtc_set_playing(false, Some(pos_ms));
    state.player.pause().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn resume(state: State<'_, AppState>) -> Result<(), String> {
    if crate::commands::window::is_main_window_locked() {
        return Err("Воспроизведение в основном плеере заблокировано, пока открыт плагин скачивания музыки".into());
    }
    crate::windows_integration::enable_sleep_blocking();
    let pos_ms = state.player.get_status().position_ms;
    crate::windows_integration::smtc_set_playing(true, Some(pos_ms));
    state.player.resume().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn stop(state: State<'_, AppState>) -> Result<(), String> {
    crate::windows_integration::disable_sleep_blocking();
    crate::windows_integration::smtc_set_stopped();
    state.player.stop().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn seek(state: State<'_, AppState>, position_ms: u64) -> Result<(), String> {
    crate::windows_integration::smtc_set_position(position_ms);
    state.player.seek(position_ms).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_volume(state: State<'_, AppState>, volume: f32) -> Result<(), String> {
    state.player.set_volume(volume).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_crossfade_duration(state: State<'_, AppState>, duration_sec: f32) -> Result<(), String> {
    state
        .player
        .set_crossfade_duration(duration_sec)
        .map_err(|e| {
            let err_str = e.to_string();
            if err_str.contains("unsupported codec") || err_str.contains("No supported audio track") {
                format!("Формат или кодек аудиофайла не поддерживается: {}", err_str)
            } else if err_str.contains("No such file") || err_str.contains("cannot find the path") || err_str.contains("cannot find the file") {
                format!("Файл не найден на диске: {}", err_str)
            } else {
                format!("Ошибка воспроизведения: {}", err_str)
            }
        })
}

#[tauri::command]
pub fn set_fade_duration_cmd(state: State<'_, AppState>, duration_sec: f32) -> Result<(), String> {
    state
        .player
        .set_fade_duration(duration_sec)
        .map_err(|e| {
            let err_str = e.to_string();
            if err_str.contains("unsupported codec") || err_str.contains("No supported audio track") {
                format!("Формат или кодек аудиофайла не поддерживается: {}", err_str)
            } else if err_str.contains("No such file") || err_str.contains("cannot find the path") || err_str.contains("cannot find the file") {
                format!("Файл не найден на диске: {}", err_str)
            } else {
                format!("Ошибка воспроизведения: {}", err_str)
            }
        })
}

#[tauri::command]
pub fn set_loudness_normalization_mode_cmd(
    state: State<'_, AppState>,
    mode: String,
) -> Result<(), String> {
    let parsed = LoudnessNormalizationMode::from_setting_str(&mode);
    state
        .player
        .set_loudness_normalization_mode(parsed)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_current_playing_track_info_cmd(
    state: State<'_, AppState>,
) -> Result<Option<crate::db::schema::TrackRecord>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let status = state.player.get_status();

    // 1. Active filepath in audio engine (when playing or paused)
    if let Some(ref path) = status.active_filepath {
        if let Ok(Some(rec)) = crate::db::queries::get_track_by_filepath(&conn, path) {
            return Ok(Some(rec));
        }
    }

    // 2. Fallback to runtime snapshot (e.g. when main player was stopped on downloader open)
    let snapshot_track = {
        let snap = state.web_server.snapshot.lock();
        if snap.current_index >= 0 {
            snap.playlist.get(snap.current_index as usize).cloned()
        } else {
            None
        }
    };
    if let Some(st) = snapshot_track {
        if !st.filepath.is_empty() {
            if let Ok(Some(rec)) = crate::db::queries::get_track_by_filepath(&conn, &st.filepath) {
                return Ok(Some(rec));
            }
        }
        return Ok(Some(crate::db::schema::TrackRecord {
            filepath: st.filepath,
            mtime: 0,
            size: 0,
            title: st.title,
            artist: st.artist,
            album: st.album,
            duration: st.duration,
            genre: st.genre,
            is_lossless: false,
            play_count: 0,
            is_favorite: st.is_favorite,
            year: None,
            track_number: None,
            comment: None,
            bitrate: st.bitrate,
            sample_rate: None,
            cover_hash: None,
            tempo: 0.0,
            energy: 0.0,
            mood: 0.0,
            zcr: 0.0,
            spectral_flux: 0.0,
            hpss_ratio: 0.0,
            loudness_lufs: None,
            peak_amplitude: None,
            date_added: 0,
        }));
    }

    // 3. Fallback to persisted session_state
    if let Ok(Some(sess_raw)) = crate::db::queries::get_setting(&conn, "session_state") {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&sess_raw) {
            if let Some(fp) = val.get("active_track_filepath").and_then(|v| v.as_str()) {
                if !fp.is_empty() {
                    if let Ok(Some(rec)) = crate::db::queries::get_track_by_filepath(&conn, fp) {
                        return Ok(Some(rec));
                    }
                }
            }
        }
    }

    Ok(None)
}

#[tauri::command]
pub fn set_equalizer_gains(state: State<'_, AppState>, gains: Vec<f32>) -> Result<(), String> {
    if gains.len() != 10 {
        return Err("Equalizer requires exactly 10 band gains".to_string());
    }
    let mut arr = [0.0f32; 10];
    arr.copy_from_slice(&gains);
    state
        .player
        .set_equalizer_gains(arr)
        .map_err(|e| {
            let err_str = e.to_string();
            if err_str.contains("unsupported codec") || err_str.contains("No supported audio track") {
                format!("Формат или кодек аудиофайла не поддерживается: {}", err_str)
            } else if err_str.contains("No such file") || err_str.contains("cannot find the path") || err_str.contains("cannot find the file") {
                format!("Файл не найден на диске: {}", err_str)
            } else {
                format!("Ошибка воспроизведения: {}", err_str)
            }
        })
}

#[tauri::command]
pub fn set_equalizer_enabled(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    state
        .player
        .set_equalizer_enabled(enabled)
        .map_err(|e| {
            let err_str = e.to_string();
            if err_str.contains("unsupported codec") || err_str.contains("No supported audio track") {
                format!("Формат или кодек аудиофайла не поддерживается: {}", err_str)
            } else if err_str.contains("No such file") || err_str.contains("cannot find the path") || err_str.contains("cannot find the file") {
                format!("Файл не найден на диске: {}", err_str)
            } else {
                format!("Ошибка воспроизведения: {}", err_str)
            }
        })
}

#[tauri::command]
pub fn apply_eq_preset(state: State<'_, AppState>, preset: String) -> Result<Vec<f32>, String> {
    let p = match preset.to_lowercase().as_str() {
        "rock" => EqPreset::Rock,
        "metal" => EqPreset::Metal,
        "pop" => EqPreset::Pop,
        "jazz" => EqPreset::Jazz,
        "classical" => EqPreset::Classical,
        "electronic" => EqPreset::Electronic,
        "acoustic" => EqPreset::Acoustic,
        "bassboost" | "bass_boost" => EqPreset::BassBoost,
        "vocal" => EqPreset::Vocal,
        _ => EqPreset::Flat,
    };
    let gains = p.gains();
    state
        .player
        .set_equalizer_gains(gains)
        .map_err(|e| {
            let err_str = e.to_string();
            if err_str.contains("unsupported codec") || err_str.contains("No supported audio track") {
                format!("Формат или кодек аудиофайла не поддерживается: {}", err_str)
            } else if err_str.contains("No such file") || err_str.contains("cannot find the path") || err_str.contains("cannot find the file") {
                format!("Файл не найден на диске: {}", err_str)
            } else {
                format!("Ошибка воспроизведения: {}", err_str)
            }
        })?;
    Ok(gains.to_vec())
}

#[tauri::command]
pub fn get_playback_status(state: State<'_, AppState>) -> PlaybackStatus {
    state.player.get_status()
}

#[tauri::command]
pub fn acknowledge_track_ended_cmd(
    state: State<'_, AppState>,
    seq: u64,
    filepath: Option<String>,
) -> Result<(), String> {
    if state.player.acknowledge_track_ended(seq) {
        if let Some(ref path) = filepath {
            if let Ok(conn) = state.db.get() {
                let _ = crate::db::queries::increment_track_play_count(&conn, path);
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn increment_track_play_count_cmd(
    state: State<'_, AppState>,
    filepath: String,
) -> Result<(), String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    crate::db::queries::increment_track_play_count(&conn, &filepath).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_audio_devices_cmd() -> Vec<crate::audio::AudioOutputDeviceInfo> {
    crate::audio::player::enumerate_output_devices()
}

#[tauri::command]
pub fn set_audio_output_device_cmd(
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> Result<(), String> {
    let normalized = crate::audio::player::normalize_device_id(device_id);
    if let Ok(conn) = state.db.get() {
        let stored = normalized.as_deref().unwrap_or("");
        crate::db::queries::save_setting(&conn, "audio_output_device", stored)
            .map_err(|e| e.to_string())?;
    }
    state.player.set_output_device(normalized.clone());
    crate::plugins::wasm_host::sync_preview_output_device(normalized);
    Ok(())
}

#[tauri::command]
pub fn set_visualizer_active_cmd(state: State<'_, AppState>, active: bool) -> Result<(), String> {
    state.player.set_visualizer_active(active);
    Ok(())
}
