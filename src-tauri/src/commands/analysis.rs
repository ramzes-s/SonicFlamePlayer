//! analysis.rs — Tauri IPC Commands for Acoustic Analysis & Similar Tracks Recommendations

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use rayon::prelude::*;
use serde::Serialize;
use tauri::State;

use crate::analysis::{analyze_audio_file, find_similar_tracks, AudioFeatures};
use crate::commands::library::FrontendTrack;
use crate::commands::playback::AppState;
use crate::db::{queries, DbPool};

const ANALYSIS_WINDOW_SECS: f64 = 60.0;

static BACKGROUND_WORKER_STARTED: AtomicBool = AtomicBool::new(false);
static IS_ANALYZING_BUSY: AtomicBool = AtomicBool::new(false);

fn analyze_and_persist(db: &DbPool, path: &str) {
    match analyze_audio_file(path, ANALYSIS_WINDOW_SECS) {
        Ok(features) => {
            if let Ok(conn) = db.get() {
                let _ = queries::update_track_analysis(&conn, path, &features);
            }
        }
        Err(_) => {
            // Mark unreadable/corrupt audio files with negative sentinel so worker advances
            // without counting them as analyzed or stalling future tracks.
            if let Ok(conn) = db.get() {
                let sentinel = AudioFeatures {
                    tempo: -1.0,
                    energy: -1.0,
                    mood: 0.0,
                    zcr: 0.0,
                    spectral_flux: 0.0,
                    hpss_ratio: 0.0,
                    loudness_lufs: Some(-100.0),
                    peak_amplitude: Some(0.0),
                };
                let _ = queries::update_track_analysis(&conn, path, &sentinel);
            }
        }
    }
}

pub fn spawn_continuous_analysis_worker(db: DbPool) {
    if BACKGROUND_WORKER_STARTED.swap(true, Ordering::SeqCst) {
        return; // already running
    }

    thread::spawn(move || {
        // Use a small 2-thread pool so background indexing is fast without starving audio/UI
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().ok();

        loop {
            let paths = if let Ok(conn) = db.get() {
                queries::get_unanalyzed_track_paths(&conn, 16).unwrap_or_default()
            } else {
                vec![]
            };

            if paths.is_empty() {
                IS_ANALYZING_BUSY.store(false, Ordering::Relaxed);
                thread::sleep(Duration::from_secs(3));
                continue;
            }

            IS_ANALYZING_BUSY.store(true, Ordering::Relaxed);
            if let Some(ref p) = pool {
                p.install(|| {
                    paths.into_par_iter().for_each(|path| {
                        analyze_and_persist(&db, &path);
                    });
                });
            } else {
                for path in paths {
                    analyze_and_persist(&db, &path);
                }
            }

            thread::sleep(Duration::from_millis(15));
        }
    });
}

#[derive(Serialize)]
pub struct AnalysisStatusDto {
    pub analyzed_count: usize,
    pub total_count: usize,
    pub is_busy: bool,
    pub percent: f64,
}

#[tauri::command]
pub fn get_analysis_status_cmd(
    state: State<'_, AppState>,
) -> Result<AnalysisStatusDto, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let stats = queries::get_library_stats(&conn).map_err(|e| e.to_string())?;
    let is_busy = IS_ANALYZING_BUSY.load(Ordering::Relaxed);
    let total = stats.total_tracks;
    let analyzed = stats.analyzed_tracks;
    let percent = if total > 0 {
        ((analyzed as f64) / (total as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        100.0
    };

    Ok(AnalysisStatusDto {
        analyzed_count: analyzed,
        total_count: total,
        is_busy,
        percent,
    })
}

#[tauri::command]
pub fn start_full_analysis_cmd(
    state: State<'_, AppState>,
) -> Result<(), String> {
    spawn_continuous_analysis_worker(state.db.clone());
    Ok(())
}

#[tauri::command]
pub fn analyze_track_cmd(
    state: State<'_, AppState>,
    filepath: String,
) -> Result<AudioFeatures, String> {
    let features = analyze_audio_file(&filepath, ANALYSIS_WINDOW_SECS).map_err(|e| e.to_string())?;

    let conn = state.db.get().map_err(|e| e.to_string())?;
    queries::update_track_analysis(&conn, &filepath, &features).map_err(|e| e.to_string())?;

    Ok(features)
}

#[tauri::command]
pub fn get_similar_tracks_cmd(
    state: State<'_, AppState>,
    filepath: String,
    limit: Option<usize>,
    precision: Option<u32>,
    language_filter: Option<String>,
) -> Result<Vec<FrontendTrack>, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;

    let mut target = match queries::get_track_by_filepath(&conn, &filepath).map_err(|e| e.to_string())? {
        Some(t) => t,
        None => return Err(format!("Track not found in database: {}", filepath)),
    };

    // If target has not been analyzed yet (or previously failed cleanly), analyze on-the-fly
    if target.tempo <= 0.0 || target.energy <= 0.0 {
        if let Ok(features) = analyze_audio_file(&target.filepath, ANALYSIS_WINDOW_SECS) {
            let _ = queries::update_track_analysis(&conn, &target.filepath, &features);
            target.tempo = features.tempo;
            target.energy = features.energy;
            target.mood = features.mood;
            target.zcr = features.zcr;
            target.spectral_flux = features.spectral_flux;
            target.hpss_ratio = features.hpss_ratio;
            target.loudness_lufs = features.loudness_lufs;
            target.peak_amplitude = features.peak_amplitude;
        }
    }

    let final_limit = limit.unwrap_or_else(|| {
        queries::get_setting(&conn, "max_similar_tracks")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(100)
    });
    let final_precision = precision.unwrap_or_else(|| {
        queries::get_setting(&conn, "similarity_precision")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(20)
    });
    let final_lang = language_filter.unwrap_or_else(|| {
        queries::get_setting(&conn, "language_filter")
            .ok()
            .flatten()
            .unwrap_or_else(|| "off".to_string())
    });

    let all_tracks = queries::get_all_tracks(&conn).map_err(|e| e.to_string())?;
    let similar = find_similar_tracks(
        &target,
        &all_tracks,
        final_limit,
        final_precision,
        &final_lang,
    );

    Ok(similar.into_iter().map(FrontendTrack::from).collect())
}

#[tauri::command]
pub fn analyze_library_batch_cmd(
    state: State<'_, AppState>,
    batch_size: Option<usize>,
) -> Result<usize, String> {
    spawn_continuous_analysis_worker(state.db.clone());

    let conn = state.db.get().map_err(|e| e.to_string())?;
    let unanalyzed = queries::get_unanalyzed_track_paths(&conn, batch_size.unwrap_or(50))
        .map_err(|e| e.to_string())?;

    let db_pool = state.db.clone();
    let count = unanalyzed.len();

    if let Ok(pool) = rayon::ThreadPoolBuilder::new().num_threads(4).build() {
        pool.install(|| {
            unanalyzed.into_par_iter().for_each(|path| {
                analyze_and_persist(&db_pool, &path);
            });
        });
    } else {
        for path in unanalyzed {
            analyze_and_persist(&db_pool, &path);
        }
    }

    Ok(count)
}
