//! queries.rs — High-Performance SQLite Queries for Library & Playlists

use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use super::schema::TrackRecord;

pub fn batch_upsert_tracks(conn: &mut Connection, records: &[TrackRecord]) -> Result<usize> {
    let tx = conn.transaction()?;
    let mut stmt = tx.prepare_cached(
        r#"
        INSERT INTO tracks (
            filepath, mtime, size, title, artist, album, duration, genre,
            is_lossless, play_count, is_favorite, year, track_number,
            comment, bitrate, sample_rate, cover_hash,
            loudness_lufs, peak_amplitude, date_added
        ) VALUES (
            ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
            ?9, ?10, ?11, ?12, ?13,
            ?14, ?15, ?16, ?17,
            ?18, ?19, ?20
        )
        ON CONFLICT(filepath) DO UPDATE SET
            mtime = excluded.mtime,
            size = excluded.size,
            title = excluded.title,
            artist = excluded.artist,
            album = excluded.album,
            duration = excluded.duration,
            genre = excluded.genre,
            is_lossless = excluded.is_lossless,
            year = excluded.year,
            track_number = excluded.track_number,
            comment = excluded.comment,
            bitrate = excluded.bitrate,
            sample_rate = excluded.sample_rate,
            cover_hash = excluded.cover_hash,
            loudness_lufs = excluded.loudness_lufs,
            peak_amplitude = excluded.peak_amplitude
        "#
    )?;

    let mut count = 0;
    for r in records {
        stmt.execute(params![
            r.filepath,
            r.mtime,
            r.size,
            r.title,
            r.artist,
            r.album,
            r.duration,
            r.genre,
            if r.is_lossless { 1 } else { 0 },
            r.play_count,
            if r.is_favorite { 1 } else { 0 },
            r.year,
            r.track_number,
            r.comment,
            r.bitrate,
            r.sample_rate,
            r.cover_hash,
            r.loudness_lufs.map(|v| v as f64),
            r.peak_amplitude.map(|v| v as f64),
            r.date_added
        ])?;
        count += 1;
    }

    drop(stmt);
    tx.commit()?;
    Ok(count)
}

pub const TRACK_SELECT_COLS: &str = r#"
    filepath, mtime, size, title, artist, album, duration, genre,
    is_lossless, play_count, is_favorite, year, track_number,
    comment, bitrate, sample_rate, cover_hash,
    tempo, energy, mood, zcr, spectral_flux, hpss_ratio,
    loudness_lufs, peak_amplitude,
    date_added
"#;

fn map_row_to_track(row: &rusqlite::Row) -> Result<TrackRecord> {
    Ok(TrackRecord {
        filepath: row.get(0)?,
        mtime: row.get(1)?,
        size: row.get(2)?,
        title: row.get(3)?,
        artist: row.get(4)?,
        album: row.get(5)?,
        duration: row.get(6)?,
        genre: row.get(7)?,
        is_lossless: row.get::<_, i64>(8)? != 0,
        play_count: row.get(9)?,
        is_favorite: row.get::<_, i64>(10)? != 0,
        year: row.get(11)?,
        track_number: row.get(12)?,
        comment: row.get(13)?,
        bitrate: row.get(14)?,
        sample_rate: row.get(15)?,
        cover_hash: row.get(16)?,
        tempo: row.get::<_, f64>(17).unwrap_or(0.0) as f32,
        energy: row.get::<_, f64>(18).unwrap_or(0.0) as f32,
        mood: row.get::<_, f64>(19).unwrap_or(0.0) as f32,
        zcr: row.get::<_, f64>(20).unwrap_or(0.0) as f32,
        spectral_flux: row.get::<_, f64>(21).unwrap_or(0.0) as f32,
        hpss_ratio: row.get::<_, f64>(22).unwrap_or(0.0) as f32,
        loudness_lufs: row.get::<_, Option<f64>>(23)?.map(|v| v as f32),
        peak_amplitude: row.get::<_, Option<f64>>(24)?.map(|v| v as f32),
        date_added: row.get(25)?,
    })
}

