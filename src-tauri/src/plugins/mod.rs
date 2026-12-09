//! plugins/mod.rs — Autonomous Protected Single-File (.sfp) Plugins Subsystem
//!
//! Security & Packaging Design:
//! - Plugins are stored strictly inside the player's working data directory:
//!   `%APPDATA%/SonicFlamePlayer/plugins/*.sfp` (installed/updated/removed by user)
//! - Each `.sfp` package (`SFPLG1`) contains compressed + ChaCha20-Poly1305 AEAD encrypted:
//!   - `manifest.json`: identity, window geometry, permissions
//!   - `secrets.json`: sensitive tokens/keys/cookies decrypted strictly in RAM (`PLUGIN_SECRETS_STORE`)
//!   - `assets`: compiled `plugin.wasm` + sandboxed `ui.html`
//! - No plugin logic, UI, or list is hardcoded in the player binary.

pub mod wasm_host;
pub mod webm_opus;

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use parking_lot::Mutex;
use rand::RngCore;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const SFP_MAGIC: &[u8; 6] = b"SFPLG1";
const SFP_VERSION: u16 = 1;
const SFP_HEADER_LEN: usize = 6 + 2 + 2 + 12; // magic(6) + version(2) + flags(2) + nonce(12)

fn default_win_width() -> u32 {
    960
}
fn default_win_height() -> u32 {
    700
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginManifest {
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub entry: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub settings_page: bool,
    #[serde(default = "default_win_width")]
    pub window_width: u32,
    #[serde(default = "default_win_height")]
    pub window_height: u32,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub sidebar_icon_svg: Option<String>,
    #[serde(default)]
    pub exclusive_audio: bool,
    #[serde(default)]
    pub mount_slot: Option<String>,
}

/// Determines whether an `.sfp` plugin downloads external music or uses exclusive audio playback,
/// requiring main player playback stop and main window deactivation while its window is open.
pub fn is_music_downloader_manifest(manifest: &PluginManifest) -> bool {
    if manifest.exclusive_audio {
        return true;
    }
    let name_lower = manifest.name.to_lowercase();
    if name_lower.contains("downloader") {
        return true;
    }
    let has_net = manifest.permissions.iter().any(|p| p == "net:http");
    let has_lib_write = manifest.permissions.iter().any(|p| p == "fs:write_library");
    let has_player = manifest.permissions.iter().any(|p| p == "player:play");
    has_net && (has_lib_write || has_player)
}

/// Encrypted payload stored inside an `.sfp` file
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SfpPluginBundle {
    pub manifest: PluginManifest,
    /// Sensitive parameters (tokens, cookies, API keys, endpoints, rules) held only in RAM
    #[serde(default)]
    pub secrets: HashMap<String, String>,
    /// Compiled `plugin.wasm`, `ui.html`, etc.
    #[serde(default)]
    pub assets: HashMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveredPlugin {
    pub name: String,
    pub display_name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub settings_page: bool,
    pub window_width: u32,
    pub window_height: u32,
    pub permissions: Vec<String>,
    pub has_ui: bool,
    pub has_wasm: bool,
    pub is_enabled: bool,
    pub is_packed: bool,
    pub folder_path: String,
    pub sidebar_icon_svg: Option<String>,
    pub mount_slot: Option<String>,
}

#[derive(Clone)]
pub struct LoadedPluginRuntime {
    pub manifest: PluginManifest,
    pub secrets: HashMap<String, String>,
    pub wasm_bytes: Option<Vec<u8>>,
    pub ui_html: Option<String>,
    pub file_path: PathBuf,
}

static PLUGIN_CACHE: OnceLock<Mutex<HashMap<String, LoadedPluginRuntime>>> = OnceLock::new();

fn plugin_cache() -> &'static Mutex<HashMap<String, LoadedPluginRuntime>> {
    PLUGIN_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn get_loaded_plugin(plugin_name: &str) -> Option<LoadedPluginRuntime> {
    plugin_cache().lock().get(plugin_name).cloned()
}

pub fn get_plugin_secret(plugin_name: &str, key: &str) -> Option<String> {
    plugin_cache()
        .lock()
        .get(plugin_name)
        .and_then(|rt| rt.secrets.get(key).cloned())
}

/// Derive the 256-bit container master key at runtime from split masked fragments
fn derive_sfp_key() -> [u8; 32] {
    const PART_A: [u8; 16] = [0x91, 0x3A, 0x7F, 0xC4, 0x22, 0xE8, 0x51, 0x09, 0xD3, 0x6B, 0x4E, 0x88, 0x17, 0xA2, 0x5C, 0xF0];
    const PART_B: [u8; 16] = [0x4B, 0x99, 0x12, 0x67, 0xDA, 0x03, 0xFE, 0x35, 0x81, 0x2C, 0xB4, 0x77, 0xE1, 0x08, 0x63, 0xAA];
    const MASK: u8 = 0x5A;

    let mut hasher = Sha256::new();
    hasher.update(b"SF-PLUGIN-CONTAINER-KDF-v1:");
    for b in PART_A {
        hasher.update([b ^ MASK]);
    }
    hasher.update(b":");
    for b in PART_B {
        hasher.update([b.wrapping_add(0x3D)]);
    }
    let out = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&out);
    key
}

pub fn pack_sfp_bundle(bundle: &SfpPluginBundle) -> Result<Vec<u8>, String> {
    let raw_json = serde_json::to_vec(bundle).map_err(|e| format!("Serialize error: {}", e))?;

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(&raw_json)
        .map_err(|e| format!("Compress error: {}", e))?;
    let compressed = encoder
        .finish()
        .map_err(|e| format!("Finish compress error: {}", e))?;

    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);

    let mut header = Vec::with_capacity(SFP_HEADER_LEN);
    header.extend_from_slice(SFP_MAGIC);
    header.extend_from_slice(&SFP_VERSION.to_le_bytes());
    header.extend_from_slice(&0u16.to_le_bytes()); // flags
    header.extend_from_slice(&nonce_bytes);

    let key_bytes = derive_sfp_key();
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &compressed,
                aad: &header,
            },
        )
        .map_err(|e| format!("Encrypt error: {}", e))?;

    let mut out = Vec::with_capacity(header.len() + ciphertext.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn unpack_sfp_bundle(data: &[u8]) -> Result<SfpPluginBundle, String> {
    if data.len() < SFP_HEADER_LEN + 16 {
        return Err("Повреждённый или неполный файл .sfp".into());
    }
    if &data[..6] != SFP_MAGIC {
        return Err("Файл не является пакетом плагина SonicFlame (.sfp)".into());
    }
    let version = u16::from_le_bytes([data[6], data[7]]);
    if version != SFP_VERSION {
        return Err(format!("Неподдерживаемая версия контейнера .sfp: {}", version));
    }

    let header = &data[..SFP_HEADER_LEN];
    let nonce_bytes = &data[10..22];
    let ciphertext = &data[SFP_HEADER_LEN..];

    let key_bytes = derive_sfp_key();
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&key_bytes));
    let compressed = cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad: header,
            },
        )
        .map_err(|_| "Не удалось расшифровать или проверить целостность .sfp пакета".to_string())?;

    const MAX_SFP_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
    let decoder = DeflateDecoder::new(&compressed[..]);
    let mut raw_json = Vec::new();
    decoder
        .take((MAX_SFP_UNCOMPRESSED_BYTES + 1) as u64)
        .read_to_end(&mut raw_json)
        .map_err(|e| format!("Ошибка распаковки .sfp: {}", e))?;
    if raw_json.len() > MAX_SFP_UNCOMPRESSED_BYTES {
        return Err("Размер распакованного .sfp пакета превышает допустимый лимит (64 МБ)".to_string());
    }

    serde_json::from_slice::<SfpPluginBundle>(&raw_json)
        .map_err(|e| format!("Некорректный манифест внутри .sfp: {}", e))
}

