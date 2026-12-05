//! scanner.rs — High-Speed Multithreaded Audio Library Scanner with Smart Sync

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use anyhow::Result;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::db::{queries, DbPool, TrackRecord};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanProgress {
    pub phase: String,
    pub scanned: usize,
    pub total: usize,
    pub current_file: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScanSummary {
    pub total_found: usize,
    pub updated: usize,
    pub removed: usize,
    pub elapsed_ms: u128,
}

fn normalize_scan_path(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let trimmed = if replaced.len() > 3 {
        replaced.trim_end_matches('/')
    } else {
        replaced.as_str()
    };
    #[cfg(target_os = "windows")]
    {
        trimmed.to_lowercase()
    }
    #[cfg(not(target_os = "windows"))]
    {
        trimmed.to_string()
    }
}

const SUPPORTED_EXTS: &[&str] = &["mp3", "flac", "m4a", "mp4", "wav", "ogg", "opus"];

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| SUPPORTED_EXTS.contains(&ext.to_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn scan_library_folder(folder_path: &Path, pool: &DbPool) -> Result<ScanSummary> {
    scan_library_folder_streaming(folder_path, pool, Arc::new(AtomicBool::new(false)), |_| {})
}

/// Scans a single audio file and upserts its metadata directly into SQLite.
pub fn scan_single_file(path: &Path, pool: &DbPool) -> Result<()> {
    if !path.is_file() || !is_audio_file(path) {
        return Err(anyhow::anyhow!("Not a supported audio file: {:?}", path));
    }
    let meta = fs::metadata(path)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let size = meta.len() as i64;
    let now = chrono::Utc::now().timestamp();
    let record = parse_track_metadata(path, mtime, size, now)?;
    let mut conn = pool.get()?;
    queries::batch_upsert_tracks(&mut conn, &[record])?;
    Ok(())
}

pub fn scan_library_folder_streaming<F>(
    folder_path: &Path,
    pool: &DbPool,
    cancel_flag: Arc<AtomicBool>,
    on_progress: F,
) -> Result<ScanSummary>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let start_time = Instant::now();
    let folder_str = folder_path.to_string_lossy().to_string();
    let norm_root = folder_str
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase();

    on_progress(ScanProgress {
        phase: "discovering".to_string(),
        scanned: 0,
        total: 0,
        current_file: String::new(),
    });

    // 1. Fetch cached mtimes from database (keyed by normalized path for reliable Windows matching)
    let normalized_existing: std::collections::HashMap<String, (String, i64, i64)> = {
        let conn = pool.get()?;
        let raw_map = queries::get_existing_file_mtimes(&conn, &folder_str)?;
        raw_map
            .into_iter()
            .map(|(orig_path, (mtime, size))| (normalize_scan_path(&orig_path), (orig_path, mtime, size)))
            .collect()
    };

    // 2. Walk directory to find files
    let mut candidate_files: Vec<(PathBuf, i64, i64)> = Vec::new();
    let mut seen_norm_paths: HashSet<String> = HashSet::new();
    let mut total_walked = 0usize;

    for entry in WalkDir::new(folder_path).follow_links(true).into_iter().filter_map(|e| e.ok()) {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let p = entry.path();
        if p.is_file() && is_audio_file(p) {
            if let Ok(meta) = fs::metadata(p) {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let size = meta.len() as i64;

                let p_str = p.to_string_lossy().to_string();
                let p_norm = normalize_scan_path(&p_str);
                total_walked += 1;
                seen_norm_paths.insert(p_norm.clone());

                let is_unchanged = normalized_existing
                    .get(&p_norm)
                    .is_some_and(|(_, cached_mtime, cached_size)| {
                        *cached_mtime == mtime && *cached_size == size
                    });

                if !is_unchanged {
                    candidate_files.push((p.to_path_buf(), mtime, size));
                }

                if total_walked % 200 == 0 {
                    let file_name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    on_progress(ScanProgress {
                        phase: "discovering".to_string(),
                        scanned: total_walked,
                        total: candidate_files.len(),
                        current_file: file_name,
                    });
                }
            }
        }
    }

    // Remove deleted files belonging strictly to this scanned folder
    let mut removed = 0usize;
    if !cancel_flag.load(Ordering::Relaxed) && !normalized_existing.is_empty() {
        let prefix = format!("{}/", norm_root);
        let stale_paths: Vec<String> = normalized_existing
            .iter()
            .filter_map(|(existing_norm, (orig_path, _, _))| {
                if seen_norm_paths.contains(existing_norm) {
                    return None;
                }
                let p_norm = orig_path.replace('\\', "/").to_lowercase();
                if p_norm.starts_with(&prefix) || p_norm == norm_root {
                    Some(orig_path.clone())
                } else {
                    None
                }
            })
            .collect();

        if !stale_paths.is_empty() {
            if let Ok(mut conn) = pool.get() {
                if let Ok(del_count) = queries::delete_tracks_by_filepaths(&mut conn, &stale_paths) {
                    removed = del_count;
                }
            }
        }
    }

    let pending_count = candidate_files.len();
    let now = chrono::Utc::now().timestamp();
    let mut updated = 0;

    // 3. Parse metadata and upsert into database in chunks of 80 tracks
    for chunk in candidate_files.chunks(80) {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }

        let records: Vec<TrackRecord> = chunk
            .par_iter()
            .filter_map(|(path, mtime, size)| {
                parse_track_metadata(path, *mtime, *size, now).ok()
            })
            .collect();

        if !records.is_empty() {
            let mut conn = pool.get()?;
            let saved = queries::batch_upsert_tracks(&mut conn, &records)?;
            updated += saved;
        }

        let last_name = chunk
            .last()
            .and_then(|(p, _, _)| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        on_progress(ScanProgress {
            phase: "indexing".to_string(),
            scanned: updated,
            total: pending_count,
            current_file: last_name,
        });

        std::thread::yield_now();
    }

    // 4. Update folders table record
    if let Ok(conn) = pool.get() {
        let _ = conn.execute(
            "INSERT INTO folders (path, last_scanned, track_count) VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET last_scanned = excluded.last_scanned, track_count = excluded.track_count",
            rusqlite::params![folder_str, now, total_walked as i64],
        );
    }

    let elapsed_ms = start_time.elapsed().as_millis();

    on_progress(ScanProgress {
        phase: "finished".to_string(),
        scanned: updated,
        total: total_walked,
        current_file: "".to_string(),
    });

    Ok(ScanSummary {
        total_found: total_walked,
        updated,
        removed,
        elapsed_ms,
    })
}

fn probe_with_symphonia(path: &Path, size: i64) -> Option<(f64, Option<i32>, Option<i32>, bool)> {
    let props = crate::audio::decoder::probe_audio_properties(path, size.max(0) as u64)?;
    Some((
        props.duration_secs,
        props.bitrate_kbps.map(|b| b as i32),
        props.sample_rate.map(|r| r as i32),
        props.is_lossless,
    ))
}

fn parse_track_metadata(path: &Path, mtime: i64, size: i64, now: i64) -> Result<TrackRecord> {
    let p_str = path.to_string_lossy().to_string();

    // 1. Standard extension-based probe; if extension mismatches content (e.g. MP3 saved as .flac),
    //    retry with content-based type guessing before falling back to Symphonia.
    let tagged_opt = match Probe::open(path)?.read() {
        Ok(tf) => Some(tf),
        Err(orig_err) => Probe::open(path)
            .ok()
            .and_then(|p| p.guess_file_type().ok())
            .and_then(|p| p.read().ok())
            .or_else(|| {
                log::debug!("lofty probe fallback for {:?}: {}", path, orig_err);
                None
            }),
    };

    if let Some(tagged_file) = tagged_opt {
        let tag = tagged_file.primary_tag().or_else(|| tagged_file.first_tag());
        let properties = tagged_file.properties();

        let raw_title = tag.and_then(|t| t.title().map(|s| s.to_string()));
        let raw_artist = tag.and_then(|t| t.artist().map(|s| s.to_string()));
        let raw_album = tag.and_then(|t| t.album().map(|s| s.to_string()));
        let raw_genre = tag.and_then(crate::tags::extract_raw_genres);

        let (title, artist, album, genre) =
            crate::tags::resolve_track_metadata(path, raw_title, raw_artist, raw_album, raw_genre);

        let mut duration = properties.duration().as_secs_f64();
        let mut bitrate = properties.audio_bitrate().filter(|&b| b > 0).map(|b| b as i32);
        let mut sample_rate = properties.sample_rate().filter(|&r| r > 0).map(|r| r as i32);

        let mut is_lossless = crate::tags::is_lossless_file_type(tagged_file.file_type())
            || properties.bit_depth().map(|d| d >= 24).unwrap_or(false);

        if sample_rate.is_none() || bitrate.is_none() || duration <= 0.1 {
            if let Some((sym_dur, sym_br, sym_sr, sym_ll)) = probe_with_symphonia(path, size) {
                if sample_rate.is_none() {
                    sample_rate = sym_sr;
                }
                if bitrate.is_none() {
                    bitrate = sym_br;
                }
                if duration <= 0.1 && sym_dur > 0.0 {
                    duration = sym_dur;
                }
                if !is_lossless && sym_ll {
                    is_lossless = true;
                }
            }
        }

        let year = tag.and_then(|t| t.year()).map(|y| y as i32);
        let track_number = tag.and_then(|t| t.track()).map(|n| n as i32);
        let comment = tag.and_then(|t| t.comment().map(|c| c.to_string()));

        return Ok(TrackRecord {
            filepath: p_str,
            mtime,
            size,
            title,
            artist,
            album,
            duration,
            genre,
            is_lossless,
            play_count: 0,
            is_favorite: false,
            year,
            track_number,
            comment,
            bitrate,
            sample_rate,
            cover_hash: None,
            tempo: 0.0,
            energy: 0.0,
            mood: 0.0,
            zcr: 0.0,
            spectral_flux: 0.0,
            hpss_ratio: 0.0,
            loudness_lufs: None,
            peak_amplitude: None,
            date_added: now,
        });
    }

    // 2. Fallback to Symphonia content sniff when lofty fails (e.g. raw MP3 stream inside .flac or malformed ID3 timestamp)
    let (duration, bitrate, sample_rate, is_lossless) = probe_with_symphonia(path, size)
        .ok_or_else(|| anyhow::anyhow!("Unsupported or unreadable audio stream: {:?}", path))?;
    let sym_tags = crate::tags::read_symphonia_fallback_tags(path).unwrap_or_default();
    let (title, artist, album, genre) = crate::tags::resolve_track_metadata(
        path,
        sym_tags.raw_title,
        sym_tags.raw_artist,
        sym_tags.raw_album,
        sym_tags.raw_genre,
    );

    Ok(TrackRecord {
        filepath: p_str,
        mtime,
        size,
        title,
        artist,
        album,
        duration,
        genre,
        is_lossless,
        play_count: 0,
        is_favorite: false,
        year: sym_tags.year.map(|y| y as i32),
        track_number: sym_tags.track_number.map(|n| n as i32),
        comment: sym_tags.comment,
        bitrate,
        sample_rate,
        cover_hash: None,
        tempo: 0.0,
        energy: 0.0,
        mood: 0.0,
        zcr: 0.0,
        spectral_flux: 0.0,
        hpss_ratio: 0.0,
        loudness_lufs: None,
        peak_amplitude: None,
        date_added: now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use r2d2::Pool;
    use r2d2_sqlite::SqliteConnectionManager;

    fn write_minimal_wav(path: &Path) {
        // Valid 44-byte RIFF/WAVE PCM header + 4 bytes of silence
        let data_size: u32 = 4;
        let file_size_minus_8: u32 = 36 + data_size;
        let mut bytes = Vec::with_capacity(48);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&file_size_minus_8.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
        bytes.extend_from_slice(&1u16.to_le_bytes());  // AudioFormat = PCM
        bytes.extend_from_slice(&2u16.to_le_bytes());  // NumChannels = 2
        bytes.extend_from_slice(&44100u32.to_le_bytes()); // SampleRate
        bytes.extend_from_slice(&(44100u32 * 4).to_le_bytes()); // ByteRate
        bytes.extend_from_slice(&4u16.to_le_bytes());  // BlockAlign
        bytes.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 4]);
        fs::write(path, bytes).expect("write wav");
    }

    #[test]
    fn incremental_scan_detects_new_skips_unchanged_and_removes_deleted() {
        let uniq = format!("sf_scan_test_{}", uuid::Uuid::new_v4());
        let root = std::env::temp_dir().join(&uniq);
        let music_dir = root.join("Music");
        fs::create_dir_all(&music_dir).unwrap();
        let db_path = root.join("lib.db");

        let manager = SqliteConnectionManager::file(&db_path);
        let pool = Pool::builder().max_size(4).build(manager).unwrap();
        {
            let conn = pool.get().unwrap();
            crate::db::schema::init_schema(&conn).unwrap();
        }

        let track1 = music_dir.join("Artist A - First.wav");
        write_minimal_wav(&track1);

        // 1. Initial scan indexes track1
        let s1 = scan_library_folder(&music_dir, &pool).unwrap();
        assert_eq!(s1.total_found, 1);
        assert_eq!(s1.updated, 1);
        assert_eq!(s1.removed, 0);

        // 2. Unchanged rescan skips track1 completely
        let s2 = scan_library_folder(&music_dir, &pool).unwrap();
        assert_eq!(s2.total_found, 1);
        assert_eq!(s2.updated, 0);
        assert_eq!(s2.removed, 0);

        // 3. Adding a new file + mismatched-extension file indexes both once, and next rescan skips both
        let track2 = music_dir.join("Artist B - Second.wav");
        write_minimal_wav(&track2);
        let spoofed = music_dir.join("Artist C - Spoofed.flac");
        write_minimal_wav(&spoofed);
        let s3 = scan_library_folder(&music_dir, &pool).unwrap();
        assert_eq!(s3.total_found, 3);
        assert_eq!(s3.updated, 2);
        assert_eq!(s3.removed, 0);

        let s3_repeat = scan_library_folder(&music_dir, &pool).unwrap();
        assert_eq!(s3_repeat.total_found, 3);
        assert_eq!(s3_repeat.updated, 0);
        assert_eq!(s3_repeat.removed, 0);

        // 4. Removing track1 removes 1 stale row from DB
        fs::remove_file(&track1).unwrap();
        let s4 = scan_library_folder(&music_dir, &pool).unwrap();
        assert_eq!(s4.total_found, 2);
        assert_eq!(s4.updated, 0);
        assert_eq!(s4.removed, 1);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mp3_disguised_as_flac_is_not_marked_lossless() {
        let uniq = format!("sf_spoof_mp3_flac_{}", uuid::Uuid::new_v4());
        let root = std::env::temp_dir().join(&uniq);
        fs::create_dir_all(&root).unwrap();
        let fake_flac = root.join("Boostee - Fake.flac");

        let mut bytes = Vec::new();
        for _ in 0..16 {
            let mut frame = vec![0xFF, 0xFB, 0xE0, 0x00];
            frame.resize(1044, 0);
            bytes.extend_from_slice(&frame);
        }
        fs::write(&fake_flac, &bytes).unwrap();

        let rec = parse_track_metadata(&fake_flac, 1000, bytes.len() as i64, 2000).unwrap();
        assert!(!rec.is_lossless, "MP3 stream in .flac must not be treated as lossless");

        let tags = crate::tags::read_tags(fake_flac.to_str().unwrap()).unwrap();
        assert!(!tags.is_lossless);
        assert_eq!(tags.format, "MP3");

        let _ = fs::remove_dir_all(&root);
    }
}
