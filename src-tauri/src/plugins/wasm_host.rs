//! wasm_host.rs — Sandboxed WebAssembly (`wasmi`) Execution Host for `.sfp` Plugins
//!
//! ABI between Host (SonicFlame Player) and Guest (`.wasm` plugin inside `.sfp`):
//! - Guest exports:
//!   - `memory`: linear WebAssembly memory
//!   - `plugin_alloc(size: i32) -> i32`
//!   - `plugin_free(ptr: i32, size: i32)`
//!   - `plugin_call(action_ptr: i32, action_len: i32, payload_ptr: i32, payload_len: i32) -> i64`
//!     returns `(ptr << 32) | len` pointing to UTF-8 JSON result in guest memory.
//! - Host imports (module `"env"`):
//!   - `host_request(req_ptr: i32, req_len: i32) -> i64`
//!     accepts UTF-8 JSON command `{ "op": "...", ... }`, checks plugin permissions,
//!     and writes UTF-8 JSON response via `plugin_alloc`, returning `(ptr << 32) | len`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::probe::Probe;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use wasmi::{Caller, Config, Engine, Linker, Module, Store};

use crate::audio::AudioPlayer;
use crate::commands::library::invalidate_artists_cache;
use crate::db::{queries, DbPool};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

static PREVIEW_PLAYER: OnceLock<Mutex<Option<Arc<AudioPlayer>>>> = OnceLock::new();
static PREVIEW_OUTPUT_DEVICE: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static WASM_ENGINE: OnceLock<Engine> = OnceLock::new();
static PLUGIN_HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn get_wasm_engine() -> &'static Engine {
    WASM_ENGINE.get_or_init(|| {
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        Engine::new(&cfg)
    })
}

fn get_plugin_http_client() -> Result<&'static reqwest::Client, String> {
    if let Some(c) = PLUGIN_HTTP_CLIENT.get() {
        return Ok(c);
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;
    let _ = PLUGIN_HTTP_CLIENT.set(client);
    Ok(PLUGIN_HTTP_CLIENT.get().expect("client initialized"))
}

fn is_forbidden_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64)
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

fn validate_external_http_url(raw_url: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(raw_url.trim())
        .map_err(|e| format!("Invalid URL: {}", e))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http/https URLs are allowed".into());
    }
    let Some(host) = parsed.host_str() else {
        return Err("URL has no host".into());
    };
    let host_low = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host_low == "localhost"
        || host_low.ends_with(".localhost")
        || host_low.ends_with(".local")
        || host_low.ends_with(".internal")
    {
        return Err("Access to local network hosts is forbidden".into());
    }
    if let Ok(ip) = host_low.parse::<std::net::IpAddr>() {
        if is_forbidden_ip(ip) {
            return Err("Access to private or loopback IP is forbidden".into());
        }
    }
    Ok(())
}

fn is_path_within_dir(target: &Path, root_dir: &Path) -> bool {
    let Ok(canon_root) = root_dir.canonicalize() else {
        return false;
    };
    if let Ok(canon_target) = target.canonicalize() {
        return canon_target.starts_with(&canon_root);
    }
    // Target does not exist yet: ensure no '..' components and nearest existing ancestor is inside root_dir
    if target
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    let mut cur = target.parent();
    while let Some(p) = cur {
        if p.exists() {
            if let Ok(canon_parent) = p.canonicalize() {
                return canon_parent.starts_with(&canon_root);
            }
            return false;
        }
        cur = p.parent();
    }
    false
}

fn is_path_allowed_for_plugin_fs(db: &DbPool, plugin_name: &str, target: &Path) -> bool {
    let temp_dir = get_plugin_temp_dir(plugin_name);
    if is_path_within_dir(target, &temp_dir) {
        return true;
    }
    if let Ok(conn) = db.get() {
        if let Ok(Some(lib_root)) = queries::get_setting(&conn, "library_folder") {
            let trimmed = lib_root.trim();
            if !trimmed.is_empty() && is_path_within_dir(target, Path::new(trimmed)) {
                return true;
            }
        }
    }
    false
}

fn get_or_init_preview_player() -> Result<Arc<AudioPlayer>, String> {
    let lock = PREVIEW_PLAYER.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().map_err(|e| e.to_string())?;
    if let Some(ref p) = *guard {
        return Ok(p.clone());
    }
    let player = Arc::new(AudioPlayer::new().map_err(|e| format!("Audio init error: {}", e))?);
    if let Some(dev_lock) = PREVIEW_OUTPUT_DEVICE.get() {
        if let Ok(dev_guard) = dev_lock.lock() {
            player.set_output_device(dev_guard.clone());
        }
    }
    *guard = Some(player.clone());
    Ok(player)
}

/// Syncs user-selected output device to plugin preview player (if initialized or on future init).
pub fn sync_preview_output_device(device_id: Option<String>) {
    let dev_lock = PREVIEW_OUTPUT_DEVICE.get_or_init(|| Mutex::new(None));
    if let Ok(mut dev_guard) = dev_lock.lock() {
        *dev_guard = device_id.clone();
    }
    if let Some(lock) = PREVIEW_PLAYER.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(ref p) = *guard {
                p.set_output_device(device_id);
            }
        }
    }
}

/// Stops any active sandboxed plugin audio preview playback.
pub fn stop_plugin_preview() {
    if let Some(lock) = PREVIEW_PLAYER.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(ref p) = *guard {
                let _ = p.stop();
            }
        }
    }
}

const MAX_WASM_FUEL: u64 = 25_000_000_000;

struct HostState {
    plugin_name: String,
    permissions: HashSet<String>,
    secrets: HashMap<String, String>,
    db: DbPool,
    app: AppHandle,
}

#[derive(Deserialize)]
pub struct TrackLookupItem {
    pub id: String,
    pub artist: String,
    pub title: String,
}

fn normalize_match_text(input: &str) -> String {
    let lower = input.to_lowercase().replace('ё', "е");
    let mut out = String::with_capacity(lower.len());
    let mut last_space = true;
    for ch in lower.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    out.trim().to_string()
}

fn strip_feat_brackets(input: &str) -> String {
    let lower = input.to_lowercase();
    let mut result = lower.as_str();
    for marker in ["(feat.", "(feat ", "(ft.", "(ft ", "[feat.", "[ft."] {
        if let Some(pos) = result.find(marker) {
            result = result[..pos].trim();
        }
    }
    normalize_match_text(result)
}

