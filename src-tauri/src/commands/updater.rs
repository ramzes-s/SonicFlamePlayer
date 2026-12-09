//! updater.rs — GitHub Releases update checker & NSIS Setup downloader

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::commands::playback::AppState;
use crate::db;

const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/ramzes-s/SonicFlamePlayer/releases/latest";

const SETTING_LAST_CHECK_AT: &str = "update_last_check_at";
const SETTING_LAST_MANUAL_CHECK_AT: &str = "update_last_manual_check_at";
const SETTING_AVAILABLE_JSON: &str = "update_available_json";
const SETTING_BADGE_DISMISSED_VER: &str = "update_badge_dismissed_version";

/// Manual check cooldown is strictly 12 hours regardless of whether an update is pending.
pub const MANUAL_CHECK_INTERVAL_MS: u64 = 12 * 60 * 60 * 1000;
/// Background check runs once every 3 days when no pending update is stored.
pub const BACKGROUND_CHECK_INTERVAL_MS: u64 = 3 * 24 * 60 * 60 * 1000;
/// When an unapplied update is already discovered, background checks slow down by 3x (3d * 3 = 9d).
pub const PENDING_UPDATE_INTERVAL_MULTIPLIER: u64 = 3;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AvailableUpdateInfo {
    pub version: String,
    pub tag_name: String,
    pub title: String,
    pub notes: String,
    pub published_at: String,
    pub release_url: String,
    pub setup_url: Option<String>,
    pub setup_name: Option<String>,
    pub setup_size: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppUpdateStateDto {
    pub current_version: String,
    pub has_update: bool,
    pub available: Option<AvailableUpdateInfo>,
    pub last_check_at_ms: Option<u64>,
    pub last_manual_check_at_ms: Option<u64>,
    pub next_manual_check_at_ms: Option<u64>,
    pub next_background_check_at_ms: Option<u64>,
    pub rate_limited: bool,
    pub performed_network_check: bool,
    pub badge_dismissed: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UpdateDownloadProgressPayload {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub percent: Option<u8>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn normalize_version_str(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = normalize_version_str(raw);
    let core = cleaned.split(['-', '+']).next()?.trim();
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    match (parse_semver_tuple(candidate), parse_semver_tuple(current)) {
        (Some(cand), Some(cur)) => cand > cur,
        _ => false,
    }
}

pub fn effective_background_interval_ms(has_pending_update: bool) -> u64 {
    if has_pending_update {
        BACKGROUND_CHECK_INTERVAL_MS.saturating_mul(PENDING_UPDATE_INTERVAL_MULTIPLIER)
    } else {
        BACKGROUND_CHECK_INTERVAL_MS
    }
}

#[derive(Deserialize)]
struct GithubAssetJson {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
}

#[derive(Deserialize)]
struct GithubReleaseJson {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAssetJson>,
}

fn parse_github_release_info(
    rel: GithubReleaseJson,
    current_version: &str,
) -> Option<AvailableUpdateInfo> {
    if rel.draft || rel.prerelease {
        return None;
    }
    let clean_version = normalize_version_str(&rel.tag_name);
    if !is_newer_version(&clean_version, current_version) {
        return None;
    }

    // Prefer the Setup .exe asset over any portable .exe
    let setup_asset = rel
        .assets
        .iter()
        .find(|a| {
            let low = a.name.to_lowercase();
            low.ends_with(".exe") && low.contains("setup")
        })
        .or_else(|| {
            rel.assets
                .iter()
                .find(|a| a.name.to_lowercase().ends_with(".exe"))
        });

    Some(AvailableUpdateInfo {
        version: clean_version.clone(),
        tag_name: rel.tag_name,
        title: rel
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("SonicFlame Player v{}", clean_version)),
        notes: rel.body.unwrap_or_default(),
        published_at: rel.published_at.unwrap_or_default(),
        release_url: rel.html_url,
        setup_url: setup_asset.map(|a| a.browser_download_url.clone()),
        setup_name: setup_asset.map(|a| a.name.clone()),
        setup_size: setup_asset.and_then(|a| a.size),
    })
}

fn read_u64_setting(conn: &rusqlite::Connection, key: &str) -> Option<u64> {
    db::queries::get_setting(conn, key)
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<u64>().ok())
}

fn load_clean_update_state(
    conn: &rusqlite::Connection,
    current_version: &str,
) -> AppUpdateStateDto {
    let last_check_at_ms = read_u64_setting(conn, SETTING_LAST_CHECK_AT);
    let last_manual_check_at_ms = read_u64_setting(conn, SETTING_LAST_MANUAL_CHECK_AT);

    let mut available: Option<AvailableUpdateInfo> = db::queries::get_setting(conn, SETTING_AVAILABLE_JSON)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<AvailableUpdateInfo>(&raw).ok());

    if let Some(ref info) = available {
        if !is_newer_version(&info.version, current_version) {
            // Current version caught up or surpassed the cached update -> clear stale notice.
            let _ = db::queries::save_setting(conn, SETTING_AVAILABLE_JSON, "");
            let _ = db::queries::save_setting(conn, SETTING_BADGE_DISMISSED_VER, "");
            available = None;
        }
    }

    let has_update = available.is_some();
    let bg_interval = effective_background_interval_ms(has_update);

    let dismissed_ver = db::queries::get_setting(conn, SETTING_BADGE_DISMISSED_VER)
        .ok()
        .flatten()
        .unwrap_or_default();
    let badge_dismissed = available
        .as_ref()
        .map(|a| dismissed_ver.trim() == a.version)
        .unwrap_or(false);

    AppUpdateStateDto {
        current_version: current_version.to_string(),
        has_update,
        available,
        last_check_at_ms,
        last_manual_check_at_ms,
        next_manual_check_at_ms: last_manual_check_at_ms.map(|t| t.saturating_add(MANUAL_CHECK_INTERVAL_MS)),
        next_background_check_at_ms: last_check_at_ms.map(|t| t.saturating_add(bg_interval)),
        rate_limited: false,
        performed_network_check: false,
        badge_dismissed,
        error: None,
    }
}