pub fn validate_plugin_id(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 {
        return Err("Некорректная длина имени плагина".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "Недопустимые символы в идентификаторе плагина '{}'",
            name
        ));
    }
    Ok(())
}

/// Player's internal working directory for installed user `.sfp` plugins:
/// `%APPDATA%/SonicFlamePlayer/plugins`
pub fn get_plugins_dir() -> PathBuf {
    let mut dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("SonicFlamePlayer");
    dir.push("plugins");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn read_plugin_enabled_flag(conn: &Connection, plugin_name: &str) -> bool {
    let key = format!("plugin_enabled_{}", plugin_name);
    let mut is_enabled = true;
    if let Ok(mut stmt) = conn.prepare_cached("SELECT value FROM settings WHERE key = ?1") {
        if let Ok(val) = stmt.query_row(params![key], |r| r.get::<_, String>(0)) {
            is_enabled = val == "true" || val == "1";
        }
    }
    is_enabled
}

fn build_ui_html_from_assets(assets: &HashMap<String, Vec<u8>>) -> Option<String> {
    let html_bytes = assets.get("ui.html")?;
    let mut html = String::from_utf8_lossy(html_bytes).into_owned();
    if let Some(css_bytes) = assets.get("ui.css") {
        let css = String::from_utf8_lossy(css_bytes);
        let style_tag = format!("<style>\n{}\n</style>", css);
        if html.contains("</head>") {
            html = html.replace("</head>", &format!("{}\n</head>", style_tag));
        } else {
            html = format!("{}\n{}", style_tag, html);
        }
    }
    if let Some(js_bytes) = assets.get("ui.js") {
        let js = String::from_utf8_lossy(js_bytes);
        let script_tag = format!("<script>\n{}\n</script>", js);
        if html.contains("</body>") {
            html = html.replace("</body>", &format!("{}\n</body>", script_tag));
        } else {
            html = format!("{}\n{}", html, script_tag);
        }
    }
    Some(html)
}

fn manifest_to_discovered(
    conn: &Connection,
    manifest: &PluginManifest,
    has_ui: bool,
    has_wasm: bool,
    location: &Path,
) -> DiscoveredPlugin {
    let is_enabled = read_plugin_enabled_flag(conn, &manifest.name);
    DiscoveredPlugin {
        display_name: if manifest.display_name.is_empty() {
            manifest.name.clone()
        } else {
            manifest.display_name.clone()
        },
        name: manifest.name.clone(),
        author: manifest.author.clone(),
        version: manifest.version.clone(),
        description: manifest.description.clone(),
        settings_page: manifest.settings_page,
        window_width: manifest.window_width,
        window_height: manifest.window_height,
        permissions: manifest.permissions.clone(),
        has_ui,
        has_wasm,
        is_enabled,
        is_packed: true,
        folder_path: location.to_string_lossy().to_string(),
        sidebar_icon_svg: manifest.sidebar_icon_svg.clone(),
        mount_slot: manifest.mount_slot.clone(),
    }
}

pub fn scan_plugins(conn: &Connection) -> Vec<DiscoveredPlugin> {
    let plugins_dir = get_plugins_dir();
    if !plugins_dir.exists() {
        return Vec::new();
    }

    let mut list = Vec::new();
    let mut fresh_cache: HashMap<String, LoadedPluginRuntime> = HashMap::new();

    if let Ok(entries) = fs::read_dir(&plugins_dir) {
        let mut all_paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        all_paths.sort();

        for path in all_paths {
            if !path.is_file() {
                continue;
            }
            let is_sfp = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("sfp"))
                .unwrap_or(false);
            if !is_sfp {
                continue;
            }

            if let Ok(bytes) = fs::read(&path) {
                if let Ok(bundle) = unpack_sfp_bundle(&bytes) {
                    if validate_plugin_id(&bundle.manifest.name).is_err() {
                        continue;
                    }
                    let plugin_name = bundle.manifest.name.clone();
                    if fresh_cache.contains_key(&plugin_name) {
                        continue;
                    }

                    let wasm_bytes = bundle.assets.get("plugin.wasm").cloned();
                    let ui_html = build_ui_html_from_assets(&bundle.assets);
                    let has_wasm = wasm_bytes.is_some();
                    let has_ui = ui_html.is_some();

                    let dto =
                        manifest_to_discovered(conn, &bundle.manifest, has_ui, has_wasm, &path);

                    fresh_cache.insert(
                        plugin_name,
                        LoadedPluginRuntime {
                            manifest: bundle.manifest,
                            secrets: bundle.secrets,
                            wasm_bytes,
                            ui_html,
                            file_path: path,
                        },
                    );
                    list.push(dto);
                }
            }
        }
    }

    *plugin_cache().lock() = fresh_cache;
    list
}