fn split_artists_normalized(input: &str) -> Vec<String> {
    let lower = input
        .to_lowercase()
        .replace(" feat. ", ",")
        .replace(" feat ", ",")
        .replace(" ft. ", ",")
        .replace(" ft ", ",")
        .replace(" × ", ",")
        .replace(" x ", ",");
    let mut parts: Vec<String> = lower
        .split(&[',', ';', '&', '/'][..])
        .map(normalize_match_text)
        .filter(|s| s.chars().count() >= 2)
        .collect();
    let whole = normalize_match_text(input);
    if !whole.is_empty() && !parts.contains(&whole) {
        parts.insert(0, whole);
    }
    parts
}

pub fn find_library_track_matches(
    conn: &rusqlite::Connection,
    items: &[TrackLookupItem],
) -> Result<(Vec<String>, Vec<serde_json::Value>), String> {
    struct DbTrackEntry {
        norm_artist: String,
        artist_parts: Vec<String>,
        format: String,
        is_lossless: bool,
        bitrate: i64,
    }

    if items.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }

    let mut stmt = conn
        .prepare_cached(
            "SELECT COALESCE(artist, ''), COALESCE(title, ''), filepath, COALESCE(bitrate, 0), COALESCE(is_lossless, 0)
             FROM tracks",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)? != 0,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut by_title: HashMap<String, Vec<DbTrackEntry>> = HashMap::new();
    for row_res in rows {
        let Ok((artist, title, fp, br, lossless)) = row_res else { continue };
        let norm_t = normalize_match_text(&title);
        if norm_t.is_empty() {
            continue;
        }
        let norm_a = normalize_match_text(&artist);
        let a_parts = split_artists_normalized(&artist);
        let ext = Path::new(&fp)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .trim()
            .to_uppercase();
        let is_lossless = lossless || matches!(ext.as_str(), "FLAC" | "WAV" | "ALAC" | "APE" | "WV");
        let fmt = if ext.is_empty() {
            if is_lossless { "FLAC".to_string() } else { "AUDIO".to_string() }
        } else {
            ext
        };

        let clean_t = strip_feat_brackets(&title);
        by_title.entry(norm_t.clone()).or_default().push(DbTrackEntry {
            norm_artist: norm_a.clone(),
            artist_parts: a_parts.clone(),
            format: fmt.clone(),
            is_lossless,
            bitrate: br,
        });
        if !clean_t.is_empty() && clean_t != norm_t {
            by_title.entry(clean_t).or_default().push(DbTrackEntry {
                norm_artist: norm_a,
                artist_parts: a_parts,
                format: fmt,
                is_lossless,
                bitrate: br,
            });
        }
    }

    let mut matched_ids = Vec::new();
    let mut matches = Vec::new();
    for item in items {
        let q_title = normalize_match_text(&item.title);
        let q_clean_title = strip_feat_brackets(&item.title);
        let q_artist = normalize_match_text(&item.artist);
        let q_artist_parts = split_artists_normalized(&item.artist);

        let candidates = by_title
            .get(&q_title)
            .or_else(|| {
                if !q_clean_title.is_empty() && q_clean_title != q_title {
                    by_title.get(&q_clean_title)
                } else {
                    None
                }
            });

        let Some(cands) = candidates else { continue };

        let mut formats: Vec<(bool, String, i64)> = Vec::new();
        let mut best_bitrate = 0i64;
        let mut any_lossless = false;

        for c in cands {
            let artist_matches = (!q_artist.is_empty() && c.norm_artist == q_artist)
                || q_artist_parts
                    .iter()
                    .any(|qp| c.artist_parts.iter().any(|cp| cp == qp));
            if !artist_matches {
                continue;
            }
            if !formats.iter().any(|(_, f, _)| f == &c.format) {
                formats.push((c.is_lossless, c.format.clone(), c.bitrate));
            }
            if c.bitrate > best_bitrate {
                best_bitrate = c.bitrate;
            }
            if c.is_lossless {
                any_lossless = true;
            }
        }

        if !formats.is_empty() {
            // Sort lossless formats first so the best quality format stands out immediately
            formats.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.2.cmp(&a.2)));
            let fmt_labels: Vec<String> = formats.iter().map(|(_, f, _)| f.clone()).collect();
            matched_ids.push(item.id.clone());
            matches.push(serde_json::json!({
                "id": item.id,
                "format": fmt_labels.join(" / "),
                "is_lossless": any_lossless,
                "bitrate": best_bitrate
            }));
        }
    }

    Ok((matched_ids, matches))
}

#[derive(Deserialize)]
struct HostOpRequest {
    op: String,
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    key: String,
    #[serde(default)]
    value: String,
    #[serde(default)]
    filepath: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    filename_hint: String,
    #[serde(default)]
    ffmpeg_remux_flac: bool,
    #[serde(default)]
    temp_path: String,
    #[serde(default)]
    dest_path: String,
    #[serde(default)]
    dest_dir: String,
    #[serde(default)]
    auto_rename: bool,
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    genre: String,
    #[serde(default)]
    year: Option<u32>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    start_dir: Option<String>,
    #[serde(default)]
    command: String,
    #[serde(default)]
    position_ms: Option<u64>,
    #[serde(default)]
    items: Vec<TrackLookupItem>,
    #[serde(default)]
    video_id: String,
    #[serde(default)]
    prefer_opus: bool,
}

#[derive(Serialize)]
pub struct HostTrackRow {
    pub filepath: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration: f64,
    pub bitrate: i64,
    pub year: Option<i64>,
    pub play_count: i64,
    pub is_favorite: bool,
    pub tempo: Option<f64>,
    pub energy: Option<f64>,
    pub mood_score: Option<f64>,
}

pub fn query_host_tracks(conn: &rusqlite::Connection) -> Result<Vec<HostTrackRow>, String> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT filepath, title, artist, album, genre,
                    COALESCE(duration, 0),
                    COALESCE(bitrate, 0),
                    year,
                    COALESCE(play_count, 0),
                    COALESCE(is_favorite, 0),
                    COALESCE(tempo, 0.0),
                    COALESCE(energy, 0.0),
                    COALESCE(mood, 0.0)
             FROM tracks",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            let t: f64 = row.get(10)?;
            let e: f64 = row.get(11)?;
            let m: f64 = row.get(12)?;
            let analyzed = t > 0.0 || e > 0.0;
            Ok(HostTrackRow {
                filepath: row.get(0)?,
                title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                artist: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                album: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                genre: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                duration: row.get(5)?,
                bitrate: row.get(6)?,
                year: row.get(7)?,
                play_count: row.get(8)?,
                is_favorite: row.get::<_, i64>(9)? != 0,
                tempo: if t > 0.0 { Some(t) } else { None },
                energy: if analyzed { Some(e) } else { None },
                mood_score: if analyzed { Some(m) } else { None },
            })
        })
        .map_err(|e| e.to_string())?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| e.to_string())?);
    }
    Ok(list)
}

