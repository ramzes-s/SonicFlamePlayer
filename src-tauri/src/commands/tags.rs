//! tags.rs — Tauri IPC Commands for Tag Editing & Online Cover Search

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use base64::prelude::*;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImage, RgbImage};
use lofty::file::TaggedFileExt;
use parking_lot::Mutex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;
use crate::commands::playback::AppState;
use crate::tags::{
    read_tags, save_tags, search_itunes_covers, search_itunes_track_metadata,
    search_online_track_results, OnlineCoverResult, OnlineTrackMetadata,
    OnlineTrackSearchResult, TrackTags,
};

const MAX_COVER_CACHE_ENTRIES: usize = 400;
static COVER_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn get_cover_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    COVER_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn insert_cover_cache(key: String, val: Option<String>) {
    let mut cache = get_cover_cache().lock();
    if cache.len() >= MAX_COVER_CACHE_ENTRIES && !cache.contains_key(&key) {
        cache.clear();
    }
    cache.insert(key, val);
}

fn sha256_hex_24(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let full: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    full[..24].to_string()
}

pub fn get_covers_cache_dir() -> Option<PathBuf> {
    crate::db::get_database_path()
        .ok()
        .and_then(|p| p.parent().map(|pr| pr.join("covers")))
}

fn get_artist_covers_cache_dir() -> Option<PathBuf> {
    let dir = get_covers_cache_dir()?.join("artists");
    let _ = fs::create_dir_all(&dir);
    Some(dir)
}

pub fn clear_covers_cache_dir() {
    if let Some(covers_dir) = get_covers_cache_dir() {
        let artists_dir = covers_dir.join("artists");
        if artists_dir.exists() {
            let _ = fs::remove_dir_all(&artists_dir);
        }
    }
}

pub fn invalidate_artist_collage_cache(artist_raw: &str) {
    let trimmed = artist_raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let primary = trimmed.split(&[';', ',', '/'][..]).next().unwrap_or(trimmed).trim();
    if primary.is_empty() {
        return;
    }
    if let Some(dir) = get_artist_covers_cache_dir() {
        let key = sha256_hex_24(primary.to_lowercase().as_bytes());
        let _ = fs::remove_file(dir.join(format!("{}.sig", key)));
        let _ = fs::remove_file(dir.join(format!("{}.jpg", key)));
    }
}

fn detect_image_mime(bytes: &[u8], tag_mime: Option<&str>) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        return "image/jpeg";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    if bytes.starts_with(b"GIF8") {
        return "image/gif";
    }
    if bytes.starts_with(b"BM") {
        return "image/bmp";
    }
    match tag_mime {
        Some("image/png") => "image/png",
        Some("image/webp") => "image/webp",
        Some("image/gif") => "image/gif",
        Some("image/bmp") => "image/bmp",
        _ => "image/jpeg",
    }
}

pub fn read_raw_cover_bytes(filepath: &str) -> Result<Option<(Vec<u8>, &'static str)>, ()> {
    let path = Path::new(filepath);
    if !path.exists() {
        return Err(());
    }

    // 1. Check embedded tags (lofty first, then Symphonia fallback if lofty fails on malformed frame)
    if let Ok(tagged_file) = crate::tags::probe_lofty_lenient(path) {
        let primary_pic = tagged_file
            .primary_tag()
            .and_then(|t| t.pictures().iter().find(|p| p.data().len() > 32));
        let any_pic = primary_pic.or_else(|| {
            tagged_file
                .tags()
                .iter()
                .find_map(|t| t.pictures().iter().find(|p| p.data().len() > 32))
        });
        if let Some(pic) = any_pic {
            let data = pic.data().to_vec();
            let mime = detect_image_mime(&data, pic.mime_type().map(|m| m.as_str()));
            return Ok(Some((data, mime)));
        }
    } else if let Some(fb) = crate::tags::read_symphonia_fallback_tags(path) {
        if let Some((data, mime)) = fb.cover_bytes {
            return Ok(Some((data, mime)));
        }
    }

    // 2. Check parent folder for cover image files
    if let Some(parent) = path.parent() {
        for name in &[
            "cover.jpg", "folder.jpg", "album.jpg", "front.jpg",
            "cover.png", "folder.png", "front.png", "album.png",
            "cover.webp", "folder.webp",
        ] {
            let candidate = parent.join(name);
            if candidate.exists() {
                if let Ok(bytes) = fs::read(&candidate) {
                    if bytes.len() > 32 {
                        let mime = detect_image_mime(&bytes, None);
                        return Ok(Some((bytes, mime)));
                    }
                }
            }
        }
    }

    Ok(None)
}

