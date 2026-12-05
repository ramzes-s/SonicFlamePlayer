//! schema.rs — SQLite Database Schema & Initialization

use rusqlite::{Connection, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackRecord {
    pub filepath: String,
    pub mtime: i64,
    pub size: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub genre: String,
    pub is_lossless: bool,
    pub play_count: i64,
    pub is_favorite: bool,
    pub year: Option<i32>,
    pub track_number: Option<i32>,
    pub comment: Option<String>,
    pub bitrate: Option<i32>,
    pub sample_rate: Option<i32>,
    pub cover_hash: Option<String>,
    pub tempo: f32,
    pub energy: f32,
    pub mood: f32,
    pub zcr: f32,
    pub spectral_flux: f32,
    pub hpss_ratio: f32,
    pub loudness_lufs: Option<f32>,
    pub peak_amplitude: Option<f32>,
    pub date_added: i64,
}

pub fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA cache_size = -64000;
        PRAGMA foreign_keys = ON;

        CREATE TABLE IF NOT EXISTS tracks (
            filepath TEXT PRIMARY KEY,
            mtime INTEGER NOT NULL,
            size INTEGER NOT NULL,
            title TEXT NOT NULL,
            artist TEXT NOT NULL,
            album TEXT NOT NULL,
            duration REAL NOT NULL,
            genre TEXT NOT NULL,
            is_lossless INTEGER NOT NULL DEFAULT 0,
            play_count INTEGER NOT NULL DEFAULT 0,
            is_favorite INTEGER NOT NULL DEFAULT 0,
            year INTEGER,
            track_number INTEGER,
            comment TEXT,
            bitrate INTEGER,
            sample_rate INTEGER,
            cover_hash TEXT,
            tempo REAL DEFAULT 0.0,
            energy REAL DEFAULT 0.0,
            mood REAL DEFAULT 0.0,
            zcr REAL DEFAULT 0.0,
            spectral_flux REAL DEFAULT 0.0,
            hpss_ratio REAL DEFAULT 0.0,
            loudness_lufs REAL,
            peak_amplitude REAL,
            date_added INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_tracks_title ON tracks(title);
        CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist);
        CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album);
        CREATE INDEX IF NOT EXISTS idx_tracks_is_favorite ON tracks(is_favorite);
        CREATE INDEX IF NOT EXISTS idx_tracks_play_count ON tracks(play_count);
        CREATE INDEX IF NOT EXISTS idx_tracks_date_added ON tracks(date_added);
        CREATE INDEX IF NOT EXISTS idx_tracks_mtime ON tracks(mtime);

        CREATE TABLE IF NOT EXISTS folders (
            path TEXT PRIMARY KEY,
            last_scanned INTEGER NOT NULL,
            track_count INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS playlists (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            kind TEXT NOT NULL, -- 'custom', 'favorites', 'recently_added', 'top'
            created_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS playlist_tracks (
            playlist_id TEXT NOT NULL,
            track_filepath TEXT NOT NULL,
            position INTEGER NOT NULL,
            PRIMARY KEY (playlist_id, position),
            FOREIGN KEY (playlist_id) REFERENCES playlists(id) ON DELETE CASCADE,
            FOREIGN KEY (track_filepath) REFERENCES tracks(filepath) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- Normalize any existing tracks with blank/empty artist, title, or genre
        UPDATE tracks SET artist = 'Unknown' WHERE artist IS NULL OR trim(artist) = '' OR artist = 'Unknown Artist';
        UPDATE tracks SET genre = 'Other' WHERE genre IS NULL OR trim(genre) = '' OR genre = 'Unknown Genre';
        UPDATE tracks SET title = 'Unknown' WHERE title IS NULL OR trim(title) = '' OR title = 'Unknown Title' OR title = 'Unknown Track';
        "#
    )?;

    // Idempotent column migrations for existing databases
    let mut existing_cols = std::collections::HashSet::new();
    {
        let mut stmt = conn.prepare("PRAGMA table_info(tracks)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        for col in rows.flatten() {
            existing_cols.insert(col);
        }
    }
    if !existing_cols.contains("loudness_lufs") {
        conn.execute("ALTER TABLE tracks ADD COLUMN loudness_lufs REAL", [])?;
    }
    if !existing_cols.contains("peak_amplitude") {
        conn.execute("ALTER TABLE tracks ADD COLUMN peak_amplitude REAL", [])?;
    }

    Ok(())
}