pub fn compute_tracks_fingerprint(conn: &rusqlite::Connection) -> Result<String, String> {
    conn.query_row(
        "SELECT COUNT(*),
                COALESCE(SUM(mtime), 0),
                COALESCE(SUM(play_count), 0),
                COALESCE(SUM(is_favorite), 0),
                COALESCE(MAX(date_added), 0),
                COALESCE(SUM(CASE WHEN tempo > 0 OR energy > 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(LENGTH(title) + LENGTH(artist) + LENGTH(album) + LENGTH(genre) + COALESCE(year, 0) + COALESCE(bitrate, 0)), 0)
         FROM tracks",
        [],
        |r| {
            Ok(format!(
                "{}:{}:{}:{}:{}:{}:{}",
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        },
    )
    .map_err(|e| e.to_string())
}

fn pack_ptr_len(ptr: i32, len: i32) -> i64 {
    (((ptr as u32) as u64) << 32 | ((len as u32) as u64)) as i64
}

fn unpack_ptr_len(packed: i64) -> (usize, usize) {
    let u = packed as u64;
    let ptr = (u >> 32) as u32 as usize;
    let len = (u & 0xFFFF_FFFF) as u32 as usize;
    (ptr, len)
}

fn resolve_secret_placeholders(input: &str, secrets: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in secrets {
        let placeholder = format!("{{{{secret:{}}}}}", k);
        if out.contains(&placeholder) {
            out = out.replace(&placeholder, v);
        }
    }
    out
}

fn sniff_audio_header(header: &[u8]) -> Option<(&'static str, &'static str)> {
    if header.len() >= 4 && &header[0..4] == b"fLaC" {
        return Some(("flac", "flac"));
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WAVE" {
        return Some(("wav", "wav"));
    }
    if header.len() >= 4 && &header[0..4] == b"OggS" {
        return Some(("ogg", "ogg"));
    }
    if header.len() >= 8 && &header[4..8] == b"ftyp" {
        return Some(("m4a", "mp4"));
    }
    if header.len() >= 3 && &header[0..3] == b"ID3" {
        return Some(("mp3", "mp3"));
    }
    if header.len() >= 2 && header[0] == 0xFF && (header[1] & 0xE0) == 0xE0 && (header[1] & 0x06) != 0x00 {
        return Some(("mp3", "mp3"));
    }
    None
}

fn detect_real_audio_format(
    path: &Path,
    stream_props: Option<crate::audio::decoder::AudioStreamProperties>,
) -> (&'static str, &'static str) {
    if let Some(probe) = Probe::open(path).ok().and_then(|p| p.guess_file_type().ok()) {
        match probe.file_type() {
            Some(FileType::Flac) => return ("flac", "flac"),
            Some(FileType::Mpeg) => return ("mp3", "mp3"),
            Some(FileType::Wav) => return ("wav", "wav"),
            Some(FileType::Opus) => return ("opus", "opus"),
            Some(FileType::Vorbis) | Some(FileType::Speex) => {
                return ("ogg", "ogg")
            }
            Some(FileType::Mp4) => {
                if stream_props.map(|sp| sp.codec == "alac").unwrap_or(false) {
                    return ("m4a", "alac");
                }
                return ("m4a", "mp4");
            }
            _ => {}
        }
    }

    if let Some(sp) = stream_props {
        match sp.codec {
            "flac" => return ("flac", "flac"),
            "mp3" => return ("mp3", "mp3"),
            "alac" => return ("m4a", "alac"),
            "mp4" => return ("m4a", "mp4"),
            "ogg" => return ("ogg", "ogg"),
            "wav" => return ("wav", "wav"),
            _ => {}
        }
    }

    if let Ok(mut f) = std::fs::File::open(path) {
        use std::io::Read as _;
        let mut hdr = [0u8; 32];
        if let Ok(n) = f.read(&mut hdr) {
            if let Some(found) = sniff_audio_header(&hdr[..n]) {
                return found;
            }
        }
    }

    ("audio", "audio")
}

fn replace_path_extension(path: &Path, real_ext: &str) -> PathBuf {
    if real_ext.is_empty() || real_ext == "audio" {
        return path.to_path_buf();
    }
    let already_matches = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(real_ext))
        .unwrap_or(false);
    if already_matches {
        path.to_path_buf()
    } else {
        path.with_extension(real_ext)
    }
}

fn clean_googlevideo_url(raw: &str) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(raw) else {
        return raw.to_string();
    };
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "range" && k != "rn" && k != "rbuf")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in kept {
            qp.append_pair(&k, &v);
        }
    }
    parsed.to_string()
}