#[tauri::command]
pub fn get_track_tags(filepath: String) -> Result<TrackTags, String> {
    read_tags(&filepath).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_track_cover_cmd(filepath: String) -> Result<Option<String>, String> {
    {
        let cache = get_cover_cache().lock();
        if let Some(cached) = cache.get(&filepath) {
            return Ok(cached.clone());
        }
    }

    match read_raw_cover_bytes(&filepath) {
        Ok(found_opt) => {
            let found = found_opt.map(|(bytes, mime)| {
                let b64 = BASE64_STANDARD.encode(&bytes);
                format!("data:{};base64,{}", mime, b64)
            });
            insert_cover_cache(filepath, found.clone());
            Ok(found)
        }
        Err(()) => {
            // Do not cache transient file-read / probe failures as "no cover"
            Ok(None)
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ArtistCollageRequest {
    pub name: String,
    pub sample_filepaths: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ArtistCollageResponse {
    pub name: String,
    pub collage_data: Option<String>,
}

fn build_collage_canvas(images: &[DynamicImage]) -> RgbImage {
    let mut canvas = RgbImage::new(240, 240);
    match images.len() {
        0 => {}
        1 => {
            let tile = images[0].resize_to_fill(240, 240, FilterType::Triangle).to_rgb8();
            let _ = canvas.copy_from(&tile, 0, 0);
        }
        2 => {
            let left = images[0].resize_to_fill(120, 240, FilterType::Triangle).to_rgb8();
            let right = images[1].resize_to_fill(120, 240, FilterType::Triangle).to_rgb8();
            let _ = canvas.copy_from(&left, 0, 0);
            let _ = canvas.copy_from(&right, 120, 0);
        }
        3 => {
            let top = images[0].resize_to_fill(240, 120, FilterType::Triangle).to_rgb8();
            let bl = images[1].resize_to_fill(120, 120, FilterType::Triangle).to_rgb8();
            let br = images[2].resize_to_fill(120, 120, FilterType::Triangle).to_rgb8();
            let _ = canvas.copy_from(&top, 0, 0);
            let _ = canvas.copy_from(&bl, 0, 120);
            let _ = canvas.copy_from(&br, 120, 120);
        }
        _ => {
            let tl = images[0].resize_to_fill(120, 120, FilterType::Triangle).to_rgb8();
            let tr = images[1].resize_to_fill(120, 120, FilterType::Triangle).to_rgb8();
            let bl = images[2].resize_to_fill(120, 120, FilterType::Triangle).to_rgb8();
            let br = images[3].resize_to_fill(120, 120, FilterType::Triangle).to_rgb8();
            let _ = canvas.copy_from(&tl, 0, 0);
            let _ = canvas.copy_from(&tr, 120, 0);
            let _ = canvas.copy_from(&bl, 0, 120);
            let _ = canvas.copy_from(&br, 120, 120);
        }
    }
    canvas
}

fn build_or_load_artist_collage(artist_name: &str, sample_filepaths: &[String]) -> Option<String> {
    let cache_dir = get_artist_covers_cache_dir()?;
    let artist_key = sha256_hex_24(artist_name.trim().to_lowercase().as_bytes());
    let sig_input = sample_filepaths.join("|");
    let sig = sha256_hex_24(sig_input.as_bytes());

    let sig_path = cache_dir.join(format!("{}.sig", artist_key));
    let jpg_path = cache_dir.join(format!("{}.jpg", artist_key));

    // 1. Check disk cache hit
    if let Ok(saved_sig) = fs::read_to_string(&sig_path) {
        let trimmed_sig = saved_sig.trim();
        if trimmed_sig == format!("{}:empty", sig) {
            return None;
        }
        if trimmed_sig == sig && jpg_path.exists() {
            if let Ok(bytes) = fs::read(&jpg_path) {
                if !bytes.is_empty() {
                    let b64 = BASE64_STANDARD.encode(&bytes);
                    return Some(format!("data:image/jpeg;base64,{}", b64));
                }
            }
        }
    }

    // 2. Cache miss: extract up to 4 unique covers from sample_filepaths
    let mut seen_hashes: HashSet<String> = HashSet::new();
    let mut decoded_images: Vec<DynamicImage> = Vec::with_capacity(4);

    for fp in sample_filepaths {
        if decoded_images.len() >= 4 {
            break;
        }
        if let Ok(Some((raw_bytes, _))) = read_raw_cover_bytes(fp) {
            let img_hash = sha256_hex_24(&raw_bytes);
            if !seen_hashes.insert(img_hash) {
                continue;
            }
            if let Ok(dyn_img) = image::load_from_memory(&raw_bytes) {
                decoded_images.push(dyn_img);
            }
        }
    }

    if decoded_images.is_empty() {
        let _ = fs::write(&sig_path, format!("{}:empty", sig));
        let _ = fs::remove_file(&jpg_path);
        return None;
    }

    let canvas = build_collage_canvas(&decoded_images);
    let mut jpeg_bytes: Vec<u8> = Vec::new();
    {
        let mut cursor = Cursor::new(&mut jpeg_bytes);
        let mut encoder = JpegEncoder::new_with_quality(&mut cursor, 85);
        if encoder.encode_image(&canvas).is_err() {
            return None;
        }
    }

    let _ = fs::write(&jpg_path, &jpeg_bytes);
    let _ = fs::write(&sig_path, &sig);

    let b64 = BASE64_STANDARD.encode(&jpeg_bytes);
    Some(format!("data:image/jpeg;base64,{}", b64))
}

#[tauri::command]
pub async fn get_artist_collages_batch_cmd(
    requests: Vec<ArtistCollageRequest>,
) -> Result<Vec<ArtistCollageResponse>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        requests
            .into_par_iter()
            .map(|req| {
                let collage_data = build_or_load_artist_collage(&req.name, &req.sample_filepaths);
                ArtistCollageResponse {
                    name: req.name,
                    collage_data,
                }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_cover_cache_cmd() -> Result<(), String> {
    get_cover_cache().lock().clear();
    clear_covers_cache_dir();
    Ok(())
}

#[tauri::command]
pub fn save_track_tags_cmd(state: State<'_, AppState>, filepath: String, tags: TrackTags) -> Result<(), String> {
    save_tags(&filepath, &tags).map_err(|e| e.to_string())?;
    get_cover_cache().lock().remove(&filepath);

    let clean_comment: Option<String> = tags.comment.as_ref().and_then(|c| {
        let t = c.trim();
        if t.is_empty() { None } else { Some(t.to_string()) }
    });

    let normalized_genre = crate::tags::format_genres_string(&tags.genre);
    let normalized_artist = if tags.artist.trim().is_empty() { "Unknown".to_string() } else { tags.artist.trim().to_string() };
    let normalized_title = if tags.title.trim().is_empty() { "Unknown".to_string() } else { tags.title.trim().to_string() };

    // Update SQLite database entry & invalidate artist caches
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let old_artist: Option<String> = conn
        .query_row(
            "SELECT artist FROM tracks WHERE filepath = ?1",
            rusqlite::params![filepath],
            |r| r.get(0),
        )
        .ok();

    conn.execute(
        r#"
        UPDATE tracks SET
            title = ?1,
            artist = ?2,
            album = ?3,
            genre = ?4,
            year = ?5,
            track_number = ?6,
            comment = ?7
        WHERE filepath = ?8
        "#,
        rusqlite::params![
            normalized_title,
            normalized_artist,
            tags.album,
            normalized_genre,
            tags.year,
            tags.track_number,
            clean_comment,
            filepath
        ],
    ).map_err(|e| e.to_string())?;

    if let Some(ref oa) = old_artist {
        invalidate_artist_collage_cache(oa);
    }
    invalidate_artist_collage_cache(&normalized_artist);
    crate::commands::library::invalidate_artists_cache();

    Ok(())
}

#[tauri::command]
pub fn rename_track_file_cmd(
    state: State<'_, AppState>,
    filepath: String,
    new_name_without_ext: String,
) -> Result<String, String> {
    use std::fs;
    use std::path::Path;

    let src = Path::new(&filepath);
    if !src.exists() {
        return Err("Исходный файл не существует на диске".to_string());
    }

    let parent_dir = src
        .parent()
        .ok_or_else(|| "Не удалось определить родительскую директорию файла".to_string())?;

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .ok_or_else(|| "Не удалось определить расширение файла".to_string())?;

    let trimmed_name = new_name_without_ext.trim();
    if trimmed_name.is_empty() {
        return Err("Имя файла не может быть пустым".to_string());
    }

    // Check invalid characters for Windows: \ / : * ? " < > | and control chars
    let invalid_chars = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];
    for ch in trimmed_name.chars() {
        if invalid_chars.contains(&ch) || (ch as u32) < 32 {
            return Err(format!("Имя файла содержит недопустимый символ: '{}'", ch));
        }
    }

    // Prohibit directory traversal
    if trimmed_name.contains("..") {
        return Err("Имя файла не может содержать '..' переход".to_string());
    }

    // Trim trailing dots and spaces (Windows restriction)
    let sanitized_name = trimmed_name.trim_end_matches(['.', ' ']);
    if sanitized_name.is_empty() {
        return Err("Имя файла не может состоять только из точек и пробелов".to_string());
    }

    // Check Windows reserved names
    let upper = sanitized_name.to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"];
    if reserved.contains(&upper.as_str()) {
        return Err("Имя файла совпадает с зарезервированным системным именем Windows".to_string());
    }

    let target_filename = format!("{}.{}", sanitized_name, ext);
    let target_path = parent_dir.join(&target_filename);

    if target_path == src {
        // Name did not change, nothing to do
        return Ok(filepath);
    }

    if target_path.exists() {
        return Err(format!("Файл с именем '{}' уже существует в этой папке", target_filename));
    }

    // Rename file on disk safely
    fs::rename(src, &target_path).map_err(|e| format!("Ошибка переименования файла на диске: {}", e))?;

    let new_filepath_str = target_path.to_string_lossy().to_string();

    // Update SQLite database references in transaction (disable FK checks outside transaction for PK update)
    let mut conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::rename(&target_path, src);
            return Err(e.to_string());
        }
    };
    let artist_name: Option<String> = conn
        .query_row(
            "SELECT artist FROM tracks WHERE filepath = ?1",
            rusqlite::params![filepath],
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
                rusqlite::params![new_filepath_str, filepath],
            ).map_err(|e| e.to_string())?;
            tx.execute(
                "UPDATE playlist_tracks SET track_filepath = ?1 WHERE track_filepath = ?2",
                rusqlite::params![new_filepath_str, filepath],
            ).map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())
        })();
        let _ = conn.execute_batch("PRAGMA foreign_keys = ON;");
        tx_res
    })();

    if let Err(err) = db_res {
        let _ = fs::rename(&target_path, src);
        return Err(err);
    }

    state.player.update_active_filepath(&filepath, &new_filepath_str);
    if let Some(ref art) = artist_name {
        invalidate_artist_collage_cache(art);
    }
    get_cover_cache().lock().remove(&filepath);
    crate::commands::library::invalidate_artists_cache();

    Ok(new_filepath_str)
}