pub fn get_recently_added_tracks(conn: &Connection, limit: usize) -> Result<Vec<TrackRecord>> {
    let query = format!(
        "SELECT {} FROM tracks ORDER BY date_added DESC, mtime DESC LIMIT ?1",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&query)?;
    let rows = stmt.query_map(params![limit as i64], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn get_favorite_tracks(conn: &Connection) -> Result<Vec<TrackRecord>> {
    let query = format!(
        "SELECT {} FROM tracks WHERE is_favorite = 1 ORDER BY date_added DESC",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&query)?;
    let rows = stmt.query_map([], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn get_top_tracks(conn: &Connection, limit: usize) -> Result<Vec<TrackRecord>> {
    let top_limit = if limit == 0 || limit > 100 { 100 } else { limit };
    let query = format!(
        "SELECT {} FROM tracks WHERE play_count > 0 ORDER BY play_count DESC, date_added DESC LIMIT ?1",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&query)?;
    let rows = stmt.query_map(params![top_limit as i64], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

fn escape_like_pattern(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

pub fn search_tracks(conn: &Connection, query: &str) -> Result<Vec<TrackRecord>> {
    let pattern = format!("%{}%", escape_like_pattern(query));
    let q = format!(
        "SELECT {} FROM tracks WHERE title LIKE ?1 ESCAPE '\\' OR artist LIKE ?1 ESCAPE '\\' OR album LIKE ?1 ESCAPE '\\' OR genre LIKE ?1 ESCAPE '\\' ORDER BY title ASC LIMIT 200",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&q)?;
    let rows = stmt.query_map(params![pattern], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn get_tracks_by_artist(conn: &Connection, artist: &str) -> Result<Vec<TrackRecord>> {
    let q = format!(
        "SELECT {} FROM tracks WHERE artist = ?1 OR artist LIKE ?2 ESCAPE '\\' ORDER BY album ASC, track_number ASC, title ASC",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&q)?;
    let pattern = format!("%{}%", escape_like_pattern(artist));
    let rows = stmt.query_map(params![artist, pattern], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn toggle_track_favorite(conn: &Connection, filepath: &str) -> Result<bool> {
    let mut stmt = conn.prepare_cached("SELECT is_favorite FROM tracks WHERE filepath = ?1")?;
    let current_val: Option<i64> = stmt.query_row(params![filepath], |row| row.get(0)).ok();

    let new_val = match current_val {
        Some(1) => 0,
        _ => 1,
    };

    conn.execute(
        "UPDATE tracks SET is_favorite = ?1 WHERE filepath = ?2",
        params![new_val, filepath],
    )?;

    Ok(new_val == 1)
}

pub fn increment_track_play_count(conn: &Connection, filepath: &str) -> Result<()> {
    conn.execute(
        "UPDATE tracks SET play_count = play_count + 1 WHERE filepath = ?1",
        params![filepath],
    )?;
    Ok(())
}

pub fn get_existing_file_mtimes(conn: &Connection, folder_prefix: &str) -> Result<std::collections::HashMap<String, (i64, i64)>> {
    let pattern = format!("{}%", escape_like_pattern(folder_prefix));
    let mut stmt = conn.prepare_cached("SELECT filepath, mtime, size FROM tracks WHERE filepath LIKE ?1 ESCAPE '\\'")?;
    let rows = stmt.query_map(params![pattern], |row| {
        Ok((row.get::<_, String>(0)?, (row.get::<_, i64>(1)?, row.get::<_, i64>(2)?)))
    })?;

    let mut map = std::collections::HashMap::new();
    for row in rows {
        let (path, meta) = row?;
        map.insert(path, meta);
    }
    Ok(map)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaylistHeader {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub created_at: i64,
    pub track_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionStateDto {
    pub active_tab: String,
    pub active_playlist_id: Option<String>,
    pub active_track_filepath: Option<String>,
    pub position_ms: u64,
    pub volume: f32,
    pub is_repeat: bool,
    pub eq_enabled: bool,
    pub eq_preset: Option<String>,
    pub eq_gains: Vec<f32>,
}

pub fn create_custom_playlist(conn: &Connection, name: &str) -> Result<PlaylistHeader> {
    let id = Uuid::new_v4().to_string();
    let now = chrono::Utc::now().timestamp();
    conn.execute(
        "INSERT INTO playlists (id, name, kind, created_at) VALUES (?1, ?2, 'custom', ?3)",
        params![id, name, now],
    )?;
    Ok(PlaylistHeader {
        id,
        name: name.to_string(),
        kind: "custom".to_string(),
        created_at: now,
        track_count: 0,
    })
}

pub fn delete_custom_playlist(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", params![id])?;
    conn.execute("DELETE FROM playlists WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn rename_custom_playlist(conn: &Connection, id: &str, new_name: &str) -> Result<()> {
    conn.execute("UPDATE playlists SET name = ?1 WHERE id = ?2", params![new_name, id])?;
    Ok(())
}

pub fn get_custom_playlists(conn: &Connection) -> Result<Vec<PlaylistHeader>> {
    let mut stmt = conn.prepare_cached(
        r#"
        SELECT p.id, p.name, p.kind, p.created_at, COUNT(pt.track_filepath) as count
        FROM playlists p
        LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
        WHERE p.kind = 'custom'
        GROUP BY p.id
        ORDER BY p.created_at ASC
        "#
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(PlaylistHeader {
            id: row.get(0)?,
            name: row.get(1)?,
            kind: row.get(2)?,
            created_at: row.get(3)?,
            track_count: row.get(4)?,
        })
    })?;
    let mut list = Vec::new();
    for r in rows {
        list.push(r?);
    }
    Ok(list)
}

pub fn add_track_to_custom_playlist(conn: &Connection, playlist_id: &str, track_filepath: &str) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_tracks WHERE playlist_id = ?1"
    )?;
    let next_pos: i64 = stmt.query_row(params![playlist_id], |row| row.get(0))?;

    conn.execute(
        "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_filepath, position) VALUES (?1, ?2, ?3)",
        params![playlist_id, track_filepath, next_pos],
    )?;
    Ok(())
}

pub fn remove_track_from_custom_playlist(conn: &Connection, playlist_id: &str, track_filepath: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_filepath = ?2",
        params![playlist_id, track_filepath],
    )?;
    Ok(())
}

pub fn get_custom_playlist_tracks(conn: &Connection, playlist_id: &str) -> Result<Vec<TrackRecord>> {
    let q = format!(
        "SELECT {} FROM tracks t INNER JOIN playlist_tracks pt ON pt.track_filepath = t.filepath WHERE pt.playlist_id = ?1 ORDER BY pt.position ASC",
        TRACK_SELECT_COLS.replace("filepath", "t.filepath")
    );
    let mut stmt = conn.prepare_cached(&q)?;
    let rows = stmt.query_map(params![playlist_id], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn get_track_by_filepath(conn: &Connection, filepath: &str) -> Result<Option<TrackRecord>> {
    let q = format!("SELECT {} FROM tracks WHERE filepath = ?1", TRACK_SELECT_COLS);
    let mut stmt = conn.prepare_cached(&q)?;
    let mut rows = stmt.query_map(params![filepath], map_row_to_track)?;
    if let Some(row) = rows.next() {
        Ok(Some(row?))
    } else {
        Ok(None)
    }
}

pub fn get_all_tracks(conn: &Connection) -> Result<Vec<TrackRecord>> {
    let q = format!("SELECT {} FROM tracks ORDER BY play_count DESC", TRACK_SELECT_COLS);
    let mut stmt = conn.prepare_cached(&q)?;
    let rows = stmt.query_map([], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn update_track_analysis(
    conn: &Connection,
    filepath: &str,
    features: &crate::analysis::AudioFeatures,
) -> Result<()> {
    conn.execute(
        r#"
        UPDATE tracks SET
            tempo = ?1,
            energy = ?2,
            mood = ?3,
            zcr = ?4,
            spectral_flux = ?5,
            hpss_ratio = ?6,
            loudness_lufs = ?7,
            peak_amplitude = ?8
        WHERE filepath = ?9
        "#,
        params![
            features.tempo,
            features.energy,
            features.mood,
            features.zcr,
            features.spectral_flux,
            features.hpss_ratio,
            features.loudness_lufs.map(|v| v as f64),
            features.peak_amplitude.map(|v| v as f64),
            filepath
        ],
    )?;
    Ok(())
}

pub fn get_track_loudness(
    conn: &Connection,
    filepath: &str,
) -> Result<Option<(Option<f32>, Option<f32>)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT loudness_lufs, peak_amplitude FROM tracks WHERE filepath = ?1",
    )?;
    let mut rows = stmt.query(params![filepath])?;
    if let Some(row) = rows.next()? {
        let lufs: Option<f64> = row.get(0)?;
        let peak: Option<f64> = row.get(1)?;
        Ok(Some((lufs.map(|v| v as f32), peak.map(|v| v as f32))))
    } else {
        Ok(None)
    }
}

pub fn get_unanalyzed_track_paths(conn: &Connection, limit: usize) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT filepath FROM tracks WHERE tempo = 0.0 OR energy = 0.0 OR loudness_lufs IS NULL LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit as i64], |row| row.get(0))?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }
    Ok(result)
}

pub fn save_session_state(conn: &Connection, state: &SessionStateDto) -> Result<()> {
    let serialized = serde_json::to_string(state).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('session_state', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![serialized],
    )?;
    Ok(())
}

pub fn get_session_state(conn: &Connection) -> Result<Option<SessionStateDto>> {
    let mut stmt = conn.prepare_cached("SELECT value FROM settings WHERE key = 'session_state'")?;
    let val_res: Result<String> = stmt.query_row([], |row| row.get(0));
    match val_res {
        Ok(json_str) => {
            let parsed = serde_json::from_str::<SessionStateDto>(&json_str)
                .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))?;
            Ok(Some(parsed))
        }
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn save_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare_cached("SELECT value FROM settings WHERE key = ?1")?;
    let val_res: Result<String> = stmt.query_row(params![key], |row| row.get(0));
    match val_res {
        Ok(val) => Ok(Some(val)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn get_all_settings(conn: &Connection) -> Result<std::collections::HashMap<String, String>> {
    let mut stmt = conn.prepare_cached("SELECT key, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let mut map = std::collections::HashMap::new();
    for row in rows {
        if let Ok((k, v)) = row {
            map.insert(k, v);
        }
    }
    Ok(map)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryStatsDto {
    pub total_tracks: usize,
    pub total_size_bytes: u64,
    pub analyzed_tracks: usize,
    pub db_size_bytes: u64,
    pub cache_size_bytes: u64,
    pub app_version: String,
    pub db_version: String,
}

fn dir_size(path: &std::path::Path) -> u64 {
    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    total += meta.len();
                } else if meta.is_dir() {
                    total += dir_size(&entry.path());
                }
            }
        }
    }
    total
}

pub fn get_database_and_cache_sizes() -> (u64, u64) {
    let mut db_size = 0;
    let mut cache_size = 0;
    if let Ok(db_path) = super::get_database_path() {
        if let Ok(meta) = std::fs::metadata(&db_path) {
            db_size += meta.len();
        }
        let wal = db_path.with_extension("db-wal");
        if let Ok(meta) = std::fs::metadata(&wal) {
            db_size += meta.len();
        }
        let shm = db_path.with_extension("db-shm");
        if let Ok(meta) = std::fs::metadata(&shm) {
            db_size += meta.len();
        }
        if let Some(parent) = db_path.parent() {
            let covers = parent.join("covers");
            cache_size += dir_size(&covers);
        }
    }
    if let Some(cache_dir) = dirs::cache_dir() {
        let player_cache = cache_dir.join("SonicFlamePlayer");
        cache_size += dir_size(&player_cache);
    }
    (db_size, cache_size)
}

pub fn get_library_stats(conn: &Connection) -> Result<LibraryStatsDto> {
    let total_tracks: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tracks",
        [],
        |r| r.get(0),
    ).unwrap_or(0);

    let total_size_bytes: i64 = conn.query_row(
        "SELECT COALESCE(SUM(size), 0) FROM tracks",
        [],
        |r| r.get(0),
    ).unwrap_or(0);

    let analyzed_tracks: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tracks WHERE (tempo > 0.0 OR energy > 0.0) AND loudness_lufs IS NOT NULL",
        [],
        |r| r.get(0),
    ).unwrap_or(0);

    let (db_size_bytes, cache_size_bytes) = get_database_and_cache_sizes();

    Ok(LibraryStatsDto {
        total_tracks: total_tracks.max(0) as usize,
        total_size_bytes: total_size_bytes.max(0) as u64,
        analyzed_tracks: analyzed_tracks.max(0) as usize,
        db_size_bytes,
        cache_size_bytes,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        db_version: "v1.2".to_string(),
    })
}

pub fn reset_database(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM playlist_tracks", [])?;
    tx.execute("DELETE FROM playlists", [])?;
    tx.execute("DELETE FROM tracks", [])?;
    tx.execute("DELETE FROM folders", [])?;
    tx.execute("DELETE FROM settings WHERE key = 'session_state'", [])?;
    tx.commit()?;
    Ok(())
}

pub fn get_all_track_filepaths(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT filepath FROM tracks")?;
    let paths: Vec<String> = stmt
        .query_map([], |row| row.get(0))?
        .filter_map(|r| r.ok())
        .collect();
    Ok(paths)
}

pub fn delete_tracks_by_filepaths(conn: &mut Connection, missing: &[String]) -> Result<usize> {
    if missing.is_empty() {
        return Ok(0);
    }
    let tx = conn.transaction()?;
    let mut removed = 0;
    {
        let mut del_tracks = tx.prepare_cached("DELETE FROM tracks WHERE filepath = ?1")?;
        let mut del_pl = tx.prepare_cached("DELETE FROM playlist_tracks WHERE track_filepath = ?1")?;
        for p in missing {
            del_pl.execute(params![p])?;
            removed += del_tracks.execute(params![p])?;
        }
    }
    tx.commit()?;
    Ok(removed)
}

pub fn cleanup_missing_tracks(conn: &mut Connection) -> Result<usize> {
    let paths = get_all_track_filepaths(conn)?;
    let missing: Vec<String> = paths
        .into_iter()
        .filter(|p| !std::path::Path::new(p).exists())
        .collect();
    delete_tracks_by_filepaths(conn, &missing)
}

pub fn get_all_library_folders(conn: &Connection, root_path: &str) -> Result<Vec<(String, usize)>> {
    use std::collections::HashMap;
    use std::path::Path;

    let root_norm = root_path.replace('/', "\\").trim_end_matches(['/', '\\']).to_lowercase();
    let mut stmt = conn.prepare_cached("SELECT filepath FROM tracks")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;

    let mut map: HashMap<String, usize> = HashMap::new();
    for p_res in rows {
        if let Ok(fp) = p_res {
            let path = Path::new(&fp);
            for parent in path.ancestors().skip(1) {
                let p_str = parent.to_string_lossy().to_string();
                let p_norm = p_str.replace('/', "\\").trim_end_matches(['/', '\\']).to_lowercase();
                *map.entry(p_str.clone()).or_insert(0) += 1;
                if p_norm == root_norm {
                    break;
                }
            }
        }
    }

    let mut result: Vec<(String, usize)> = map.into_iter().collect();
    result.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(result)
}

pub fn get_folder_tracks(conn: &Connection, folder_path: &str) -> Result<Vec<TrackRecord>> {
    let clean = folder_path.trim_end_matches(['/', '\\']);
    let pattern_bs = format!("{}\\%", escape_like_pattern(&clean.replace('/', "\\")));
    let pattern_fs = format!("{}/%", escape_like_pattern(&clean.replace('\\', "/")));
    let pattern_exact_bs = clean.replace('/', "\\");
    let pattern_exact_fs = clean.replace('\\', "/");

    let q = format!(
        "SELECT {} FROM tracks WHERE filepath LIKE ?1 ESCAPE '\\' OR filepath LIKE ?2 ESCAPE '\\' OR filepath = ?3 OR filepath = ?4 ORDER BY filepath ASC",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&q)?;
    let rows = stmt.query_map(rusqlite::params![pattern_bs, pattern_fs, pattern_exact_bs, pattern_exact_fs], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        result.push(row?);
    }

    // Fallback: If SQLite LIKE didn't find tracks (e.g. Cyrillic case differences or unusual characters in path),
    // perform full Unicode case-insensitive prefix matching in Rust.
    if result.is_empty() {
        let norm_clean = clean.replace('/', "\\").to_lowercase();
        let norm_prefix_bs = format!("{}\\", norm_clean);

        let q_all = format!("SELECT {} FROM tracks ORDER BY filepath ASC", TRACK_SELECT_COLS);
        let mut stmt_all = conn.prepare_cached(&q_all)?;
        let rows_all = stmt_all.query_map([], map_row_to_track)?;
        for row in rows_all {
            let track = row?;
            let fp_norm = track.filepath.replace('/', "\\").to_lowercase();
            if fp_norm.starts_with(&norm_prefix_bs) || fp_norm == norm_clean {
                result.push(track);
            }
        }
    }

    Ok(result)
}

pub fn get_tracks_by_genre(conn: &Connection, genre: &str) -> Result<Vec<TrackRecord>> {
    let target = genre.trim().to_lowercase();
    let q = format!(
        "SELECT {} FROM tracks WHERE genre != '' ORDER BY artist ASC, title ASC",
        TRACK_SELECT_COLS
    );
    let mut stmt = conn.prepare_cached(&q)?;
    let rows = stmt.query_map([], map_row_to_track)?;
    let mut result = Vec::new();
    for row in rows {
        let tr = row?;
        let parsed = crate::tags::parse_and_normalize_genres(&tr.genre);
        if parsed.iter().any(|g| g.to_lowercase() == target) {
            result.push(tr);
        }
    }
    Ok(result)
}