fn check_rate_limit_blocked(
    state: &AppUpdateStateDto,
    is_manual: bool,
    current_time_ms: u64,
) -> bool {
    if is_manual {
        if let Some(last_manual) = state.last_manual_check_at_ms {
            return current_time_ms < last_manual.saturating_add(MANUAL_CHECK_INTERVAL_MS);
        }
        false
    } else {
        if let Some(last_check) = state.last_check_at_ms {
            let interval = effective_background_interval_ms(state.has_update);
            return current_time_ms < last_check.saturating_add(interval);
        }
        false
    }
}

#[tauri::command]
pub fn get_cached_update_state_cmd(state: State<'_, AppState>) -> Result<AppUpdateStateDto, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    Ok(load_clean_update_state(&conn, env!("CARGO_PKG_VERSION")))
}

#[tauri::command]
pub fn dismiss_update_badge_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    version: String,
) -> Result<AppUpdateStateDto, String> {
    let conn = state.db.get().map_err(|e| e.to_string())?;
    let clean = normalize_version_str(&version);
    db::queries::save_setting(&conn, SETTING_BADGE_DISMISSED_VER, &clean)
        .map_err(|e| e.to_string())?;
    let dto = load_clean_update_state(&conn, env!("CARGO_PKG_VERSION"));
    let _ = app.emit("app-update-state-changed", &dto);
    Ok(dto)
}