#[tauri::command]
pub async fn search_online_covers_cmd(query: String) -> Result<Vec<OnlineCoverResult>, String> {
    search_itunes_covers(&query).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_online_track_metadata_cmd(
    query: String,
) -> Result<Vec<OnlineTrackMetadata>, String> {
    search_itunes_track_metadata(&query).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn pick_cover_image_cmd(default_dir: Option<String>) -> Result<Option<String>, String> {
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        let mut builder = rfd::FileDialog::new()
            .set_title("Выберите файл обложки")
            .add_filter("Изображения (*.jpg, *.png, *.webp, *.jpeg, *.bmp)", &["jpg", "jpeg", "png", "webp", "bmp"]);

        if let Some(ref dir) = default_dir {
            let p = std::path::Path::new(dir);
            if p.is_dir() {
                builder = builder.set_directory(p);
            } else if let Some(parent) = p.parent() {
                if parent.is_dir() {
                    builder = builder.set_directory(parent);
                }
            }
        }

        builder.pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;

    if let Some(file_path) = chosen {
        let bytes = std::fs::read(&file_path).map_err(|e| e.to_string())?;
        let ext = file_path.extension().and_then(|e| e.to_str()).unwrap_or("jpeg").to_lowercase();
        let mime = match ext.as_str() {
            "png" => "image/png",
            "webp" => "image/webp",
            "bmp" => "image/bmp",
            _ => "image/jpeg",
        };
        let b64 = base64::prelude::BASE64_STANDARD.encode(&bytes);
        Ok(Some(format!("data:{};base64,{}", mime, b64)))
    } else {
        Ok(None)
    }
}

#[tauri::command]
pub async fn search_online_track_matches_cmd(
    artist: String,
    title: String,
    album: Option<String>,
    duration: String,
) -> Result<Vec<OnlineTrackSearchResult>, String> {
    search_online_track_results(&artist, &title, album.as_deref().unwrap_or(""), &duration)
        .await
        .map_err(|e| e.to_string())
}