fn resolve_yt_audio_via_webview(
    app: &AppHandle,
    video_id: &str,
    prefer_opus: bool,
) -> Result<(String, String, bool), String> {
    #[derive(Deserialize)]
    struct CapturePayload {
        url: String,
        ua: String,
        is_opus: bool,
    }

    let watch_url_str = format!("https://www.youtube.com/watch?v={}", video_id);
    let target_url: tauri::Url = watch_url_str
        .parse()
        .map_err(|e| format!("Invalid YouTube URL: {}", e))?;

    let (tx, rx) = std::sync::mpsc::channel::<CapturePayload>();
    let tx = Arc::new(Mutex::new(Some(tx)));

    let prefer_js = if prefer_opus { "true" } else { "false" };
    let init_script = format!(
        r#"(function() {{
  if (window.__sfpYtHooked) return;
  window.__sfpYtHooked = true;
  const PREFER_OPUS = {prefer_js};
  let sent = false;
  let fallback = null;
  let fallbackTimer = null;

  function muteAll() {{
    try {{
      document.querySelectorAll('video, audio').forEach(function(el) {{
        el.muted = true;
        el.volume = 0;
        if (el.paused && el.readyState >= 2) {{
          el.play().catch(function(){{}});
        }}
      }});
    }} catch (e) {{}}
  }}

  function sendResult(item) {{
    if (sent || !item) return;
    sent = true;
    if (fallbackTimer) {{ clearTimeout(fallbackTimer); fallbackTimer = null; }}
    try {{
      document.querySelectorAll('video, audio').forEach(function(el) {{
        try {{ el.pause(); el.src = ''; }} catch (e) {{}}
      }});
    }} catch (e) {{}}
    location.href = 'https://sfp-yt-capture.invalid/?data=' + encodeURIComponent(JSON.stringify(item));
  }}

  function inspectUrl(raw) {{
    if (sent || typeof raw !== 'string') return;
    if (!raw.includes('googlevideo.com/videoplayback')) return;
    if (!raw.includes('mime=audio%2F') && !raw.includes('mime=audio/')) return;
    if (raw.includes('&oad=') || raw.includes('?oad=')) return;
    try {{
      if (document.querySelector('.ad-showing')) return;
    }} catch (e) {{}}

    const isOpus = raw.includes('audio%2Fwebm') || raw.includes('audio/webm') || raw.includes('itag=251') || raw.includes('itag=250') || raw.includes('itag=249');
    const item = {{ url: raw, ua: navigator.userAgent || '', is_opus: isOpus }};
    if ((PREFER_OPUS && isOpus) || (!PREFER_OPUS && !isOpus)) {{
      sendResult(item);
    }} else if (!fallback) {{
      fallback = item;
      fallbackTimer = setTimeout(function() {{
        sendResult(fallback);
      }}, 1200);
    }}
  }}

  try {{
    const origFetch = window.fetch;
    if (typeof origFetch === 'function') {{
      window.fetch = function(input) {{
        try {{
          const u = typeof input === 'string' ? input : (input && input.url);
          inspectUrl(u);
        }} catch (e) {{}}
        return origFetch.apply(this, arguments);
      }};
    }}
  }} catch (e) {{}}

  try {{
    const origOpen = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function(method, url) {{
      try {{ inspectUrl(url); }} catch (e) {{}}
      return origOpen.apply(this, arguments);
    }};
  }} catch (e) {{}}

  setInterval(function() {{
    muteAll();
    if (sent) return;
    try {{
      const entries = performance.getEntriesByType('resource');
      for (let i = 0; i < entries.length; i++) {{
        inspectUrl(entries[i].name);
      }}
    }} catch (e) {{}}
  }}, 200);
}})();"#,
        prefer_js = prefer_js
    );

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let label = format!("ytm-res-{}", ts);

    let nav_tx = tx.clone();
    let win = tauri::WebviewWindowBuilder::new(
        app,
        &label,
        tauri::WebviewUrl::External(target_url),
    )
    .title("YouTube Music Stream Resolver")
    .inner_size(800.0, 600.0)
    .visible(false)
    .skip_taskbar(true)
    .initialization_script(&init_script)
    .on_navigation(move |nav_url| {
        if nav_url.host_str() == Some("sfp-yt-capture.invalid") {
            if let Some((_, data)) = nav_url.query_pairs().find(|(k, _)| k == "data") {
                if let Ok(parsed) = serde_json::from_str::<CapturePayload>(&data) {
                    if let Ok(mut guard) = nav_tx.lock() {
                        if let Some(sender) = guard.take() {
                            let _ = sender.send(parsed);
                        }
                    }
                }
            }
            return false;
        }
        true
    })
    .build()
    .map_err(|e| format!("Failed to launch WebView2 resolver: {}", e))?;

    let recv_res = rx.recv_timeout(std::time::Duration::from_secs(22));
    let _ = win.close();

    let payload = recv_res.map_err(|_| {
        "Таймаут получения аудиопотока через встроенный WebView2 (22с)".to_string()
    })?;

    let clean_url = clean_googlevideo_url(&payload.url);
    Ok((clean_url, payload.ua, payload.is_opus))
}