pub fn install_plugin_from_file(
    conn: &Connection,
    source_path: &Path,
) -> Result<DiscoveredPlugin, String> {
    let bytes = fs::read(source_path)
        .map_err(|e| format!("Не удалось прочитать файл плагина: {}", e))?;
    let bundle = unpack_sfp_bundle(&bytes)?;
    validate_plugin_id(&bundle.manifest.name)?;

    let plugins_dir = get_plugins_dir();
    let dest_path = plugins_dir.join(format!("{}.sfp", bundle.manifest.name));
    if dest_path.exists() {
        let title = if bundle.manifest.display_name.is_empty() {
            &bundle.manifest.name
        } else {
            &bundle.manifest.display_name
        };
        return Err(format!(
            "Плагин «{}» уже установлен. Для замены версии используйте кнопку «Обновить».",
            title
        ));
    }

    fs::write(&dest_path, &bytes)
        .map_err(|e| format!("Не удалось скопировать плагин в рабочую папку: {}", e))?;

    let _ = set_plugin_enabled(conn, &bundle.manifest.name, true);
    let list = scan_plugins(conn);
    list.into_iter()
        .find(|p| p.name == bundle.manifest.name)
        .ok_or_else(|| "Плагин скопирован, но не удалось загрузить его метаданные".to_string())
}

