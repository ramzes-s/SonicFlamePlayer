pub mod schema;
pub mod queries;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use anyhow::{anyhow, Result};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;

pub use schema::TrackRecord;

pub type DbPool = Pool<SqliteConnectionManager>;

pub fn get_database_path() -> Result<PathBuf> {
    let mut dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("SonicFlamePlayer");
    fs::create_dir_all(&dir)?;
    dir.push("library.db");
    Ok(dir)
}

pub fn init_db_pool() -> Result<DbPool> {
    let db_path = get_database_path()?;
    let manager = SqliteConnectionManager::file(db_path).with_init(|conn| {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(())
    });
    let pool = Pool::builder()
        .max_size(16)
        .build(manager)
        .map_err(|e| anyhow!("Failed to create SQLite connection pool: {}", e))?;

    // Initialize tables
    let mut conn = pool.get()?;
    schema::init_schema(&conn)?;

    // Standardize existing multi-genre strings in database (e.g. split by ; : / , and format as "; ")
    normalize_existing_db_genres(&mut conn)?;

    // One-time migration for acoustic analysis v2 (2048-FFT, RMS norm, intro skip, onset energy)
    migrate_analysis_algo_version(&mut conn)?;

    // Repair zero sample_rate records (e.g. M4A/Opus files where lofty returned 0 Hz)
    repair_zero_sample_rates(&mut conn)?;

    Ok(pool)
}

fn repair_zero_sample_rates(conn: &mut rusqlite::Connection) -> Result<()> {
    let candidates: Vec<(String, i64)> = {
        let mut stmt = conn.prepare("SELECT filepath, size FROM tracks WHERE sample_rate = 0 LIMIT 200")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
        rows.filter_map(|r| r.ok()).collect()
    };

    if candidates.is_empty() {
        return Ok(());
    }

    let mut updates: Vec<(String, Option<i32>)> = Vec::with_capacity(candidates.len());
    for (fp, size) in candidates {
        let path = std::path::Path::new(&fp);
        if !path.exists() {
            continue;
        }
        let repaired = crate::audio::decoder::probe_audio_properties(path, size.max(0) as u64)
            .and_then(|p| p.sample_rate)
            .map(|r| r as i32);
        updates.push((fp, repaired));
    }

    if !updates.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut upd = tx.prepare("UPDATE tracks SET sample_rate = ?1 WHERE filepath = ?2")?;
            for (fp, sr) in updates {
                upd.execute(rusqlite::params![sr, fp])?;
            }
        }
        tx.commit()?;
    }

    Ok(())
}

fn migrate_analysis_algo_version(conn: &mut rusqlite::Connection) -> Result<()> {
    const TARGET_ALGO_VERSION: &str = "2";
    let current = queries::get_setting(conn, "analysis_algo_version").unwrap_or(None);
    if current.as_deref() != Some(TARGET_ALGO_VERSION) {
        conn.execute(
            "UPDATE tracks SET tempo = 0.0, energy = 0.0, mood = 0.0, zcr = 0.0, spectral_flux = 0.0, hpss_ratio = 0.0",
            [],
        )?;
        queries::save_setting(conn, "analysis_algo_version", TARGET_ALGO_VERSION)?;
    }
    Ok(())
}

fn normalize_existing_db_genres(conn: &mut rusqlite::Connection) -> Result<()> {
    let mut updates: Vec<(String, String)> = Vec::new();
    {
        let mut stmt = conn.prepare("SELECT filepath, genre FROM tracks")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for r in rows {
            if let Ok((fp, genre)) = r {
                let normalized = crate::tags::format_genres_string(&genre);
                if normalized != genre {
                    updates.push((fp, normalized));
                }
            }
        }
    }

    if !updates.is_empty() {
        let tx = conn.transaction()?;
        {
            let mut upd = tx.prepare("UPDATE tracks SET genre = ?1 WHERE filepath = ?2")?;
            for (fp, normalized) in updates {
                upd.execute(rusqlite::params![normalized, fp])?;
            }
        }
        tx.commit()?;
    }

    Ok(())
}