fn handle_host_op(state: &HostState, raw_req: &str) -> Result<String, String> {
    let req: HostOpRequest =
        serde_json::from_str(raw_req).map_err(|e| format!("Invalid host_request JSON: {}", e))?;

    match req.op.as_str() {
        "db_query_tracks" => {
            if !state.permissions.contains("db:read") {
                return Err("Permission denied: db:read".into());
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let list = query_host_tracks(&conn)?;
            serde_json::to_string(&list).map_err(|e| e.to_string())
        }

        "db_fingerprint" => {
            if !state.permissions.contains("db:read") {
                return Err("Permission denied: db:read".into());
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let fp = compute_tracks_fingerprint(&conn)?;
            serde_json::to_string(&serde_json::json!({ "fingerprint": fp }))
                .map_err(|e| e.to_string())
        }

        "fs_file_sizes" => {
            if !state.permissions.contains("fs:stat") {
                return Err("Permission denied: fs:stat".into());
            }
            let sizes: Vec<u64> = req
                .paths
                .iter()
                .map(|p| {
                    let path = Path::new(p);
                    if is_path_allowed_for_plugin_fs(&state.db, &state.plugin_name, path) {
                        std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
                    } else {
                        0
                    }
                })
                .collect();
            serde_json::to_string(&sizes).map_err(|e| e.to_string())
        }

        "storage_get" => {
            if !state.permissions.contains("storage:plugin") {
                return Err("Permission denied: storage:plugin".into());
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let scoped_key = format!("plugin_data::{}::{}", state.plugin_name, req.key);
            let val = queries::get_setting(&conn, &scoped_key).map_err(|e| e.to_string())?;
            serde_json::to_string(&serde_json::json!({ "value": val }))
                .map_err(|e| e.to_string())
        }

        "storage_set" => {
            if !state.permissions.contains("storage:plugin") {
                return Err("Permission denied: storage:plugin".into());
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let scoped_key = format!("plugin_data::{}::{}", state.plugin_name, req.key);
            queries::save_setting(&conn, &scoped_key, &req.value).map_err(|e| e.to_string())?;
            Ok("{\"ok\":true}".to_string())
        }

        "trash_delete" => {
            if !state.permissions.contains("trash:delete") {
                return Err("Permission denied: trash:delete".into());
            }
            let p = Path::new(&req.filepath);
            if p.exists() {
                trash::delete(p).map_err(|e| e.to_string())?;
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let artist_name: Option<String> = conn
                .query_row(
                    "SELECT artist FROM tracks WHERE filepath = ?1",
                    rusqlite::params![req.filepath],
                    |r| r.get(0),
                )
                .ok();
            conn.execute(
                "DELETE FROM tracks WHERE filepath = ?1",
                rusqlite::params![req.filepath],
            )
            .map_err(|e| e.to_string())?;
            let _ = conn.execute(
                "DELETE FROM playlist_tracks WHERE track_filepath = ?1",
                rusqlite::params![req.filepath],
            );
            if let Some(ref art) = artist_name {
                crate::commands::tags::invalidate_artist_collage_cache(art);
            }
            invalidate_artists_cache();

            let _ = state.app.emit(
                "track-deleted",
                serde_json::json!({ "filePath": req.filepath }),
            );
            Ok("{\"ok\":true}".to_string())
        }

        "http_request" => {
            if !state.permissions.contains("net:http") {
                return Err("Permission denied: net:http".into());
            }
            let resolved_url = resolve_secret_placeholders(&req.url, &state.secrets);
            validate_external_http_url(&resolved_url)?;
            let method_str = if req.method.is_empty() {
                "GET".to_string()
            } else {
                req.method.to_uppercase()
            };
            let resolved_headers: Vec<(String, String)> = req
                .headers
                .into_iter()
                .map(|(k, v)| (k, resolve_secret_placeholders(&v, &state.secrets)))
                .collect();
            let resolved_body = req
                .body
                .map(|b| resolve_secret_placeholders(&b, &state.secrets));

            let client = get_plugin_http_client()?.clone();
            let resp = tauri::async_runtime::block_on(async move {
                let method = reqwest::Method::from_bytes(method_str.as_bytes())
                    .map_err(|e| e.to_string())?;
                let mut builder = client
                    .request(method, &resolved_url)
                    .timeout(std::time::Duration::from_secs(20));
                for (k, v) in resolved_headers {
                    builder = builder.header(&k, &v);
                }
                if let Some(b) = resolved_body {
                    builder = builder.body(b);
                }
                let res = builder.send().await.map_err(|e| e.to_string())?;
                let status = res.status().as_u16();
                let text = res.text().await.map_err(|e| e.to_string())?;
                Ok::<_, String>((status, text))
            })?;

            serde_json::to_string(&serde_json::json!({
                "status": resp.0,
                "body": resp.1
            }))
            .map_err(|e| e.to_string())
        }

        "webview_resolve_yt_audio" => {
            if !state.permissions.contains("net:http") {
                return Err("Permission denied: net:http".into());
            }
            let vid = req.video_id.trim();
            if vid.is_empty()
                || !vid
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err("Invalid video_id".into());
            }
            let (url, user_agent, is_opus) =
                resolve_yt_audio_via_webview(&state.app, vid, req.prefer_opus)?;
            serde_json::to_string(&serde_json::json!({
                "url": url,
                "user_agent": user_agent,
                "is_opus": is_opus
            }))
            .map_err(|e| e.to_string())
        }

        "now_unix_secs" => {
            let secs = chrono::Utc::now().timestamp();
            serde_json::to_string(&serde_json::json!({ "secs": secs }))
                .map_err(|e| e.to_string())
        }

        "library_get_default_folder" => {
            if !state.permissions.contains("db:read") {
                return Err("Permission denied: db:read".into());
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let configured_folder = queries::get_setting(&conn, "library_folder")
                .ok()
                .flatten()
                .filter(|f| !f.trim().is_empty() && Path::new(f).exists());
            let configured = configured_folder.is_some();
            let folder = configured_folder.unwrap_or_else(|| {
                dirs::audio_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .to_string_lossy()
                    .to_string()
            });
            serde_json::to_string(&serde_json::json!({
                "path": folder,
                "configured": configured
            }))
            .map_err(|e| e.to_string())
        }

        "fs_move_track" => {
            if !state.permissions.contains("fs:write_library") {
                return Err("Permission denied: fs:write_library".into());
            }
            let mut conn = state.db.get().map_err(|e| e.to_string())?;
            let player_ref = state
                .app
                .try_state::<crate::commands::playback::AppState>()
                .map(|st| st.player.clone());
            let new_path = crate::commands::library::move_track_in_library(
                &mut conn,
                player_ref.as_deref(),
                &req.filepath,
                &req.dest_dir,
                true,
                req.auto_rename,
            )?;
            let _ = state.app.emit(
                "track-moved",
                serde_json::json!({
                    "oldPath": req.filepath,
                    "newPath": new_path
                }),
            );
            let _ = state.app.emit("library-changed", ());
            serde_json::to_string(&serde_json::json!({
                "old_path": req.filepath,
                "new_path": new_path
            }))
            .map_err(|e| e.to_string())
        }

        "library_has_tracks" => {
            if !state.permissions.contains("db:read") {
                return Err("Permission denied: db:read".into());
            }
            let conn = state.db.get().map_err(|e| e.to_string())?;
            let (matched_ids, matches) = find_library_track_matches(&conn, &req.items)?;
            serde_json::to_string(&serde_json::json!({
                "ids": matched_ids,
                "matches": matches
            }))
            .map_err(|e| e.to_string())
        }

        "fs_temp_download" => {
            if !state.permissions.contains("net:http") {
                return Err("Permission denied: net:http".into());
            }
            let temp_dir = get_plugin_temp_dir(&state.plugin_name);
            std::fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;

            let safe_name = sanitize_filename_segment(&req.filename_hint);
            if safe_name.is_empty() {
                return Err("Invalid filename_hint".into());
            }
            let mut out_path = temp_dir.join(&safe_name);
            let raw_tmp = temp_dir.join(format!("{}.raw", safe_name));
            let _ = std::fs::remove_file(&out_path);
            let _ = std::fs::remove_file(&raw_tmp);

            let resolved_url = resolve_secret_placeholders(&req.url, &state.secrets);
            validate_external_http_url(&resolved_url)?;
            let resolved_headers: Vec<(String, String)> = req
                .headers
                .into_iter()
                .map(|(k, v)| (k, resolve_secret_placeholders(&v, &state.secrets)))
                .collect();

            let client = get_plugin_http_client()?.clone();
            let bytes = tauri::async_runtime::block_on(async move {
                let mut builder = client.get(&resolved_url);
                for (k, v) in resolved_headers {
                    builder = builder.header(&k, &v);
                }
                let res = builder.send().await.map_err(|e| e.to_string())?;
                if !res.status().is_success() {
                    return Err(format!("HTTP {}", res.status().as_u16()));
                }
                res.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string())
            })?;

            if bytes.is_empty() {
                return Err("Downloaded empty file".into());
            }

            let is_mp4 = bytes.len() >= 8 && &bytes[4..8] == b"ftyp";
            let is_flac = bytes.len() >= 4 && &bytes[0..4] == b"fLaC";

            if crate::plugins::webm_opus::is_webm_bytes(&bytes) {
                let ogg_bytes = crate::plugins::webm_opus::remux_webm_to_ogg_opus(&bytes)?;
                out_path = replace_path_extension(&out_path, "opus");
                std::fs::write(&out_path, &ogg_bytes).map_err(|e| e.to_string())?;
            } else if req.ffmpeg_remux_flac && is_mp4 && !is_flac {
                std::fs::write(&raw_tmp, &bytes).map_err(|e| e.to_string())?;
                let remux_target = replace_path_extension(&out_path, "flac");
                let mut cmd = std::process::Command::new("ffmpeg");
                #[cfg(target_os = "windows")]
                cmd.creation_flags(CREATE_NO_WINDOW);
                let status = cmd
                    .args([
                        "-y",
                        "-i",
                        &raw_tmp.to_string_lossy(),
                        "-c:a",
                        "copy",
                        &remux_target.to_string_lossy(),
                    ])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
                let remux_header_ok = std::fs::read(&remux_target)
                    .map(|b| b.len() >= 4 && &b[0..4] == b"fLaC")
                    .unwrap_or(false);
                let remux_ok = status.map(|s| s.success()).unwrap_or(false) && remux_header_ok;
                if remux_ok {
                    let _ = std::fs::remove_file(&raw_tmp);
                    out_path = remux_target;
                } else {
                    let _ = std::fs::remove_file(&remux_target);
                    out_path = replace_path_extension(&out_path, "m4a");
                    let _ = std::fs::rename(&raw_tmp, &out_path);
                }
            } else {
                std::fs::write(&out_path, &bytes).map_err(|e| e.to_string())?;
            }

            let size_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
            if size_bytes == 0 {
                let _ = std::fs::remove_file(&out_path);
                return Err("Downloaded file is empty".into());
            }

            let stream_props = crate::audio::decoder::probe_audio_properties(&out_path, size_bytes);
            let (real_ext, real_codec) = detect_real_audio_format(&out_path, stream_props);
            let normalized_path = replace_path_extension(&out_path, real_ext);
            if normalized_path != out_path {
                let _ = std::fs::remove_file(&normalized_path);
                std::fs::rename(&out_path, &normalized_path).map_err(|e| e.to_string())?;
                out_path = normalized_path;
            }

            let (mut duration_secs, mut bitrate_kbps, mut sample_rate, bit_depth, codec) =
                match crate::tags::probe_lofty_lenient(&out_path) {
                    Ok(tagged) => {
                        let props = tagged.properties();
                        let codec_str = if real_codec != "audio" {
                            real_codec
                        } else {
                            match tagged.file_type() {
                                FileType::Flac => "flac",
                                FileType::Mpeg => "mp3",
                                FileType::Mp4 => "mp4",
                                FileType::Opus => "opus",
                                FileType::Wav => "wav",
                                _ => "audio",
                            }
                        };
                        (
                            props.duration().as_secs_f64(),
                            props.audio_bitrate().filter(|&b| b > 0),
                            props.sample_rate().filter(|&r| r > 0),
                            props.bit_depth(),
                            codec_str.to_string(),
                        )
                    }
                    Err(_) => (0.0, None, None, None, real_codec.to_string()),
                };
            if sample_rate.is_none() || bitrate_kbps.is_none() || duration_secs <= 0.1 {
                if let Some(sp) = stream_props {
                    if sample_rate.is_none() {
                        sample_rate = sp.sample_rate;
                    }
                    if bitrate_kbps.is_none() {
                        bitrate_kbps = sp.bitrate_kbps;
                    }
                    if duration_secs <= 0.1 && sp.duration_secs > 0.0 {
                        duration_secs = sp.duration_secs;
                    }
                }
            }

            serde_json::to_string(&serde_json::json!({
                "path": out_path.to_string_lossy().to_string(),
                "size_bytes": size_bytes,
                "duration_secs": duration_secs,
                "bitrate_kbps": bitrate_kbps,
                "sample_rate": sample_rate,
                "bit_depth": bit_depth,
                "codec": codec
            }))
            .map_err(|e| e.to_string())
        }

        "fs_delete_temp" => {
            if !state.permissions.contains("net:http") && !state.permissions.contains("storage:plugin") {
                return Err("Permission denied: net:http or storage:plugin".into());
            }
            let temp_dir = get_plugin_temp_dir(&state.plugin_name);
            if req.filepath.trim().is_empty() {
                if temp_dir.exists() {
                    let _ = std::fs::remove_dir_all(&temp_dir);
                }
            } else {
                let target = Path::new(&req.filepath);
                if target.exists() && is_inside_temp_dir(target, &temp_dir) {
                    let _ = std::fs::remove_file(target);
                }
            }
            Ok("{\"ok\":true}".to_string())
        }

        "fs_pick_folder" => {
            if !state.permissions.contains("fs:write_library") {
                return Err("Permission denied: fs:write_library".into());
            }
            let title = if req.title.trim().is_empty() {
                "Выберите папку для сохранения".to_string()
            } else {
                req.title.clone()
            };
            let start_dir = req.start_dir.clone().filter(|d| !d.trim().is_empty() && Path::new(d).exists());
            let mut dlg = rfd::FileDialog::new().set_title(&title);
            if let Some(ref sd) = start_dir {
                dlg = dlg.set_directory(Path::new(sd));
            }
            let picked = dlg.pick_folder().map(|p| p.to_string_lossy().to_string());
            serde_json::to_string(&serde_json::json!({ "path": picked }))
                .map_err(|e| e.to_string())
        }

        "fs_file_exists" => {
            if !state.permissions.contains("fs:write_library") {
                return Err("Permission denied: fs:write_library".into());
            }
            let path = Path::new(&req.filepath);
            let exists = is_path_allowed_for_plugin_fs(&state.db, &state.plugin_name, path) && path.exists();
            serde_json::to_string(&serde_json::json!({ "exists": exists }))
                .map_err(|e| e.to_string())
        }

        "fs_save_audio_tagged" => {
            if !state.permissions.contains("fs:write_library") {
                return Err("Permission denied: fs:write_library".into());
            }
            let temp_dir = get_plugin_temp_dir(&state.plugin_name);
            let temp_path = Path::new(&req.temp_path);
            if !temp_path.exists() || !is_inside_temp_dir(temp_path, &temp_dir) {
                return Err("Temporary audio file not found".into());
            }
            let temp_size = std::fs::metadata(temp_path).map(|m| m.len()).unwrap_or(0);
            let temp_sp = crate::audio::decoder::probe_audio_properties(temp_path, temp_size);
            let (real_ext, _) = detect_real_audio_format(temp_path, temp_sp);
            let dest_path = replace_path_extension(Path::new(&req.dest_path), real_ext);
            let lib_root = {
                let conn = state.db.get().map_err(|e| e.to_string())?;
                queries::get_setting(&conn, "library_folder")
                    .map_err(|e| e.to_string())?
                    .unwrap_or_default()
            };
            if lib_root.trim().is_empty() || !is_path_within_dir(&dest_path, Path::new(lib_root.trim())) {
                return Err("Permission denied: destination path must be inside library folder".into());
            }
            let dest_path_str = dest_path.to_string_lossy().to_string();
            if dest_path.exists() && !req.overwrite {
                return Err("FILE_EXISTS".into());
            }
            if let Some(parent) = dest_path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            if dest_path.exists() {
                let _ = std::fs::remove_file(&dest_path);
            }
            std::fs::copy(temp_path, &dest_path).map_err(|e| e.to_string())?;

            let cover_base64 = req.cover_url.as_ref().and_then(|url| {
                let u = url.trim();
                if !(u.starts_with("http://") || u.starts_with("https://")) {
                    return None;
                }
                let url_owned = u.to_string();
                let bytes = tauri::async_runtime::block_on(async move {
                    let client = reqwest::Client::builder()
                        .timeout(std::time::Duration::from_secs(12))
                        .build()
                        .ok()?;
                    let res = client.get(&url_owned).send().await.ok()?;
                    if !res.status().is_success() {
                        return None;
                    }
                    res.bytes().await.ok().map(|b| b.to_vec())
                })?;
                if bytes.is_empty() {
                    return None;
                }
                let mime = if bytes.starts_with(b"\x89PNG") {
                    "image/png"
                } else {
                    "image/jpeg"
                };
                Some(format!("data:{};base64,{}", mime, BASE64_STANDARD.encode(&bytes)))
            });

            let track_tags = crate::tags::TrackTags {
                filepath: dest_path_str.clone(),
                title: req.title.clone(),
                artist: req.artist.clone(),
                album: req.album.clone(),
                genre: req.genre.clone(),
                year: req.year,
                track_number: None,
                comment: None,
                format: String::new(),
                is_lossless: false,
                bitrate: None,
                sample_rate: None,
                duration_seconds: 0.0,
                file_size_bytes: 0,
                cover_base64,
            };
            if let Err(e) = crate::tags::save_tags(&dest_path_str, &track_tags) {
                log::warn!("Plugin save_tags warning for '{}': {}", dest_path_str, e);
            }

            let _ = std::fs::remove_file(temp_path);
            if let Err(e) = crate::scanner::scan_single_file(&dest_path, &state.db) {
                log::warn!("scan_single_file warning for '{}': {}", dest_path_str, e);
            }
            crate::commands::tags::invalidate_artist_collage_cache(&req.artist);
            invalidate_artists_cache();
            let _ = state.app.emit("library-changed", ());

            serde_json::to_string(&serde_json::json!({ "saved_path": dest_path_str }))
                .map_err(|e| e.to_string())
        }

        "preview_play" => {
            if !state.permissions.contains("player:play") {
                return Err("Permission denied: player:play".into());
            }
            let temp_dir = get_plugin_temp_dir(&state.plugin_name);
            let p = Path::new(&req.filepath);
            if !p.exists() || !is_inside_temp_dir(p, &temp_dir) {
                return Err("Preview file must be inside plugin temp directory".into());
            }
            if let Some(app_state) = state.app.try_state::<crate::commands::playback::AppState>() {
                let _ = app_state.player.pause();
            }
            let preview = get_or_init_preview_player()?;
            preview
                .play(req.filepath.clone(), 0, None, false)
                .map_err(|e| format!("Preview play error: {}", e))?;
            Ok("{\"ok\":true}".to_string())
        }

        "preview_control" => {
            if !state.permissions.contains("player:play") {
                return Err("Permission denied: player:play".into());
            }
            let preview = get_or_init_preview_player()?;
            match req.command.as_str() {
                "pause" => {
                    preview.pause().map_err(|e| e.to_string())?;
                }
                "resume" => {
                    preview.resume().map_err(|e| e.to_string())?;
                }
                "stop" => {
                    preview.stop().map_err(|e| e.to_string())?;
                }
                "seek" => {
                    preview.seek(req.position_ms.unwrap_or(0)).map_err(|e| e.to_string())?;
                }
                other => return Err(format!("Unknown preview command: {}", other)),
            }
            Ok("{\"ok\":true}".to_string())
        }

        "preview_status" => {
            if !state.permissions.contains("player:play") {
                return Err("Permission denied: player:play".into());
            }
            let status_json = if let Some(lock) = PREVIEW_PLAYER.get() {
                if let Ok(guard) = lock.lock() {
                    if let Some(ref preview) = *guard {
                        let st = preview.get_status();
                        let state_str = match st.state {
                            crate::audio::PlaybackState::Playing => "Playing",
                            crate::audio::PlaybackState::Paused => "Paused",
                            crate::audio::PlaybackState::Stopped => "Stopped",
                        };
                        serde_json::json!({
                            "state": state_str,
                            "position_ms": st.position_ms,
                            "duration_ms": st.duration_ms,
                            "is_track_ended": st.is_track_ended,
                            "track_end_seq": st.track_end_seq
                        })
                    } else {
                        serde_json::json!({ "state": "Stopped", "position_ms": 0, "duration_ms": 0, "is_track_ended": false, "track_end_seq": 0 })
                    }
                } else {
                    serde_json::json!({ "state": "Stopped", "position_ms": 0, "duration_ms": 0, "is_track_ended": false, "track_end_seq": 0 })
                }
            } else {
                serde_json::json!({ "state": "Stopped", "position_ms": 0, "duration_ms": 0, "is_track_ended": false, "track_end_seq": 0 })
            };
            serde_json::to_string(&status_json).map_err(|e| e.to_string())
        }

        other => Err(format!("Unknown host op: {}", other)),
    }
}

fn sanitize_filename_segment(input: &str) -> String {
    let base = Path::new(input)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    base.chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn get_plugin_temp_dir(plugin_name: &str) -> PathBuf {
    let safe_plugin: String = plugin_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    std::env::temp_dir()
        .join("SonicFlamePlayer")
        .join("plugin_downloads")
        .join(if safe_plugin.is_empty() { "plugin" } else { &safe_plugin })
}

fn is_inside_temp_dir(target: &Path, temp_dir: &Path) -> bool {
    is_path_within_dir(target, temp_dir)
}

pub fn execute_wasm_plugin_call(
    plugin_name: &str,
    wasm_bytes: &[u8],
    permissions: &[String],
    secrets: HashMap<String, String>,
    db: DbPool,
    app: AppHandle,
    action: &str,
    payload_json: &str,
) -> Result<String, String> {
    let engine = get_wasm_engine();

    let module = Module::new(engine, wasm_bytes)
        .map_err(|e| format!("Invalid WASM module in '{}': {}", plugin_name, e))?;

    let host_state = HostState {
        plugin_name: plugin_name.to_string(),
        permissions: permissions.iter().cloned().collect(),
        secrets,
        db,
        app,
    };

    let mut store = Store::new(engine, host_state);
    store
        .set_fuel(MAX_WASM_FUEL)
        .map_err(|e| format!("Fuel setup error: {}", e))?;

    let mut linker = Linker::<HostState>::new(engine);
    linker
        .func_wrap(
            "env",
            "host_request",
            |mut caller: Caller<'_, HostState>, req_ptr: i32, req_len: i32| -> i64 {
                let mem = match caller.get_export("memory").and_then(|e| e.into_memory()) {
                    Some(m) => m,
                    None => return 0,
                };
                let alloc = match caller
                    .get_export("plugin_alloc")
                    .and_then(|e| e.into_func())
                    .and_then(|f| f.typed::<i32, i32>(&caller).ok())
                {
                    Some(f) => f,
                    None => return 0,
                };

                let start = req_ptr.max(0) as usize;
                let len = req_len.max(0) as usize;
                let data = mem.data(&caller);
                if start.saturating_add(len) > data.len() {
                    return 0;
                }
                let raw_req = String::from_utf8_lossy(&data[start..start + len]).into_owned();

                let resp_str = match handle_host_op(caller.data(), &raw_req) {
                    Ok(json) => format!("{{\"ok\":true,\"data\":{}}}", json),
                    Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
                };

                let bytes = resp_str.as_bytes();
                let out_len = bytes.len() as i32;
                let out_ptr = match alloc.call(&mut caller, out_len) {
                    Ok(p) => p,
                    Err(_) => return 0,
                };

                let out_start = out_ptr.max(0) as usize;
                if mem.write(&mut caller, out_start, bytes).is_err() {
                    return 0;
                }
                pack_ptr_len(out_ptr, out_len)
            },
        )
        .map_err(|e| format!("Linker wrap error: {}", e))?;

    let instance = linker
        .instantiate(&mut store, &module)
        .map_err(|e| format!("WASM instantiate error: {}", e))?
        .start(&mut store)
        .map_err(|e| format!("WASM start error: {}", e))?;

    let mem = instance
        .get_memory(&store, "memory")
        .ok_or_else(|| "WASM plugin does not export `memory`".to_string())?;

    let alloc = instance
        .get_typed_func::<i32, i32>(&store, "plugin_alloc")
        .map_err(|e| format!("Missing `plugin_alloc`: {}", e))?;

    let free = instance
        .get_typed_func::<(i32, i32), ()>(&store, "plugin_free")
        .ok();

    let call_fn = instance
        .get_typed_func::<(i32, i32, i32, i32), i64>(&store, "plugin_call")
        .map_err(|e| format!("Missing `plugin_call`: {}", e))?;

    let action_bytes = action.as_bytes();
    let payload_bytes = payload_json.as_bytes();

    let action_ptr = alloc
        .call(&mut store, action_bytes.len() as i32)
        .map_err(|e| format!("WASM alloc(action) failed: {}", e))?;
    mem.write(&mut store, action_ptr as usize, action_bytes)
        .map_err(|e| format!("WASM write(action) failed: {}", e))?;

    let payload_ptr = alloc
        .call(&mut store, payload_bytes.len() as i32)
        .map_err(|e| format!("WASM alloc(payload) failed: {}", e))?;
    mem.write(&mut store, payload_ptr as usize, payload_bytes)
        .map_err(|e| format!("WASM write(payload) failed: {}", e))?;

    let packed = call_fn
        .call(
            &mut store,
            (
                action_ptr,
                action_bytes.len() as i32,
                payload_ptr,
                payload_bytes.len() as i32,
            ),
        )
        .map_err(|e| format!("WASM execution error in '{}': {}", plugin_name, e))?;

    if let Some(ref free_fn) = free {
        let _ = free_fn.call(&mut store, (action_ptr, action_bytes.len() as i32));
        let _ = free_fn.call(&mut store, (payload_ptr, payload_bytes.len() as i32));
    }

    if packed == 0 {
        return Err("WASM plugin returned null result".to_string());
    }

    let (res_ptr, res_len) = unpack_ptr_len(packed);
    let mem_data = mem.data(&store);
    if res_ptr.saturating_add(res_len) > mem_data.len() {
        return Err("WASM plugin returned out-of-bounds memory slice".to_string());
    }

    let result_str = String::from_utf8_lossy(&mem_data[res_ptr..res_ptr + res_len]).into_owned();
    if let Some(ref free_fn) = free {
        let _ = free_fn.call(&mut store, (res_ptr as i32, res_len as i32));
    }

    Ok(result_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_real_audio_formats_and_rewrites_mismatched_extension() {
        assert_eq!(sniff_audio_header(b"fLaC\x00\x00\x00\x22"), Some(("flac", "flac")));
        assert_eq!(sniff_audio_header(b"\xFF\xFB\xE0\x4C"), Some(("mp3", "mp3")));
        assert_eq!(sniff_audio_header(b"ID3\x04\x00\x00"), Some(("mp3", "mp3")));
        assert_eq!(sniff_audio_header(b"\x00\x00\x00\x1Cftypmp42"), Some(("m4a", "mp4")));

        // ADTS AAC sync word has layer bits == 00 and must NOT be misclassified as MP3
        assert_eq!(sniff_audio_header(b"\xFF\xF1\x50\x80"), None);

        assert_eq!(
            replace_path_extension(Path::new("X:/Music/Boostee - Hello Aloha.flac"), "mp3"),
            PathBuf::from("X:/Music/Boostee - Hello Aloha.mp3")
        );
        assert_eq!(
            replace_path_extension(Path::new("X:/Music/Real.flac"), "flac"),
            PathBuf::from("X:/Music/Real.flac")
        );
    }
}