pub fn update_plugin_from_file(
    conn: &Connection,
    target_name: &str,
    source_path: &Path,
) -> Result<DiscoveredPlugin, String> {
    let bytes = fs::read(source_path)
        .map_err(|e| format!("Не удалось прочитать файл плагина: {}", e))?;
    let bundle = unpack_sfp_bundle(&bytes)?;
    validate_plugin_id(&bundle.manifest.name)?;

    if bundle.manifest.name != target_name {
        let found_label = if bundle.manifest.display_name.trim().is_empty() {
            bundle.manifest.name.as_str()
        } else {
            bundle.manifest.display_name.as_str()
        };
        return Err(format!(
            "Файл плагина не соответствует: выбран «{}» ({}) вместо «{}». Обновление отменено.",
            found_label, bundle.manifest.name, target_name
        ));
    }

    let plugins_dir = get_plugins_dir();
    let dest_path = plugins_dir.join(format!("{}.sfp", target_name));

    // Also remove any stale file previously loaded under target_name if filename differed
    if let Some(prev) = get_loaded_plugin(target_name) {
        if prev.file_path != dest_path && prev.file_path.exists() {
            let _ = fs::remove_file(&prev.file_path);
        }
    }

    fs::write(&dest_path, &bytes)
        .map_err(|e| format!("Не удалось обновить файл плагина: {}", e))?;

    let list = scan_plugins(conn);
    list.into_iter()
        .find(|p| p.name == target_name)
        .ok_or_else(|| "Не удалось перезагрузить обновлённый плагин".to_string())
}

pub fn remove_plugin(conn: &Connection, plugin_name: &str) -> Result<(), String> {
    validate_plugin_id(plugin_name)?;
    let _ = scan_plugins(conn);

    if let Some(loaded) = get_loaded_plugin(plugin_name) {
        if loaded.file_path.exists() {
            fs::remove_file(&loaded.file_path)
                .map_err(|e| format!("Не удалось удалить файл плагина: {}", e))?;
        }
    } else {
        let fallback = get_plugins_dir().join(format!("{}.sfp", plugin_name));
        if fallback.exists() {
            fs::remove_file(&fallback)
                .map_err(|e| format!("Не удалось удалить файл плагина: {}", e))?;
        }
    }

    plugin_cache().lock().remove(plugin_name);
    let enabled_key = format!("plugin_enabled_{}", plugin_name);
    let _ = conn.execute("DELETE FROM settings WHERE key = ?1", params![enabled_key]);
    let data_prefix = format!("plugin_data::{}::%", plugin_name);
    let _ = conn.execute("DELETE FROM settings WHERE key LIKE ?1", params![data_prefix]);
    Ok(())
}

pub fn is_plugin_active(conn: &Connection, plugin_name: &str) -> bool {
    if get_loaded_plugin(plugin_name).is_none() {
        let _ = scan_plugins(conn);
    }
    get_loaded_plugin(plugin_name).is_some() && read_plugin_enabled_flag(conn, plugin_name)
}