#[tauri::command]
pub async fn check_app_update_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    is_manual: bool,
) -> Result<AppUpdateStateDto, String> {
    let current_version = env!("CARGO_PKG_VERSION");
    let now = now_ms();

    let mut current_state = {
        let conn = state.db.get().map_err(|e| e.to_string())?;
        load_clean_update_state(&conn, current_version)
    };

    if check_rate_limit_blocked(&current_state, is_manual, now) {
        current_state.rate_limited = true;
        current_state.performed_network_check = false;
        return Ok(current_state);
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent(format!("SonicFlamePlayer/{}", current_version))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = match client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            current_state.error = Some(format!("Не удалось проверить обновления: {}", e));
            return Ok(current_state);
        }
    };

    if !resp.status().is_success() {
        let status = resp.status();
        current_state.error = Some(format!("GitHub API вернул статус {}", status));
        return Ok(current_state);
    }

    let rel: GithubReleaseJson = match resp.json().await {
        Ok(parsed) => parsed,
        Err(e) => {
            current_state.error = Some(format!("Ошибка разбора ответа GitHub: {}", e));
            return Ok(current_state);
        }
    };

    let available = parse_github_release_info(rel, current_version);

    let mut next_state = {
        let conn = state.db.get().map_err(|e| e.to_string())?;
        let now_str = now.to_string();
        db::queries::save_setting(&conn, SETTING_LAST_CHECK_AT, &now_str)
            .map_err(|e| e.to_string())?;
        if is_manual {
            db::queries::save_setting(&conn, SETTING_LAST_MANUAL_CHECK_AT, &now_str)
                .map_err(|e| e.to_string())?;
        }

        if let Some(ref info) = available {
            let json = serde_json::to_string(info).map_err(|e| e.to_string())?;
            db::queries::save_setting(&conn, SETTING_AVAILABLE_JSON, &json)
                .map_err(|e| e.to_string())?;
        } else {
            let _ = db::queries::save_setting(&conn, SETTING_AVAILABLE_JSON, "");
            let _ = db::queries::save_setting(&conn, SETTING_BADGE_DISMISSED_VER, "");
        }

        load_clean_update_state(&conn, current_version)
    };

    next_state.performed_network_check = true;
    next_state.rate_limited = false;
    let _ = app.emit("app-update-state-changed", &next_state);
    Ok(next_state)
}

fn is_allowed_github_download_url(url: &str) -> bool {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://github.com/ramzes-s/SonicFlamePlayer/") {
        return false;
    }
    if let Ok(parsed) = reqwest::Url::parse(trimmed) {
        parsed.scheme() == "https"
            && parsed.host_str() == Some("github.com")
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && parsed.path().starts_with("/ramzes-s/SonicFlamePlayer/")
    } else {
        false
    }
}

fn sanitize_setup_filename(raw: Option<&str>) -> String {
    let fallback = "SonicFlame-Setup-update.exe".to_string();
    let Some(name) = raw else {
        return fallback;
    };
    let clean: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() || trimmed.contains("..") || !trimmed.to_lowercase().ends_with(".exe") {
        fallback
    } else {
        trimmed.to_string()
    }
}

fn launch_installer_detached(path: &PathBuf) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        std::process::Command::new(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Не удалось запустить установщик: {}", e))?;
        return Ok(());
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new(path)
            .spawn()
            .map_err(|e| format!("Не удалось запустить установщик: {}", e))?;
        Ok(())
    }
}