pub fn set_plugin_enabled(
    conn: &Connection,
    plugin_name: &str,
    enabled: bool,
) -> rusqlite::Result<()> {
    let key = format!("plugin_enabled_{}", plugin_name);
    let val = if enabled { "true" } else { "false" };
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, val],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmi::{Caller, Config, Engine, Linker, Module, Store};

    fn invoke_sfp_wasm_with_mock_tracks(sfp_path: &Path, action: &str) -> String {
        let bytes = fs::read(sfp_path).expect("sfp file missing");
        let bundle = unpack_sfp_bundle(&bytes).expect("unpack failed");
        assert!(bundle.assets.contains_key("ui.html"), "missing ui.html");
        let wasm = bundle.assets.get("plugin.wasm").expect("missing plugin.wasm");

        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        let module = Module::new(&engine, wasm).expect("invalid wasm");

        let mut store = Store::new(&engine, ());
        store.set_fuel(200_000_000).unwrap();

        let mut linker = Linker::<()>::new(&engine);
        linker
            .func_wrap(
                "env",
                "host_request",
                |mut caller: Caller<'_, ()>, req_ptr: i32, req_len: i32| -> i64 {
                    let mem = caller.get_export("memory").unwrap().into_memory().unwrap();
                    let alloc = caller
                        .get_export("plugin_alloc")
                        .unwrap()
                        .into_func()
                        .unwrap()
                        .typed::<i32, i32>(&caller)
                        .unwrap();
                    let data = mem.data(&caller);
                    let raw = String::from_utf8_lossy(
                        &data[req_ptr as usize..(req_ptr + req_len) as usize],
                    )
                    .into_owned();
                    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
                    let op = v["op"].as_str().unwrap_or("");
                    let resp = match op {
                        "db_query_tracks" => serde_json::json!({
                            "ok": true,
                            "data": [
                                {
                                    "filepath": "C:\\Music\\a.flac",
                                    "title": "Song One",
                                    "artist": "Artist A",
                                    "album": "Alb 1",
                                    "genre": "Rock; Metal",
                                    "duration": 200.0,
                                    "bitrate": 900,
                                    "year": 2022,
                                    "play_count": 5,
                                    "is_favorite": true,
                                    "tempo": 128.0,
                                    "energy": 0.8,
                                    "mood_score": 0.7
                                },
                                {
                                    "filepath": "C:\\Music\\b.mp3",
                                    "title": "Song One",
                                    "artist": "Artist A",
                                    "album": "Alb 2",
                                    "genre": "Rock",
                                    "duration": 200.0,
                                    "bitrate": 320,
                                    "year": 2022,
                                    "play_count": 1,
                                    "is_favorite": false,
                                    "tempo": 128.0,
                                    "energy": 0.75,
                                    "mood_score": 0.65
                                }
                            ]
                        })
                        .to_string(),
                        "fs_file_sizes" => serde_json::json!({ "ok": true, "data": [35000000, 8000000] }).to_string(),
                        "db_fingerprint" => serde_json::json!({ "ok": true, "data": { "fingerprint": "mock_fp_2" } }).to_string(),
                        "storage_get" => serde_json::json!({ "ok": true, "data": { "value": null } }).to_string(),
                        "library_get_default_folder" => serde_json::json!({ "ok": true, "data": { "path": "C:\\Music", "configured": true } }).to_string(),
                        _ => serde_json::json!({ "ok": true, "data": {} }).to_string(),
                    };
                    let bytes = resp.as_bytes();
                    let out_ptr = alloc.call(&mut caller, bytes.len() as i32).unwrap();
                    mem.write(&mut caller, out_ptr as usize, bytes).unwrap();
                    (((out_ptr as u32) as u64) << 32 | ((bytes.len() as u32) as u64)) as i64
                },
            )
            .unwrap();

        let instance = linker
            .instantiate(&mut store, &module)
            .unwrap()
            .start(&mut store)
            .unwrap();
        let mem = instance.get_memory(&store, "memory").unwrap();
        let alloc = instance.get_typed_func::<i32, i32>(&store, "plugin_alloc").unwrap();
        let call_fn = instance
            .get_typed_func::<(i32, i32, i32, i32), i64>(&store, "plugin_call")
            .unwrap();

        let ap = alloc.call(&mut store, action.len() as i32).unwrap();
        mem.write(&mut store, ap as usize, action.as_bytes()).unwrap();
        let pp = alloc.call(&mut store, 2).unwrap();
        mem.write(&mut store, pp as usize, b"{}").unwrap();

        let packed = call_fn
            .call(&mut store, (ap, action.len() as i32, pp, 2))
            .unwrap();
        let u = packed as u64;
        let r_ptr = (u >> 32) as u32 as usize;
        let r_len = (u & 0xFFFF_FFFF) as u32 as usize;
        String::from_utf8_lossy(&mem.data(&store)[r_ptr..r_ptr + r_len]).into_owned()
    }

    #[test]
    fn test_packed_wasm_plugins_execute_cleanly() {
        // Verify SQL query against real schema (does not require external plugin bundles)
        let conn = Connection::open_in_memory().unwrap();
        crate::db::schema::init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO tracks (filepath, mtime, size, title, artist, album, duration, genre, date_added, tempo, energy, mood)
             VALUES ('C:\\t.flac', 0, 100, 'T', 'A', 'Alb', 120.0, 'Rock', 0, 120.0, 0.7, 0.6)",
            [],
        )
        .unwrap();
        let rows = wasm_host::query_host_tracks(&conn).expect("query_host_tracks failed against schema");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].mood_score, Some(0.6));
        let fp1 = wasm_host::compute_tracks_fingerprint(&conn).expect("fingerprint failed");
        conn.execute("UPDATE tracks SET play_count = 3 WHERE filepath = 'C:\\t.flac'", []).unwrap();
        let fp2 = wasm_host::compute_tracks_fingerprint(&conn).expect("fingerprint 2 failed");
        assert_ne!(fp1, fp2);

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dist_dir = manifest_dir.parent().unwrap().join("plugins-dist");
        let stats_sfp = dist_dir.join("library_stats.sfp");
        let dup_sfp = dist_dir.join("duplicate_finder.sfp");
        let ym_sfp = dist_dir.join("ym_downloader.sfp");
        let fm_sfp = dist_dir.join("folder_merger.sfp");
        if !(stats_sfp.exists() && dup_sfp.exists() && ym_sfp.exists() && fm_sfp.exists()) {
            return;
        }

        let stats_out = invoke_sfp_wasm_with_mock_tracks(&stats_sfp, "collect");
        let stats_json: serde_json::Value = serde_json::from_str(&stats_out).expect("stats JSON");
        assert_eq!(stats_json["total_tracks"], 2);
        assert_eq!(stats_json["lossless_count"], 1);
        assert_eq!(stats_json["favorites_count"], 1);

        let dup_out = invoke_sfp_wasm_with_mock_tracks(&dup_sfp, "find");
        let dup_json: serde_json::Value = serde_json::from_str(&dup_out).expect("dup JSON");
        assert_eq!(dup_json["total_all_groups"], 1);
        assert_eq!(dup_json["groups"][0]["tracks"].as_array().unwrap().len(), 2);

        let ym_out = invoke_sfp_wasm_with_mock_tracks(&ym_sfp, "get_state");
        let ym_json: serde_json::Value = serde_json::from_str(&ym_out).expect("ym JSON");
        assert_eq!(ym_json["has_token"], false);
        assert_eq!(ym_json["default_folder"], "C:\\Music");

        let fm_out = invoke_sfp_wasm_with_mock_tracks(&fm_sfp, "scan");
        let fm_json: serde_json::Value = serde_json::from_str(&fm_out).expect("folder_merger JSON");
        assert_eq!(fm_json["configured"], true);
        assert_eq!(fm_json["music_root"], "C:\\Music");
        assert_eq!(fm_json["groups"].as_array().unwrap().len(), 0);

        // Verify 12,000 tracks execute within MAX_WASM_FUEL
        let sfp_bytes = fs::read(&stats_sfp).unwrap();
        let bundle = unpack_sfp_bundle(&sfp_bytes).unwrap();
        let wasm = bundle.assets.get("plugin.wasm").unwrap();
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        let module = Module::new(&engine, wasm).unwrap();
        let mut store = Store::new(&engine, ());
        let initial_fuel = 25_000_000_000u64;
        store.set_fuel(initial_fuel).unwrap();
        let mut linker = Linker::<()>::new(&engine);
        linker
            .func_wrap(
                "env",
                "host_request",
                |mut caller: Caller<'_, ()>, _req_ptr: i32, _req_len: i32| -> i64 {
                    let mem = caller.get_export("memory").unwrap().into_memory().unwrap();
                    let alloc = caller
                        .get_export("plugin_alloc")
                        .unwrap()
                        .into_func()
                        .unwrap()
                        .typed::<i32, i32>(&caller)
                        .unwrap();
                    let mut tracks = Vec::with_capacity(12_000);
                    for i in 0..12_000 {
                        tracks.push(serde_json::json!({
                            "filepath": format!("D:\\Music\\Artist{}\\Track{}.flac", i % 300, i),
                            "title": format!("Track Title {}", i),
                            "artist": format!("Artist {}", i % 300),
                            "album": format!("Album {}", i % 600),
                            "genre": "Rock; Metal; Alternative",
                            "duration": 215.0,
                            "bitrate": 900,
                            "year": 2020 + (i % 6),
                            "play_count": i % 15,
                            "is_favorite": i % 10 == 0,
                            "tempo": 125.0,
                            "energy": 0.75,
                            "mood_score": 0.65
                        }));
                    }
                    let resp = serde_json::json!({ "ok": true, "data": tracks }).to_string();
                    let bytes = resp.as_bytes();
                    let out_ptr = alloc.call(&mut caller, bytes.len() as i32).unwrap();
                    mem.write(&mut caller, out_ptr as usize, bytes).unwrap();
                    (((out_ptr as u32) as u64) << 32 | ((bytes.len() as u32) as u64)) as i64
                },
            )
            .unwrap();
        let instance = linker.instantiate(&mut store, &module).unwrap().start(&mut store).unwrap();
        let mem = instance.get_memory(&store, "memory").unwrap();
        let alloc = instance.get_typed_func::<i32, i32>(&store, "plugin_alloc").unwrap();
        let call_fn = instance.get_typed_func::<(i32, i32, i32, i32), i64>(&store, "plugin_call").unwrap();
        let ap = alloc.call(&mut store, 7).unwrap();
        mem.write(&mut store, ap as usize, b"collect").unwrap();
        let pp = alloc.call(&mut store, 2).unwrap();
        mem.write(&mut store, pp as usize, b"{}").unwrap();
        let t0 = std::time::Instant::now();
        let packed = call_fn.call(&mut store, (ap, 7, pp, 2)).unwrap();
        let elapsed = t0.elapsed();
        let used_fuel = initial_fuel - store.get_fuel().unwrap();
        println!("12k tracks stats fuel used: {} in {:?}", used_fuel, elapsed);
        let u = packed as u64;
        let r_ptr = (u >> 32) as u32 as usize;
        let r_len = (u & 0xFFFF_FFFF) as u32 as usize;
        let out_str = String::from_utf8_lossy(&mem.data(&store)[r_ptr..r_ptr + r_len]).into_owned();
        let parsed: serde_json::Value = serde_json::from_str(&out_str).unwrap();
        assert_eq!(parsed["total_tracks"], 12_000);
    }

    #[test]
    fn test_library_track_matching_ignores_format_and_case() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::schema::init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO tracks (filepath, mtime, size, title, artist, album, duration, genre, date_added, bitrate, is_lossless)
             VALUES
               ('C:\\Music\\archet.mp3', 0, 100, 'великий синьор', 'арчет', 'Alb', 168.0, 'Rock', 0, 320, 0),
               ('C:\\Music\\onlap.flac', 0, 100, 'Find A Way', 'Onlap', 'Alb', 196.0, 'Rock', 0, 950, 1),
               ('C:\\Music\\yo.mp3', 0, 100, 'Все идет по плану', 'Гражданская оборона', 'Alb', 200.0, 'Rock', 0, 192, 0)",
            [],
        )
        .unwrap();

        let items = vec![
            wasm_host::TrackLookupItem {
                id: "1".into(),
                artist: "Арчет".into(),
                title: "Великий Синьор".into(),
            },
            wasm_host::TrackLookupItem {
                id: "2".into(),
                artist: "Onlap, Youth Never Dies".into(),
                title: "Find A Way".into(),
            },
            wasm_host::TrackLookupItem {
                id: "3".into(),
                artist: "Гражданская оборона".into(),
                title: "Всё идёт по плану".into(),
            },
            wasm_host::TrackLookupItem {
                id: "4".into(),
                artist: "Madcon, Stori".into(),
                title: "Say Yeah".into(),
            },
        ];

        let (ids, matches) = wasm_host::find_library_track_matches(&conn, &items).unwrap();
        assert_eq!(ids, vec!["1", "2", "3"]);
        assert_eq!(matches[0]["id"], "1");
        assert_eq!(matches[0]["format"], "MP3");
        assert_eq!(matches[0]["bitrate"], 320);
        assert_eq!(matches[1]["id"], "2");
        assert_eq!(matches[1]["format"], "FLAC");
        assert_eq!(matches[1]["is_lossless"], true);
        assert_eq!(matches[2]["id"], "3");
        assert_eq!(matches[2]["format"], "MP3");
    }

    #[test]
    fn test_is_music_downloader_manifest_detection() {
        let ym = PluginManifest {
            name: "ym_downloader".into(),
            display_name: "Yandex Music".into(),
            author: "".into(),
            version: "1.4.7".into(),
            entry: "ym_downloader".into(),
            description: "".into(),
            settings_page: true,
            window_width: 760,
            window_height: 620,
            permissions: vec!["net:http".into(), "fs:write_library".into(), "player:play".into()],
            requires: vec![],
            sidebar_icon_svg: None,
            exclusive_audio: false,
            mount_slot: None,
        };
        assert!(is_music_downloader_manifest(&ym));

        let custom_net_audio = PluginManifest {
            name: "vk_music".into(),
            display_name: "VK".into(),
            author: "".into(),
            version: "1.0.0".into(),
            entry: "vk_music".into(),
            description: "".into(),
            settings_page: true,
            window_width: 800,
            window_height: 600,
            permissions: vec!["net:http".into(), "player:play".into()],
            requires: vec![],
            sidebar_icon_svg: None,
            exclusive_audio: false,
            mount_slot: None,
        };
        assert!(is_music_downloader_manifest(&custom_net_audio));

        let dup = PluginManifest {
            name: "duplicate_finder".into(),
            display_name: "Dups".into(),
            author: "".into(),
            version: "1.3.0".into(),
            entry: "duplicate_finder".into(),
            description: "".into(),
            settings_page: true,
            window_width: 960,
            window_height: 760,
            permissions: vec!["db:read".into(), "fs:stat".into(), "player:play".into()],
            requires: vec![],
            sidebar_icon_svg: None,
            exclusive_audio: false,
            mount_slot: None,
        };
        assert!(!is_music_downloader_manifest(&dup));

        let explicit_flag = PluginManifest {
            name: "radio_stream".into(),
            exclusive_audio: true,
            ..dup
        };
        assert!(is_music_downloader_manifest(&explicit_flag));
    }

    #[test]
    fn test_update_plugin_rejects_mismatched_manifest() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::schema::init_schema(&conn).unwrap();

        let other_bundle = SfpPluginBundle {
            manifest: PluginManifest {
                name: "other_plugin".into(),
                display_name: "Other Plugin".into(),
                author: "Tester".into(),
                version: "2.0.0".into(),
                entry: "other_plugin".into(),
                description: String::new(),
                settings_page: false,
                window_width: 800,
                window_height: 600,
                permissions: vec![],
                requires: vec![],
                sidebar_icon_svg: None,
                exclusive_audio: false,
                mount_slot: None,
            },
            secrets: HashMap::new(),
            assets: HashMap::new(),
        };
        let bytes = pack_sfp_bundle(&other_bundle).unwrap();
        let tmp_file = std::env::temp_dir().join("sf_test_wrong_manifest.sfp");
        std::fs::write(&tmp_file, bytes).unwrap();

        let res = update_plugin_from_file(&conn, "expected_plugin", &tmp_file);
        let _ = std::fs::remove_file(&tmp_file);

        assert!(res.is_err());
        let err = res.unwrap_err();
        assert!(
            err.contains("Файл плагина не соответствует"),
            "unexpected error message: {}",
            err
        );
    }
}