#[tauri::command]
pub async fn download_and_run_update_cmd(
    app: AppHandle,
    url: String,
    file_name: Option<String>,
) -> Result<String, String> {
    let trimmed_url = url.trim();
    if !is_allowed_github_download_url(trimmed_url) {
        return Err("Неподдерживаемый URL загрузки обновления".to_string());
    }

    let safe_name = sanitize_setup_filename(file_name.as_deref());
    let target_path = std::env::temp_dir().join(&safe_name);
    let part_path = std::env::temp_dir().join(format!("{}.part", safe_name));

    let current_version = env!("CARGO_PKG_VERSION");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .user_agent(format!("SonicFlamePlayer/{}", current_version))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let mut resp = client
        .get(trimmed_url)
        .send()
        .await
        .map_err(|e| format!("Ошибка скачивания установщика: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("Сервер вернул ошибку: {}", resp.status()));
    }

    let total_bytes = resp.content_length();
    let mut downloaded_bytes: u64 = 0;

    let mut file = std::fs::File::create(&part_path)
        .map_err(|e| format!("Не удалось создать временный файл: {}", e))?;

    let mut last_emit = std::time::Instant::now();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if let Err(e) = file.write_all(&chunk) {
                    let _ = std::fs::remove_file(&part_path);
                    return Err(format!("Ошибка записи файла: {}", e));
                }
                downloaded_bytes += chunk.len() as u64;
                if last_emit.elapsed() >= std::time::Duration::from_millis(80) {
                    let percent = total_bytes
                        .filter(|&t| t > 0)
                        .map(|t| ((downloaded_bytes.saturating_mul(100)) / t).min(100) as u8);
                    let _ = app.emit(
                        "app-update-download-progress",
                        UpdateDownloadProgressPayload {
                            downloaded_bytes,
                            total_bytes,
                            percent,
                        },
                    );
                    last_emit = std::time::Instant::now();
                }
            }
            Ok(None) => break,
            Err(e) => {
                let _ = std::fs::remove_file(&part_path);
                return Err(format!("Сбой во время загрузки: {}", e));
            }
        }
    }

    let _ = file.flush();
    drop(file);

    // Emit final 100% progress
    let _ = app.emit(
        "app-update-download-progress",
        UpdateDownloadProgressPayload {
            downloaded_bytes,
            total_bytes,
            percent: Some(100),
        },
    );

    // Sanity check: valid Windows PE header ("MZ") and non-trivial file size
    let header_ok = std::fs::File::open(&part_path)
        .and_then(|mut f| {
            use std::io::Read;
            let mut magic = [0u8; 2];
            f.read_exact(&mut magic)?;
            Ok(magic == *b"MZ")
        })
        .unwrap_or(false);

    if downloaded_bytes < 64 * 1024 || !header_ok {
        let _ = std::fs::remove_file(&part_path);
        return Err("Скачанный файл повреждён или не является установщиком Windows".to_string());
    }

    let _ = std::fs::remove_file(&target_path);
    std::fs::rename(&part_path, &target_path)
        .map_err(|e| format!("Не удалось подготовить файл установки: {}", e))?;

    launch_installer_detached(&target_path)?;

    // Exit the running player shortly so NSIS installer can update files without file-in-use conflicts.
    let app_handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(180));
        app_handle.exit(0);
    });

    Ok(target_path.to_string_lossy().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn semver_comparison_handles_prefixes_and_multidigit_versions() {
        assert!(is_newer_version("0.4.9", "0.4.8"));
        assert!(is_newer_version("v0.4.10", "0.4.9"));
        assert!(is_newer_version("V0.5.0", "0.4.99"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(!is_newer_version("0.4.8", "0.4.8"));
        assert!(!is_newer_version("v0.4.7", "0.4.8"));
    }

    #[test]
    fn rate_limits_enforce_12h_manual_3d_bg_and_9d_when_pending_update_exists() {
        let mut state = AppUpdateStateDto {
            current_version: "0.4.8".into(),
            has_update: false,
            available: None,
            last_check_at_ms: Some(1_000_000_000),
            last_manual_check_at_ms: Some(1_000_000_000),
            next_manual_check_at_ms: None,
            next_background_check_at_ms: None,
            rate_limited: false,
            performed_network_check: false,
            badge_dismissed: false,
            error: None,
        };

        // No pending update: manual = 12h, background = 3d
        assert!(check_rate_limit_blocked(&state, true, 1_000_000_000 + 11 * 3600 * 1000));
        assert!(!check_rate_limit_blocked(&state, true, 1_000_000_000 + 12 * 3600 * 1000));
        assert!(check_rate_limit_blocked(&state, false, 1_000_000_000 + 2 * 24 * 3600 * 1000));
        assert!(!check_rate_limit_blocked(&state, false, 1_000_000_000 + 3 * 24 * 3600 * 1000));

        // With pending update: manual STAYS 12h, background scales by 3x (3d * 3 = 9d)
        state.has_update = true;
        assert!(check_rate_limit_blocked(&state, true, 1_000_000_000 + 11 * 3600 * 1000));
        assert!(!check_rate_limit_blocked(&state, true, 1_000_000_000 + 12 * 3600 * 1000));
        assert!(check_rate_limit_blocked(&state, false, 1_000_000_000 + 8 * 24 * 3600 * 1000));
        assert!(!check_rate_limit_blocked(&state, false, 1_000_000_000 + 9 * 24 * 3600 * 1000));
    }

    #[test]
    fn cached_update_clears_automatically_after_app_version_updates() {
        let conn = Connection::open_in_memory().unwrap();
        db::schema::init_schema(&conn).unwrap();

        let pending = AvailableUpdateInfo {
            version: "0.4.9".into(),
            tag_name: "v0.4.9".into(),
            title: "SonicFlame Player v0.4.9".into(),
            notes: "New features".into(),
            published_at: "2026-12-08T00:00:00Z".into(),
            release_url: "https://github.com/ramzes-s/SonicFlamePlayer/releases/tag/v0.4.9".into(),
            setup_url: Some("https://github.com/ramzes-s/SonicFlamePlayer/releases/download/v0.4.9/SonicFlame-Setup.v0.4.9.exe".into()),
            setup_name: Some("SonicFlame-Setup.v0.4.9.exe".into()),
            setup_size: Some(8_500_000),
        };
        db::queries::save_setting(
            &conn,
            SETTING_AVAILABLE_JSON,
            &serde_json::to_string(&pending).unwrap(),
        )
        .unwrap();
        db::queries::save_setting(&conn, SETTING_BADGE_DISMISSED_VER, "0.4.9").unwrap();

        // When still on 0.4.8 -> pending update stays active
        let st_old = load_clean_update_state(&conn, "0.4.8");
        assert!(st_old.has_update);
        assert!(st_old.badge_dismissed);

        // When running 0.4.9 -> pending update clears automatically
        let st_new = load_clean_update_state(&conn, "0.4.9");
        assert!(!st_new.has_update);
        assert!(st_new.available.is_none());
    }

    #[test]
    fn github_release_parser_picks_setup_asset_and_skips_prerelease() {
        let rel = GithubReleaseJson {
            tag_name: "v0.5.0".into(),
            name: Some("Release 0.5.0".into()),
            body: Some("Notes".into()),
            html_url: "https://github.com/ramzes-s/SonicFlamePlayer/releases/tag/v0.5.0".into(),
            published_at: Some("2026-12-08T00:00:00Z".into()),
            draft: false,
            prerelease: false,
            assets: vec![
                GithubAssetJson {
                    name: "SonicFlame.Player.v0.5.0.exe".into(),
                    browser_download_url: "https://example.com/portable.exe".into(),
                    size: Some(26_000_000),
                },
                GithubAssetJson {
                    name: "SonicFlame-Setup.v0.5.0.exe".into(),
                    browser_download_url: "https://example.com/setup.exe".into(),
                    size: Some(8_200_000),
                },
            ],
        };
        let info = parse_github_release_info(rel, "0.4.8").unwrap();
        assert_eq!(info.version, "0.5.0");
        assert_eq!(info.setup_name.as_deref(), Some("SonicFlame-Setup.v0.5.0.exe"));

        let pre = GithubReleaseJson {
            tag_name: "v0.6.0".into(),
            name: None,
            body: None,
            html_url: "https://github.com/ramzes-s/SonicFlamePlayer/releases/tag/v0.6.0".into(),
            published_at: None,
            draft: false,
            prerelease: true,
            assets: vec![],
        };
        assert!(parse_github_release_info(pre, "0.4.8").is_none());
    }
}
