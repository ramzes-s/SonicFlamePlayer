//! web/mod.rs — Built-in Remote Control Web Server for SonicFlame Player
//! Fully compatible with original MusicPlayer2 REST API and Mobile Client

use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;
use base64::prelude::*;
use image::ImageReader;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::audio::{AudioPlayer, PlaybackState};
use crate::db::{queries, DbPool};

const FAVICON_BYTES: &[u8] = include_bytes!("../../icons/icon.ico");
const MAX_CONCURRENT_HTTP_CONNECTIONS: usize = 64;
static ACTIVE_HTTP_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

struct HttpConnectionGuard;

impl HttpConnectionGuard {
    fn try_acquire() -> Option<Self> {
        let mut cur = ACTIVE_HTTP_CONNECTIONS.load(Ordering::Relaxed);
        loop {
            if cur >= MAX_CONCURRENT_HTTP_CONNECTIONS {
                return None;
            }
            match ACTIVE_HTTP_CONNECTIONS.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(Self),
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for HttpConnectionGuard {
    fn drop(&mut self) {
        ACTIVE_HTTP_CONNECTIONS.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebPlaylistTrack {
    pub filepath: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub genre: String,
    pub bitrate: Option<i32>,
    pub is_favorite: bool,
}

#[derive(Clone, Debug)]
pub struct WebRuntimeSnapshot {
    pub playlist: Vec<WebPlaylistTrack>,
    pub playlist_title: String,
    pub sort_mode: String,
    pub repeat_mode: String,
    pub accent_color: String,
    pub current_index: i32,
}

impl Default for WebRuntimeSnapshot {
    fn default() -> Self {
        Self {
            playlist: Vec::new(),
            playlist_title: String::new(),
            sort_mode: "artist".to_string(),
            repeat_mode: "all".to_string(),
            accent_color: "#ed6a02".to_string(),
            current_index: -1,
        }
    }
}

pub trait WebAppBridge: Send + Sync {
    fn emit_json(&self, event: &str, payload: serde_json::Value);
    fn exit_app(&self);
}

pub struct WebServerState {
    pub is_running: Arc<AtomicBool>,
    pub port: Arc<AtomicU16>,
    pub allow_remote_shutdown: Arc<AtomicBool>,
    pub snapshot: Arc<Mutex<WebRuntimeSnapshot>>,
    pub app_bridge: Arc<Mutex<Option<Arc<dyn WebAppBridge>>>>,
    pub cached_cover: Arc<Mutex<Option<(String, Option<String>)>>>,
    pub lifecycle_lock: Mutex<()>,
    pub worker_thread: Mutex<Option<thread::JoinHandle<()>>>,
}

impl WebServerState {
    pub fn new() -> Self {
        Self {
            is_running: Arc::new(AtomicBool::new(false)),
            port: Arc::new(AtomicU16::new(8080)),
            allow_remote_shutdown: Arc::new(AtomicBool::new(false)),
            snapshot: Arc::new(Mutex::new(WebRuntimeSnapshot::default())),
            app_bridge: Arc::new(Mutex::new(None)),
            cached_cover: Arc::new(Mutex::new(None)),
            lifecycle_lock: Mutex::new(()),
            worker_thread: Mutex::new(None),
        }
    }

    pub fn set_app_bridge(&self, bridge: Arc<dyn WebAppBridge>) {
        *self.app_bridge.lock() = Some(bridge);
    }

    pub fn emit_event<S: Serialize>(&self, event: &str, payload: S) {
        if let Some(ref bridge) = *self.app_bridge.lock() {
            if let Ok(val) = serde_json::to_value(payload) {
                bridge.emit_json(event, val);
            }
        }
    }

    pub fn emit_play(&self) {
        self.emit_event("web-remote-play", ());
    }

    pub fn emit_pause(&self) {
        self.emit_event("web-remote-pause", ());
    }

    pub fn emit_next(&self) {
        self.emit_event("web-remote-next", ());
    }

    pub fn emit_prev(&self) {
        self.emit_event("web-remote-prev", ());
    }

    pub fn emit_volume(&self, volume: f32) {
        self.emit_event("web-remote-volume", serde_json::json!({ "volume": volume }));
    }

    pub fn emit_seek(&self, position_ms: u64) {
        self.emit_event("web-remote-seek", serde_json::json!({ "positionMs": position_ms }));
    }

    pub fn emit_play_track(&self, index: usize) {
        self.emit_event("web-remote-play-track", serde_json::json!({ "index": index }));
    }

    pub fn emit_play_folder(&self, path: &str) {
        self.emit_event("web-remote-play-folder", serde_json::json!({ "path": path }));
    }

    pub fn emit_toggle_favorite(&self, filepath: &str, is_favorite: bool) {
        self.emit_event(
            "web-remote-toggle-favorite",
            serde_json::json!({ "filepath": filepath, "isFavorite": is_favorite }),
        );
    }

    pub fn emit_toggle_repeat(&self, repeat_mode: &str) {
        self.emit_event(
            "web-remote-toggle-repeat",
            serde_json::json!({ "repeatMode": repeat_mode }),
        );
    }

    pub fn emit_play_favorites(&self) {
        self.emit_event("web-remote-play-favorites", ());
    }

    pub fn emit_play_top(&self) {
        self.emit_event("web-remote-play-top", ());
    }

    pub fn emit_play_similar(&self) {
        self.emit_event("web-remote-play-similar", ());
    }

    pub fn emit_play_artist(&self) {
        self.emit_event("web-remote-play-artist", ());
    }
}

pub fn get_local_ip() -> String {
    // Try routing table lookup without sending traffic
    for target in &["8.8.8.8:80", "192.168.1.1:80", "10.0.0.1:80"] {
        if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
            if socket.connect(target).is_ok() {
                if let Ok(addr) = socket.local_addr() {
                    let ip_str = addr.ip().to_string();
                    if !ip_str.starts_with("127.") && ip_str != "0.0.0.0" {
                        return ip_str;
                    }
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

pub fn get_computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "SonicFlame-PC".to_string())
}

pub fn extract_raw_cover(filepath: &str) -> Option<(Vec<u8>, &'static str)> {
    crate::commands::tags::read_raw_cover_bytes(filepath).ok().flatten()
}

fn normalize_repeat_for_client(mode: &str) -> &'static str {
    match mode {
        "all" => "all",
        "one" => "one",
        "off" | "none" | _ => "none",
    }
}

fn next_repeat_mode_frontend(current: &str) -> &'static str {
    match current {
        "none" | "off" => "all",
        "all" => "one",
        _ => "off",
    }
}

fn is_private_or_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if let Some(mapped_v4) = v6.to_ipv4_mapped() {
                return mapped_v4.is_loopback() || mapped_v4.is_private() || mapped_v4.is_link_local();
            }
            v6.is_loopback() || ((v6.segments()[0] & 0xfe00) == 0xfc00) || ((v6.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

fn norm_path(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches(['/', '\\']).to_lowercase()
}

pub fn start_web_server(
    player: Arc<AudioPlayer>,
    db: DbPool,
    state: Arc<WebServerState>,
    port: u16,
    allow_shutdown: bool,
) -> Result<(), String> {
    let _guard = state.lifecycle_lock.lock();

    // Prevent startup double-start race (lib.rs + App.tsx) from tearing down an active listener
    // bound to the same port.
    if state.is_running.load(Ordering::SeqCst) && state.port.load(Ordering::SeqCst) == port {
        state
            .allow_remote_shutdown
            .store(allow_shutdown, Ordering::SeqCst);
        return Ok(());
    }

    if state.is_running.swap(false, Ordering::SeqCst) {
        if let Some(handle) = state.worker_thread.lock().take() {
            let _ = handle.join();
        }
    } else if let Some(handle) = state.worker_thread.lock().take() {
        let _ = handle.join();
    }

    let addr_v4 = format!("0.0.0.0:{}", port);
    let listener_v4 = TcpListener::bind(&addr_v4)
        .map_err(|e| format!("Failed to bind port {} (IPv4): {}", port, e))?;
    listener_v4.set_nonblocking(true).map_err(|e| e.to_string())?;

    let listener_v6 = match TcpListener::bind(format!("[::]:{}", port)) {
        Ok(l) => {
            let _ = l.set_nonblocking(true);
            Some(l)
        }
        Err(_) => {
            if let Ok(l) = TcpListener::bind(format!("[::1]:{}", port)) {
                let _ = l.set_nonblocking(true);
                Some(l)
            } else {
                None
            }
        }
    };

    state.port.store(port, Ordering::SeqCst);
    state
        .allow_remote_shutdown
        .store(allow_shutdown, Ordering::SeqCst);
    state.is_running.store(true, Ordering::SeqCst);

    let is_running_flag = state.is_running.clone();
    let local_ip = get_local_ip();
    log::info!(
        "Web server listening on http://{}:{} and http://localhost:{}",
        local_ip,
        port,
        port
    );

    let state_clone = state.clone();

    let handle = thread::spawn(move || {
        while is_running_flag.load(Ordering::SeqCst) {
            let mut accepted_any = false;

            loop {
                match listener_v4.accept() {
                    Ok((mut stream, _)) => {
                        accepted_any = true;
                        let Some(conn_guard) = HttpConnectionGuard::try_acquire() else {
                            let _ = write_http_response(
                                &mut stream,
                                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                            continue;
                        };
                        let player_clone = player.clone();
                        let db_clone = db.clone();
                        let state_ref = state_clone.clone();
                        thread::spawn(move || {
                            let _guard = conn_guard;
                            handle_http_client(&mut stream, &player_clone, &db_clone, &state_ref);
                        });
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }

            if let Some(ref l6) = listener_v6 {
                loop {
                    match l6.accept() {
                        Ok((mut stream, _)) => {
                            accepted_any = true;
                            let Some(conn_guard) = HttpConnectionGuard::try_acquire() else {
                                let _ = write_http_response(
                                    &mut stream,
                                    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                                );
                                continue;
                            };
                            let player_clone = player.clone();
                            let db_clone = db.clone();
                            let state_ref = state_clone.clone();
                            thread::spawn(move || {
                                let _guard = conn_guard;
                                handle_http_client(
                                    &mut stream,
                                    &player_clone,
                                    &db_clone,
                                    &state_ref,
                                );
                            });
                        }
                        Err(ref e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(_) => break,
                    }
                }
            }

            if !accepted_any {
                thread::sleep(Duration::from_millis(10));
            }
        }
        log::info!("Web server stopped");
    });

    *state.worker_thread.lock() = Some(handle);
    Ok(())
}

pub fn stop_web_server(state: Arc<WebServerState>) {
    let _guard = state.lifecycle_lock.lock();
    state.is_running.store(false, Ordering::SeqCst);
    if let Some(handle) = state.worker_thread.lock().take() {
        let _ = handle.join();
    }
}

/// Loads track cover bytes and downscales oversized artwork (e.g. multi-MB FLAC art) to keep
/// mobile API responses fast and compact.
fn encode_cover_for_web_client(filepath: &str, state: &WebServerState) -> Option<String> {
    {
        let cache = state.cached_cover.lock();
        if let Some((ref cached_fp, ref cached_b64)) = *cache {
            if cached_fp == filepath {
                return cached_b64.clone();
            }
        }
    }

    let encoded = extract_raw_cover(filepath).map(|(bytes, _mime)| {
        let final_bytes = if bytes.len() > 160 * 1024 {
            downscale_cover_to_jpeg(&bytes, 512).unwrap_or(bytes)
        } else {
            bytes
        };
        BASE64_STANDARD.encode(&final_bytes)
    });

    *state.cached_cover.lock() = Some((filepath.to_string(), encoded.clone()));
    encoded
}

fn downscale_cover_to_jpeg(raw_bytes: &[u8], max_dim: u32) -> Option<Vec<u8>> {
    let reader = ImageReader::new(std::io::Cursor::new(raw_bytes))
        .with_guessed_format()
        .ok()?;
    let img = reader.decode().ok()?;
    let resized = if img.width() > max_dim || img.height() > max_dim {
        img.thumbnail(max_dim, max_dim)
    } else {
        img
    };
    let rgb = resized.to_rgb8();
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
    enc.encode(
        rgb.as_raw(),
        rgb.width(),
        rgb.height(),
        image::ExtendedColorType::Rgb8,
    )
    .ok()?;
    Some(out)
}

enum ChunkedDecodeStatus {
    Incomplete,
    Complete { body: Vec<u8>, consumed: usize },
    Invalid,
}

fn decode_chunked_body_with_consumed(raw_rest: &[u8]) -> ChunkedDecodeStatus {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let Some(rel_end) = raw_rest[pos..].windows(2).position(|w| w == b"\r\n") else {
            return ChunkedDecodeStatus::Incomplete;
        };
        let Ok(size_line) = std::str::from_utf8(&raw_rest[pos..pos + rel_end]) else {
            return ChunkedDecodeStatus::Invalid;
        };
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let Ok(chunk_size) = usize::from_str_radix(hex_part, 16) else {
            return ChunkedDecodeStatus::Invalid;
        };
        pos += rel_end + 2;
        if chunk_size == 0 {
            if raw_rest[pos..].len() < 2 {
                return ChunkedDecodeStatus::Incomplete;
            }
            if &raw_rest[pos..pos + 2] == b"\r\n" {
                pos += 2;
            } else if let Some(trailer_end) = raw_rest[pos..].windows(4).position(|w| w == b"\r\n\r\n") {
                pos += trailer_end + 4;
            } else {
                return ChunkedDecodeStatus::Incomplete;
            }
            return ChunkedDecodeStatus::Complete {
                body: out,
                consumed: pos,
            };
        }
        if out.len() + chunk_size > 1024 * 1024 {
            return ChunkedDecodeStatus::Invalid;
        }
        if pos + chunk_size + 2 > raw_rest.len() {
            return ChunkedDecodeStatus::Incomplete;
        }
        out.extend_from_slice(&raw_rest[pos..pos + chunk_size]);
        pos += chunk_size + 2;
    }
}

struct ParsedHttpRequest {
    method: String,
    uri: String,
    body: Vec<u8>,
    keep_alive: bool,
    host: Option<String>,
    origin: Option<String>,
    referer: Option<String>,
    sec_fetch_site: Option<String>,
    content_type: Option<String>,
}

fn read_next_http_request(
    stream: &mut TcpStream,
    pending: &mut Vec<u8>,
) -> Option<ParsedHttpRequest> {
    let mut chunk = [0u8; 4096];

    // Idle wait before receiving next request on a Keep-Alive socket
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));

    let hdr_end = loop {
        if let Some(pos) = pending.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if pending.len() > 65536 {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => {
                if pending.is_empty() {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                }
                pending.extend_from_slice(&chunk[..n]);
            }
            Err(ref e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    };

    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));

    let headers_str = String::from_utf8_lossy(&pending[..hdr_end]).to_string();
    let mut lines = headers_str.lines();
    let first_line = lines.next()?;
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }

    let method = parts[0].to_uppercase();
    let uri = parts[1].to_string();
    let version = parts.get(2).copied().unwrap_or("HTTP/1.1");

    let mut content_length: usize = 0;
    let mut is_chunked = false;
    let mut expect_continue = false;
    let mut conn_close = false;
    let mut conn_keep_alive = false;
    let mut host: Option<String> = None;
    let mut origin: Option<String> = None;
    let mut referer: Option<String> = None;
    let mut sec_fetch_site: Option<String> = None;
    let mut content_type: Option<String> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-length") {
                if let Ok(len) = val.parse::<usize>() {
                    content_length = len.min(1024 * 1024);
                }
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if key.eq_ignore_ascii_case("expect")
                && val.to_ascii_lowercase().contains("100-continue")
            {
                expect_continue = true;
            } else if key.eq_ignore_ascii_case("connection") {
                let low = val.to_ascii_lowercase();
                if low.contains("close") {
                    conn_close = true;
                } else if low.contains("keep-alive") {
                    conn_keep_alive = true;
                }
            } else if key.eq_ignore_ascii_case("host") {
                host = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("origin") {
                origin = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("referer") {
                referer = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("sec-fetch-site") {
                sec_fetch_site = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("content-type") {
                content_type = Some(val.to_string());
            }
        }
    }

    // Consume headers from pending buffer, leaving body / pipelined data intact
    pending.drain(..hdr_end + 4);

    if expect_continue
        && ((is_chunked
            && matches!(
                decode_chunked_body_with_consumed(pending),
                ChunkedDecodeStatus::Incomplete
            ))
            || (!is_chunked && pending.len() < content_length))
    {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        let _ = stream.flush();
    }

    let final_body = if is_chunked {
        loop {
            match decode_chunked_body_with_consumed(pending) {
                ChunkedDecodeStatus::Complete { body, consumed } => {
                    pending.drain(..consumed);
                    break body;
                }
                ChunkedDecodeStatus::Invalid => return None,
                ChunkedDecodeStatus::Incomplete => {
                    if pending.len() > 1024 * 1024 {
                        return None;
                    }
                    match stream.read(&mut chunk) {
                        Ok(0) => return None,
                        Ok(n) => pending.extend_from_slice(&chunk[..n]),
                        Err(ref e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => return None,
                    }
                }
            }
        }
    } else {
        while pending.len() < content_length {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => pending.extend_from_slice(&chunk[..n]),
                Err(ref e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let take = content_length.min(pending.len());
        pending.drain(..take).collect()
    };

    let keep_alive = if conn_close {
        false
    } else if version.eq_ignore_ascii_case("HTTP/1.0") {
        conn_keep_alive
    } else {
        true
    };

    Some(ParsedHttpRequest {
        method,
        uri,
        body: final_body,
        keep_alive,
        host,
        origin,
        referer,
        sec_fetch_site,
        content_type,
    })
}

fn parse_json_f32(v: Option<&serde_json::Value>) -> Option<f32> {
    let val = v?;
    if let Some(f) = val.as_f64() {
        Some(f as f32)
    } else if let Some(s) = val.as_str() {
        s.trim().parse::<f32>().ok()
    } else {
        None
    }
}

fn parse_json_u64(v: Option<&serde_json::Value>) -> Option<u64> {
    let val = v?;
    if let Some(u) = val.as_u64() {
        Some(u)
    } else if let Some(i) = val.as_i64() {
        Some(i.max(0) as u64)
    } else if let Some(f) = val.as_f64() {
        Some(f.max(0.0) as u64)
    } else if let Some(s) = val.as_str() {
        s.trim()
            .parse::<i64>()
            .map(|n| n.max(0) as u64)
            .ok()
            .or_else(|| s.trim().parse::<f64>().map(|f| f.max(0.0) as u64).ok())
    } else {
        None
    }
}

fn parse_json_usize(v: Option<&serde_json::Value>) -> Option<usize> {
    let val = v?;
    if let Some(u) = val.as_u64() {
        Some(u as usize)
    } else if let Some(i) = val.as_i64() {
        (i >= 0).then_some(i as usize)
    } else if let Some(s) = val.as_str() {
        s.trim().parse::<usize>().ok()
    } else {
        None
    }
}

fn write_http_response(stream: &mut TcpStream, bytes: &[u8]) -> bool {
    if stream.write_all(bytes).is_err() {
        return false;
    }
    stream.flush().is_ok()
}

fn conn_header(keep_alive: bool) -> &'static str {
    if keep_alive {
        "keep-alive"
    } else {
        "close"
    }
}

fn send_method_not_allowed(stream: &mut TcpStream, keep_alive: bool) -> bool {
    let resp = format!(
        "HTTP/1.1 405 Method Not Allowed\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nX-XSS-Protection: 1; mode=block\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 18\r\nConnection: {}\r\n\r\nMethod Not Allowed",
        conn_header(keep_alive)
    );
    write_http_response(stream, resp.as_bytes())
}

fn send_not_found(stream: &mut TcpStream, keep_alive: bool) -> bool {
    let resp = format!(
        "HTTP/1.1 404 Not Found\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Length: 0\r\nConnection: {}\r\n\r\n",
        conn_header(keep_alive)
    );
    write_http_response(stream, resp.as_bytes())
}

fn send_forbidden(stream: &mut TcpStream, keep_alive: bool) -> bool {
    let resp = format!(
        "HTTP/1.1 403 Forbidden\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 9\r\nConnection: {}\r\n\r\nForbidden",
        conn_header(keep_alive)
    );
    write_http_response(stream, resp.as_bytes())
}

fn extract_url_authority(raw: &str) -> Option<&str> {
    let after_scheme = raw.split_once("://")?.1;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        None
    } else {
        Some(authority)
    }
}

fn is_csrf_safe_post(req: &ParsedHttpRequest) -> bool {
    if let Some(ref sfs) = req.sec_fetch_site {
        if sfs.eq_ignore_ascii_case("cross-site") {
            return false;
        }
    }

    if let Some(ref origin) = req.origin {
        if origin.eq_ignore_ascii_case("null") {
            return false;
        }
        let Some(ref host) = req.host else {
            return false;
        };
        let Some(origin_auth) = extract_url_authority(origin) else {
            return false;
        };
        if !origin_auth.eq_ignore_ascii_case(host.trim()) {
            return false;
        }
    } else if let Some(ref referer) = req.referer {
        let Some(ref host) = req.host else {
            return false;
        };
        let Some(ref_auth) = extract_url_authority(referer) else {
            return false;
        };
        if !ref_auth.eq_ignore_ascii_case(host.trim()) {
            return false;
        }
    }

    if let Some(ref ct) = req.content_type {
        let low = ct.trim().to_ascii_lowercase();
        if low.starts_with("text/plain")
            || low.starts_with("application/x-www-form-urlencoded")
            || low.starts_with("multipart/form-data")
        {
            return false;
        }
    }

    true
}

fn handle_http_client(
    stream: &mut TcpStream,
    player: &AudioPlayer,
    db: &DbPool,
    state: &WebServerState,
) {
    // On Windows (Winsock), accepted sockets inherit nonblocking=true from a nonblocking listener.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    // Security: restrict to local network / loopback (fail-closed if peer_addr fails)
    match stream.peer_addr() {
        Ok(peer) if is_private_or_local_ip(peer.ip()) => {}
        _ => {
            let resp = "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\nContent-Length: 45\r\nConnection: close\r\n\r\nForbidden: Access restricted to local network";
            let _ = write_http_response(stream, resp.as_bytes());
            return;
        }
    }

    let mut pending = Vec::with_capacity(4096);

    loop {
        let req = match read_next_http_request(stream, &mut pending) {
            Some(r) => r,
            None => break,
        };
        let keep_alive = req.keep_alive;
        let ok = handle_single_http_request(stream, player, db, state, req);
        if !ok || !keep_alive {
            break;
        }
    }
}

fn handle_single_http_request(
    stream: &mut TcpStream,
    player: &AudioPlayer,
    db: &DbPool,
    state: &WebServerState,
    req: ParsedHttpRequest,
) -> bool {
    let is_post_allowed = is_csrf_safe_post(&req);
    let ParsedHttpRequest {
        method,
        uri,
        body: body_bytes,
        keep_alive,
        ..
    } = req;

    if method != "GET" && method != "POST" {
        return send_method_not_allowed(stream, keep_alive);
    }

    if method == "POST" && !is_post_allowed {
        return send_forbidden(stream, keep_alive);
    }

    let path_only = uri.split('?').next().unwrap_or(&uri);

    if method == "GET" {
        if path_only == "/" || path_only == "/index.html" {
            let html = get_web_remote_html();
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nX-XSS-Protection: 1; mode=block\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n{}",
                html.len(),
                conn_header(keep_alive),
                html
            );
            return write_http_response(stream, response.as_bytes());
        }
        if path_only == "/Sonic-Flame.ico" {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/x-icon\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n",
                FAVICON_BYTES.len(),
                conn_header(keep_alive)
            );
            let mut full = Vec::with_capacity(header.len() + FAVICON_BYTES.len());
            full.extend_from_slice(header.as_bytes());
            full.extend_from_slice(FAVICON_BYTES);
            return write_http_response(stream, &full);
        }
        if path_only.starts_with("/api/") {
            // Match old MusicPlayer2: all /api/* routes are POST-only to prevent CSRF link/img spoofing
            return send_method_not_allowed(stream, keep_alive);
        } else {
            return send_not_found(stream, keep_alive);
        }
    }

    let json_body: Option<serde_json::Value> = if !body_bytes.is_empty() {
        serde_json::from_slice(&body_bytes).ok()
    } else {
        None
    };

    match path_only {
        "/api/status" => {
            let status = player.get_status();
            let safe_vol = if status.volume.is_finite() {
                status.volume.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let snap = state.snapshot.lock();
            let mut duration_ms = status.duration_ms;
            if duration_ms == 0 && snap.current_index >= 0 {
                if let Some(item) = snap.playlist.get(snap.current_index as usize) {
                    if item.duration > 0.0 {
                        duration_ms = (item.duration * 1000.0).round() as u64;
                    }
                }
            }
            let json = serde_json::json!({
                "playing": status.state == PlaybackState::Playing,
                "position": status.position_ms,
                "duration": duration_ms,
                "volume": safe_vol,
                "repeat": normalize_repeat_for_client(&snap.repeat_mode),
                "sort_mode": snap.sort_mode,
            });
            send_json_value(stream, &json, keep_alive)
        }

        "/api/playing_data" => {
            let status = player.get_status();
            let safe_vol = if status.volume.is_finite() {
                status.volume.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let snap = state.snapshot.lock();

            let mut current_index: i32 = snap.current_index;
            let mut is_fav = false;
            let mut duration_ms = status.duration_ms;

            let mut resolved_fp = status.active_filepath.clone();
            if let Some(ref fp) = resolved_fp {
                let fp_norm = norm_path(fp);
                if let Some(pos) = snap
                    .playlist
                    .iter()
                    .position(|t| norm_path(&t.filepath) == fp_norm)
                {
                    current_index = pos as i32;
                    is_fav = snap.playlist[pos].is_favorite;
                    if duration_ms == 0 && snap.playlist[pos].duration > 0.0 {
                        duration_ms = (snap.playlist[pos].duration * 1000.0).round() as u64;
                    }
                } else if let Ok(conn) = db.get() {
                    is_fav = conn
                        .query_row(
                            "SELECT is_favorite FROM tracks WHERE filepath = ?1 LIMIT 1",
                            rusqlite::params![fp],
                            |r| r.get::<_, i64>(0),
                        )
                        .map(|v| v != 0)
                        .unwrap_or(false);
                }
            } else if current_index >= 0 {
                if let Some(item) = snap.playlist.get(current_index as usize) {
                    resolved_fp = Some(item.filepath.clone());
                    is_fav = item.is_favorite;
                    if duration_ms == 0 && item.duration > 0.0 {
                        duration_ms = (item.duration * 1000.0).round() as u64;
                    }
                }
            }

            let json = serde_json::json!({
                "status": {
                    "playing": status.state == PlaybackState::Playing,
                    "position": status.position_ms,
                    "duration": duration_ms,
                    "volume": safe_vol,
                    "repeat": normalize_repeat_for_client(&snap.repeat_mode),
                },
                "current_index": current_index,
                "current_track_filepath": resolved_fp,
                "is_favorite": is_fav,
                "accent_color": snap.accent_color,
                "sort_mode": snap.sort_mode,
            });
            send_json_value(stream, &json, keep_alive)
        }

        "/api/track" => {
            let status = player.get_status();
            let (active_fp, matched_item, playlist_title) = {
                let snap = state.snapshot.lock();
                let active_fp = status.active_filepath.or_else(|| {
                    if snap.current_index >= 0 && (snap.current_index as usize) < snap.playlist.len() {
                        Some(snap.playlist[snap.current_index as usize].filepath.clone())
                    } else {
                        None
                    }
                });
                let matched_item = active_fp.as_ref().and_then(|fp| {
                    let fp_norm = norm_path(fp);
                    snap.playlist
                        .iter()
                        .find(|t| norm_path(&t.filepath) == fp_norm)
                        .cloned()
                });
                (active_fp, matched_item, snap.playlist_title.clone())
            };

            if let Some(fp) = active_fp {
                let mut title = String::new();
                let mut artist = String::new();
                let mut album = String::new();
                let mut duration = (status.duration_ms as f64) / 1000.0;
                let mut genre = String::new();
                let mut bitrate: Option<i32> = None;
                let mut is_fav = false;

                if let Some(item) = matched_item {
                    title = item.title;
                    artist = item.artist;
                    album = item.album;
                    if item.duration > 0.0 {
                        duration = item.duration;
                    }
                    genre = item.genre;
                    bitrate = item.bitrate;
                    is_fav = item.is_favorite;
                } else if let Ok(conn) = db.get() {
                    if let Ok(mut stmt) = conn.prepare_cached(
                        "SELECT title, artist, album, duration, genre, bitrate, is_favorite FROM tracks WHERE filepath = ?1 LIMIT 1",
                    ) {
                        if let Ok(row) = stmt.query_row(rusqlite::params![fp], |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, f64>(3)?,
                                r.get::<_, String>(4)?,
                                r.get::<_, Option<i32>>(5)?,
                                r.get::<_, i64>(6)?,
                            ))
                        }) {
                            title = row.0;
                            artist = row.1;
                            album = row.2;
                            if row.3 > 0.0 {
                                duration = row.3;
                            }
                            genre = row.4;
                            bitrate = row.5;
                            is_fav = row.6 != 0;
                        }
                    }
                }

                if title.is_empty() {
                    title = Path::new(&fp)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("SonicFlame Player")
                        .to_string();
                }

                let cover_b64 = encode_cover_for_web_client(&fp, state);

                let json = serde_json::json!({
                    "title": title,
                    "artist": artist,
                    "album": album,
                    "duration": duration,
                    "genre": genre,
                    "bitrate": bitrate,
                    "is_favorite": is_fav,
                    "cover": cover_b64,
                    "playlist_title": playlist_title,
                });
                send_json_value(stream, &json, keep_alive)
            } else {
                send_json_value(stream, &serde_json::Value::Null, keep_alive)
            }
        }

        "/api/playlist" => {
            let snap = state.snapshot.lock();
            let list: Vec<serde_json::Value> = snap
                .playlist
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "title": t.title,
                        "artist": t.artist,
                        "album": t.album,
                        "duration": t.duration,
                    })
                })
                .collect();
            send_json_value(stream, &serde_json::Value::Array(list), keep_alive)
        }

        "/api/accent_color" => {
            let color = state.snapshot.lock().accent_color.clone();
            send_json_value(stream, &serde_json::json!({ "color": color }), keep_alive)
        }

        "/api/play" => {
            if !crate::commands::window::is_main_window_locked() {
                let status = player.get_status();
                if status.state == PlaybackState::Paused {
                    let _ = player.resume();
                    crate::windows_integration::smtc_set_playing(true, Some(status.position_ms));
                }
                state.emit_play();
            }
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/pause" => {
            let pos_ms = player.get_status().position_ms;
            let _ = player.pause();
            crate::windows_integration::smtc_set_playing(false, Some(pos_ms));
            state.emit_pause();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/next" => {
            state.emit_next();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/previous" | "/api/prev" => {
            state.emit_prev();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/volume" => {
            let val_opt = parse_json_f32(json_body.as_ref().and_then(|v| v.get("value")));
            if let Some(vol) = val_opt {
                if vol.is_finite() {
                    let clamped = vol.clamp(0.0, 1.0);
                    let _ = player.set_volume(clamped);
                    state.emit_volume(clamped);
                }
            }
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/seek" => {
            let pos_opt = parse_json_u64(json_body.as_ref().and_then(|v| v.get("position")));
            if let Some(pos_ms) = pos_opt {
                let _ = player.seek(pos_ms);
                crate::windows_integration::smtc_set_position(pos_ms);
                state.emit_seek(pos_ms);
            }
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/play_track" => {
            let idx_opt = parse_json_usize(json_body.as_ref().and_then(|v| v.get("index")));
            if let Some(idx) = idx_opt {
                let len = state.snapshot.lock().playlist.len();
                if idx < len {
                    state.emit_play_track(idx);
                }
            }
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/folders" => {
            let mut result: Vec<serde_json::Value> = Vec::new();
            if let Ok(conn) = db.get() {
                let root_folder = queries::get_setting(&conn, "library_folder")
                    .ok()
                    .flatten()
                    .unwrap_or_default();

                if !root_folder.is_empty() {
                    let total_tracks: i64 = conn
                        .query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0))
                        .unwrap_or(0);

                    result.push(serde_json::json!({
                        "path": root_folder,
                        "name": "Вся музыка",
                        "track_count": total_tracks,
                    }));

                    if let Ok(folders) = queries::get_all_library_folders(&conn, &root_folder) {
                        let root_norm = norm_path(&root_folder);
                        for (fp, count) in folders {
                            if norm_path(&fp) == root_norm {
                                continue;
                            }
                            let name = Path::new(&fp)
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| fp.clone());
                            result.push(serde_json::json!({
                                "path": fp,
                                "name": name,
                                "track_count": count,
                            }));
                        }
                    }
                }
            }
            send_json_value(stream, &serde_json::Value::Array(result), keep_alive)
        }

        "/api/play_folder" => {
            let folder_path_opt = json_body
                .as_ref()
                .and_then(|v| v.get("path"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            if let Some(folder_path) = folder_path_opt {
                if !folder_path.is_empty() && Path::new(&folder_path).is_dir() {
                    let is_safe = if let Ok(conn) = db.get() {
                        let root = queries::get_setting(&conn, "library_folder")
                            .ok()
                            .flatten()
                            .unwrap_or_default();
                        if root.is_empty() {
                            false
                        } else {
                            match (std::fs::canonicalize(&root), std::fs::canonicalize(&folder_path)) {
                                (Ok(canon_root), Ok(canon_folder)) => {
                                    canon_folder == canon_root || canon_folder.starts_with(&canon_root)
                                }
                                _ => false,
                            }
                        }
                    } else {
                        false
                    };

                    if is_safe {
                        state.emit_play_folder(&folder_path);
                    }
                }
            }
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/toggle_favorite" => {
            let status = player.get_status();
            let active_fp = status.active_filepath.or_else(|| {
                let snap = state.snapshot.lock();
                if snap.current_index >= 0 {
                    snap.playlist
                        .get(snap.current_index as usize)
                        .map(|t| t.filepath.clone())
                } else {
                    None
                }
            });
            if let Some(ref fp) = active_fp {
                if let Ok(conn) = db.get() {
                    if let Ok(new_fav) = queries::toggle_track_favorite(&conn, fp) {
                        let fp_norm = norm_path(fp);
                        {
                            let mut snap = state.snapshot.lock();
                            for item in snap.playlist.iter_mut() {
                                if norm_path(&item.filepath) == fp_norm {
                                    item.is_favorite = new_fav;
                                }
                            }
                        }
                        state.emit_toggle_favorite(fp, new_fav);
                    }
                }
            }
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/toggle_repeat" => {
            let next_mode = {
                let mut snap = state.snapshot.lock();
                let next = next_repeat_mode_frontend(&snap.repeat_mode).to_string();
                snap.repeat_mode = next.clone();
                next
            };
            state.emit_toggle_repeat(&next_mode);
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/play_favorites" => {
            state.emit_play_favorites();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/play_top" => {
            state.emit_play_top();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/play_similar" => {
            state.emit_play_similar();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/play_artist" => {
            state.emit_play_artist();
            send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive)
        }

        "/api/check" => {
            send_json_value(
                stream,
                &serde_json::json!({ "computer_name": get_computer_name() }),
                keep_alive,
            )
        }

        "/api/shutdown" => {
            let allowed = state.allow_remote_shutdown.load(Ordering::SeqCst);
            if !allowed {
                send_json_value(
                    stream,
                    &serde_json::json!({ "ok": false, "error": "Remote shutdown is disabled" }),
                    keep_alive,
                )
            } else {
                let sent = send_json_value(stream, &serde_json::json!({ "ok": true }), keep_alive);
                let bridge_opt = state.app_bridge.lock().clone();
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(250));
                    if let Some(bridge) = bridge_opt {
                        bridge.exit_app();
                    } else {
                        std::process::exit(0);
                    }
                });
                sent
            }
        }

        _ => send_not_found(stream, keep_alive),
    }
}

fn send_json_value(stream: &mut TcpStream, value: &serde_json::Value, keep_alive: bool) -> bool {
    let body = value.to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nX-XSS-Protection: 1; mode=block\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n{}",
        body.len(),
        conn_header(keep_alive),
        body
    );
    write_http_response(stream, response.as_bytes())
}

fn get_web_remote_html() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="ru">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0, user-scalable=no">
    <title>SonicFlame Player</title>
    <link rel="icon" type="image/x-icon" href="/Sonic-Flame.ico">
    <style>
        :root { --accent-color: #ed6a02; }
        * { margin: 0; padding: 0; box-sizing: border-box; }
        html, body {
            background: #000; color: #fff;
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
            height: 100%; width: 100%; overflow-x: hidden;
        }
        body {
            display: flex; justify-content: center; align-items: flex-start;
            padding: 26px 16px; min-height: 100vh;
        }
        .container {
            width: 100%; max-width: 900px;
            display: flex; gap: 4px;
        }
        .player-section {
            display: flex; flex-direction: row; align-items: flex-start;
            gap: 16px; flex-shrink: 0;
            position: sticky;
            top: 26px;
            max-height: calc(100vh - 52px);
            overflow: hidden;
        }
        .player-main {
            display: flex; flex-direction: column; align-items: center;
            width: 44%;
            min-width: 360px; max-width: 420px;
        }
        .cover {
            width: 100%; aspect-ratio: 1;
            max-width: 420px; border-radius: 12px;
            background: #1a1a1a; display: flex; align-items: center; justify-content: center;
            box-shadow: 0 8px 32px rgba(0,0,0,0.5); margin-bottom: 16px;
        }
        .cover img { width: 100%; height: 100%; object-fit: cover; border-radius: 12px; }
        .track-info {
            text-align: center; margin-bottom: 16px; width: 100%;
            min-height: 56px;
        }
        .track-title {
            font-size: 15px; font-weight: bold;
            color: #fff; margin-bottom: 4px;
            white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
        }
        .track-artist {
            font-size: 13px; color: var(--accent-color);
            white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
        }
        .track-album {
            font-size: 11px; color: #666; margin-top: 2px;
            white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
        }
        .seek-container { display: flex; align-items: center; gap: 10px; width: 100%; margin-bottom: 12px; }
        .seek-bar {
            flex: 1 1 auto; height: 4px; min-width: 0;
            -webkit-appearance: none; appearance: none;
            background: transparent;
            border-radius: 2px; outline: none; cursor: pointer;
        }
        .seek-bar::-webkit-slider-thumb {
            -webkit-appearance: none;
            width: 14px; height: 14px; margin-top: -5px;
            background: var(--accent-color); border-radius: 50%; cursor: pointer;
        }
        .seek-bar::-moz-range-thumb {
            width: 14px; height: 14px;
            background: var(--accent-color); border-radius: 50%; cursor: pointer; border: none;
        }
        .seek-bar::-webkit-slider-runnable-track {
            height: 4px; border-radius: 2px;
            background: linear-gradient(to right, var(--accent-color) var(--seek-before-width, 0%), #333 var(--seek-before-width, 0%));
        }
        .seek-bar::-moz-range-track {
            height: 4px; border-radius: 2px;
            background: linear-gradient(to right, var(--accent-color) var(--seek-before-width, 0%), #333 var(--seek-before-width, 0%));
        }
        .time-display { font-size: 11px; color: #fff; white-space: nowrap; }
        .time-current { flex: 0 0 auto; }
        .time-total { flex: 0 0 auto; }
        .controls {
            display: flex; justify-content: center; align-items: center; gap: 20px; margin-bottom: 12px;
            position: relative;
        }
        .btn {
            background: none; border: none; color: #fff; cursor: pointer;
            transition: color 0.2s; display: flex; align-items: center; justify-content: center;
            padding: 0;
        }
        .btn:hover { color: #ccc; }
        .btn:active { color: #888; }
        .btn svg { fill: currentColor; }
        .btn-play { width: 78px; height: 78px; }
        .playlist-section {
            flex: 1; min-width: 0; display: flex; flex-direction: column;
            overflow: hidden; border-radius: 8px;
        }
        .playlist {
            background: #0a0a0a; border-radius: 8px;
            flex: 1; overflow-y: auto;
            min-height: 200px; max-height: calc(100vh - 80px);
        }
        .playlist::-webkit-scrollbar { width: 6px; }
        .playlist::-webkit-scrollbar-track { background: #0a0a0a; }
        .playlist::-webkit-scrollbar-thumb { background: #333; border-radius: 3px; }
        .playlist::-webkit-scrollbar-thumb:hover { background: #444; }
        .folder-dropdown::-webkit-scrollbar { width: 4px; }
        .folder-dropdown::-webkit-scrollbar-track { background: #0a0a0a; }
        .folder-dropdown::-webkit-scrollbar-thumb { background: #333; border-radius: 2px; }
        .folder-dropdown::-webkit-scrollbar-thumb:hover { background: #444; }
        .offline-overlay {
            display: none; position: fixed; top: 0; left: 0; width: 100%; height: 100%;
            background: rgba(0,0,0,0.95); flex-direction: column; justify-content: center;
            align-items: center; gap: 20px; z-index: 1000;
        }
        .offline-overlay.visible { display: flex; }
        .offline-text { color: #888; font-size: 16px; text-align: center; }
        .btn-refresh {
            padding: 12px 24px; background: var(--accent-color); color: #fff;
            border: none; border-radius: 8px; font-size: 14px; cursor: pointer;
        }
        .btn-refresh:hover { opacity: 0.9; }
        .folder-dropdown {
            display: none; position: absolute; bottom: 5px; left: -10px;
            background: #0a0a0a; border: 1px solid #333; border-radius: 8px;
            min-width: 240px; max-height: 480px; overflow-y: auto; z-index: 100;
        }
        .folder-dropdown.visible { display: block; }
        .folder-item {
            padding: 10px 12px; cursor: pointer; display: flex;
            justify-content: space-between; align-items: center; border-bottom: 1px solid #222;
        }
        .folder-item:hover { background: #151515; }
        .folder-item .path {
            color: #fff; font-size: 12px; white-space: nowrap;
            overflow: hidden; text-overflow: ellipsis; max-width: 220px;
        }
        .folder-item .count { color: #999; font-size: 11px; margin-left: 8px; flex-shrink: 0; }
        .playlist-item {
            padding: 10px 12px; border-bottom: 1px solid #1a1a1a; cursor: pointer;
            display: flex; justify-content: space-between; align-items: center;
            height: 52px; box-sizing: border-box;
        }
        .playlist-item:hover { background: #151515; }
        .playlist-item.active {
            background: #1a1a1a; border-left: 3px solid var(--accent-color); padding-left: 9px;
        }
        .playlist-item .info { display: flex; flex-direction: column; justify-content: center; min-width: 0; flex: 1; }
        .playlist-item .title { font-size: 13px; color: #fff; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
        .playlist-item .artist { font-size: 11px; color: #666; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
        .playlist-item .duration { font-size: 11px; color: #666; white-space: nowrap; margin-left: 8px; flex-shrink: 0; }
        @media (max-width: 790px) {
            body { padding: 0 12px 12px; }
            .container { flex-direction: column; align-items: center; gap: 6px; }
            .player-section {
                width: 100%; justify-content: center; position: sticky; top: 0;
                max-height: none; background: #000; z-index: 10; padding: 12px 0 6px 0;
                box-shadow: 0 4px 12px rgba(0,0,0,0.5);
            }
            .player-main { width: 90%; max-width: none; min-width: 0; }
            .cover { width: 90%; margin-left: auto; margin-right: auto; }
            .playlist-section { width: 100%; min-height: 200px; }
            .playlist { max-height: none; }
        }
    </style>
</head>
<body>
    <div class="container">
        <div class="player-section">
            <div class="player-main">
                <div class="cover" id="cover"></div>
                <div class="track-info">
                    <div class="track-title" id="title">-</div>
                    <div class="track-artist" id="artist">-</div>
                    <div class="track-album" id="album">-</div>
                </div>
                <div class="seek-container">
                    <span class="time-display time-current" id="currentTime">0:00</span>
                    <input type="range" class="seek-bar" id="seek" min="0" max="100" value="0">
                    <span class="time-display time-total" id="totalTime">0:00</span>
                </div>
                <div class="controls">
                    <button class="btn" id="folderBtn" title="Выбрать папку">
                        <svg width="26" height="26" viewBox="0 0 24 24"><path d="M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z"/></svg>
                    </button>
                    <button class="btn" id="prevBtn">
                        <svg width="32" height="32" viewBox="0 0 24 24"><path d="M6 6h2v12H6zm3.5 6l8.5 6V6z"/></svg>
                    </button>
                    <button class="btn btn-play" id="playBtn">
                        <svg id="playIcon" width="44" height="44" viewBox="0 0 24 24"><path d="M8 5v14l11-7z"/></svg>
                    </button>
                    <button class="btn" id="nextBtn">
                        <svg width="32" height="32" viewBox="0 0 24 24"><path d="M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z"/></svg>
                    </button>
                    <button class="btn" id="heartBtn" title="Избранное">
                        <svg width="28" height="28" viewBox="0 0 24 24"><path d="M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z"/></svg>
                    </button>
                    <div class="folder-dropdown" id="folderDropdown">
                        <div class="folder-list" id="folderList"></div>
                    </div>
                </div>
            </div>
        </div>
        <div class="playlist-section">
            <div class="playlist" id="playlist"></div>
        </div>
    </div>
    <div class="offline-overlay" id="offlineOverlay">
        <div class="offline-text">Плеер выключен</div>
        <button class="btn-refresh" onclick="location.reload()">Обновить страницу</button>
    </div>
    <script>
        let currentIndex = -1;
        let currentFilepath = null;
        let isPlaying = false;
        let isOffline = false;
        let pollInterval = null;
        let lastPlaylistCount = -1;
        let clientSeekTimer = null;

        async function fetchWithTimeout(url, options = {}, timeout = 3000) {
            const controller = new AbortController();
            const id = setTimeout(() => controller.abort(), timeout);
            try {
                const res = await fetch(url, { ...options, signal: controller.signal });
                clearTimeout(id);
                return res;
            } catch (e) {
                clearTimeout(id);
                if (e.name !== 'AbortError') showOffline();
                return null;
            }
        }

        function formatTime(ms) {
            const s = Math.floor(ms / 1000);
            const m = Math.floor(s / 60);
            return m + ':' + (s % 60).toString().padStart(2, '0');
        }

        function showOffline() {
            isOffline = true;
            clearInterval(pollInterval);
            document.getElementById('offlineOverlay').classList.add('visible');
        }

        function hideOffline() {
            isOffline = false;
            document.getElementById('offlineOverlay').classList.remove('visible');
        }

        function animateSeekBar() {
            const seekBar = document.getElementById('seek');
            const currentTimeDisplay = document.getElementById('currentTime');
            let currentValue = parseFloat(seekBar.value);
            let maxValue = parseFloat(seekBar.max);
            if (currentValue < maxValue) {
                currentValue += 100;
                seekBar.value = currentValue;
                currentTimeDisplay.textContent = formatTime(currentValue);
                const percent = maxValue > 0 ? (currentValue / maxValue) * 100 : 0;
                seekBar.style.setProperty('--seek-before-width', percent + '%');
            }
        }

        let initialLoad = true;

        async function updateStatus() {
            if (isOffline) return;
            const res = await fetchWithTimeout('/api/playing_data', {method: 'POST'}, 3000);
            if (!res || !res.ok) {
                if (!isOffline) showOffline();
                return;
            }
            hideOffline();
            try {
                const data = await res.json();
                document.documentElement.style.setProperty('--accent-color', data.accent_color);
                const heartIcon = document.getElementById('heartBtn');
                if (heartIcon) heartIcon.style.color = data.is_favorite ? 'var(--accent-color)' : '#fff';

                const status = data.status;
                const newIndex = data.current_index;
                const newFilepath = data.current_track_filepath;
                const trackChanged = (newIndex !== currentIndex || newFilepath !== currentFilepath) && newIndex !== -1;

                if (trackChanged) {
                    currentIndex = newIndex;
                    currentFilepath = newFilepath;
                    highlightCurrentTrack();
                }

                if (initialLoad || trackChanged) {
                    initialLoad = false;
                    await updateTrackInfo();
                }

                const prevPlaying = isPlaying;
                isPlaying = status.playing;
                if (isPlaying && !prevPlaying) {
                    await updateTrackInfo();
                }

                const playIcon = document.getElementById('playIcon');
                playIcon.innerHTML = status.playing
                    ? '<path d="M6 19h4V5H6v14zm8-14v14h4V5h-4z"/>'
                    : '<path d="M8 5v14l11-7z"/>';

                const seekBar = document.getElementById('seek');
                seekBar.value = status.position;
                seekBar.max = status.duration || 100;
                const percent = status.duration > 0 ? (status.position / status.duration) * 100 : 0;
                seekBar.style.setProperty('--seek-before-width', percent + '%');

                document.getElementById('currentTime').textContent = formatTime(status.position);
                document.getElementById('totalTime').textContent = formatTime(status.duration);

                if (status.playing && !clientSeekTimer) {
                    clientSeekTimer = setInterval(animateSeekBar, 100);
                } else if (!status.playing && clientSeekTimer) {
                    clearInterval(clientSeekTimer);
                    clientSeekTimer = null;
                }
            } catch (e) {
                if (!isOffline) showOffline();
            }
        }

        function escapeHtml(str) {
            return String(str ?? '')
                .replace(/&/g, '&amp;')
                .replace(/</g, '&lt;')
                .replace(/>/g, '&gt;')
                .replace(/"/g, '&quot;')
                .replace(/'/g, '&#39;');
        }

        async function updatePlaylist() {
            try {
                const res = await fetch('/api/playlist', {method: 'POST'});
                if (!res.ok) return;
                const tracks = await res.json();
                const container = document.getElementById('playlist');
                if (!container || tracks.length === 0) return;
                lastPlaylistCount = tracks.length;
                container.innerHTML = tracks.map((t, i) =>
                    '<div class="playlist-item' + (i === currentIndex ? ' active' : '') + '" data-index="' + i + '">' +
                    '<div class="info"><div class="title">' + escapeHtml(t.title || '-') + '</div><div class="artist">' + escapeHtml(t.artist || '-') + '</div></div>' +
                    '<div class="duration">' + formatTime((t.duration || 0) * 1000) + '</div></div>'
                ).join('');
            } catch (e) { console.error(e); }
        }

        async function updateTrackInfo() {
            try {
                const res = await fetch('/api/track', {method: 'POST'});
                if (!res.ok) return;
                const track = await res.json();
                await updatePlaylist();
                if (!track) return;

                document.getElementById('title').textContent = track.title || '-';
                document.getElementById('artist').textContent = track.artist || '-';
                document.getElementById('album').textContent = track.album || '-';
                if (track.cover) {
                    const coverEl = document.getElementById('cover');
                    coverEl.innerHTML = '';
                    const img = document.createElement('img');
                    img.src = 'data:image/jpeg;base64,' + String(track.cover);
                    coverEl.appendChild(img);
                } else {
                    document.getElementById('cover').innerHTML = '<svg width="48" height="48" viewBox="0 0 24 24" style="fill:#333"><path d="M12 3v10.55c-.59-.34-1.27-.55-2-.55-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4V7h4V3h-6z"/></svg>';
                }
            } catch (e) { console.error(e); }
        }

        function highlightCurrentTrack() {
            const container = document.getElementById('playlist');
            if (!container) return;
            const items = container.querySelectorAll('.playlist-item');
            items.forEach((item, i) => {
                if (i === currentIndex) item.classList.add('active');
                else item.classList.remove('active');
            });
            const activeItem = container.querySelector('.playlist-item.active');
            if (activeItem) activeItem.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
        }

        document.getElementById('playBtn').onclick = () => {
            fetch(isPlaying ? '/api/pause' : '/api/play', {method: 'POST'}).then(() => updateStatus());
        };
        document.getElementById('prevBtn').onclick = () => {
            fetch('/api/previous', {method: 'POST'}).then(() => setTimeout(updateTrackInfo, 150));
        };
        document.getElementById('nextBtn').onclick = () => {
            fetch('/api/next', {method: 'POST'}).then(() => setTimeout(updateTrackInfo, 150));
        };
        document.getElementById('heartBtn').onclick = () => {
            fetch('/api/toggle_favorite', {method: 'POST'}).then(updateStatus);
        };
        document.getElementById('seek').onchange = (e) => fetch('/api/seek', {
            method: 'POST', headers: {'Content-Type': 'application/json'},
            body: JSON.stringify({position: parseInt(e.target.value)})
        });
        document.getElementById('playlist').onclick = (e) => {
            const item = e.target.closest('.playlist-item');
            if (item) {
                currentIndex = parseInt(item.dataset.index);
                highlightCurrentTrack();
                fetch('/api/play_track', {
                    method: 'POST', headers: {'Content-Type': 'application/json'},
                    body: JSON.stringify({index: currentIndex})
                }).then(() => setTimeout(updateTrackInfo, 150));
                document.querySelector('.player-section').scrollIntoView({behavior: 'smooth', block: 'start'});
            }
        };

        let folderDropdownVisible = false;
        async function loadFolders() {
            const res = await fetch('/api/folders', {method: 'POST'});
            if (!res.ok) return;
            const folders = await res.json();
            const container = document.getElementById('folderList');
            if (!container) return;
            container.innerHTML = folders.map(f =>
                '<div class="folder-item" data-path="' + escapeHtml(f.path) + '">' +
                '<span class="path" title="' + escapeHtml(f.path) + '">' + escapeHtml(f.name) + '</span>' +
                '<span class="count">' + escapeHtml(f.track_count) + '</span>' +
                '</div>'
            ).join('');
            container.querySelectorAll('.folder-item').forEach(item => {
                item.onclick = () => {
                    fetch('/api/play_folder', {
                        method: 'POST',
                        headers: {'Content-Type': 'application/json'},
                        body: JSON.stringify({path: item.dataset.path})
                    }).then(() => {
                        hideFolderDropdown();
                        setTimeout(updateTrackInfo, 250);
                    });
                };
            });
        }

        function showFolderDropdown() {
            loadFolders();
            document.getElementById('folderDropdown').classList.add('visible');
            folderDropdownVisible = true;
        }
        function hideFolderDropdown() {
            document.getElementById('folderDropdown').classList.remove('visible');
            folderDropdownVisible = false;
        }
        document.getElementById('folderBtn').onclick = (e) => {
            e.stopPropagation();
            if (folderDropdownVisible) hideFolderDropdown();
            else showFolderDropdown();
        };
        document.addEventListener('click', (e) => {
            if (!e.target.closest('#folderBtn') && !e.target.closest('#folderDropdown')) hideFolderDropdown();
        });

        updateStatus();
        pollInterval = setInterval(updateStatus, 1000);
    </script>
</body>
</html>"#
}

#[cfg(test)]
mod tests {
    use super::*;
    use r2d2::Pool;
    use r2d2_sqlite::SqliteConnectionManager;

    fn send_raw_tcp(addr: std::net::SocketAddr, req: &[u8]) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.write_all(req).unwrap();
        s.flush().unwrap();
        let mut resp = Vec::new();
        let _ = s.read_to_end(&mut resp);
        String::from_utf8_lossy(&resp).into_owned()
    }

    fn read_http_response_from_stream(stream: &mut TcpStream, buf: &mut Vec<u8>) -> String {
        let mut tmp = [0u8; 4096];
        loop {
            if let Some(hdr_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let hdr = String::from_utf8_lossy(&buf[..hdr_end]).into_owned();
                if hdr.starts_with("HTTP/1.1 100 Continue") {
                    buf.drain(..hdr_end + 4);
                    continue;
                }
                let content_len = hdr
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            v.trim().parse::<usize>().ok()
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                let total = hdr_end + 4 + content_len;
                while buf.len() < total {
                    let n = stream.read(&mut tmp).unwrap();
                    assert!(n > 0, "unexpected EOF while reading response body");
                    buf.extend_from_slice(&tmp[..n]);
                }
                let full: Vec<u8> = buf.drain(..total).collect();
                return String::from_utf8_lossy(&full).into_owned();
            }
            let n = stream.read(&mut tmp).unwrap();
            assert!(n > 0, "unexpected EOF while reading response headers");
            buf.extend_from_slice(&tmp[..n]);
        }
    }

    #[test]
    fn web_api_rejects_get_and_cors_and_handles_nonblocking_accept_expect_chunked() {
        let player = Arc::new(AudioPlayer::new().expect("audio player"));
        let uniq = format!("sf_web_test_{}", uuid::Uuid::new_v4());
        let db_path = std::env::temp_dir().join(format!("{}.db", uniq));
        let manager = SqliteConnectionManager::file(&db_path);
        let db = Pool::builder().max_size(2).build(manager).unwrap();
        {
            let conn = db.get().unwrap();
            crate::db::schema::init_schema(&conn).unwrap();
        }

        let state = Arc::new(WebServerState::new());
        {
            let mut snap = state.snapshot.lock();
            snap.playlist.push(WebPlaylistTrack {
                filepath: r"D:\Music\Track.flac".into(),
                title: "Test Track".into(),
                artist: "Test Artist".into(),
                album: "Album".into(),
                duration: 215.0,
                genre: "Rock".into(),
                bitrate: Some(950),
                is_favorite: true,
            });
            snap.current_index = 0;
            snap.playlist_title = "My List".into();
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();

        let p2 = player.clone();
        let db2 = db.clone();
        let st2 = state.clone();
        let running = Arc::new(AtomicBool::new(true));
        let r2 = running.clone();
        let srv_thread = thread::spawn(move || {
            while r2.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let p3 = p2.clone();
                        let db3 = db2.clone();
                        let st3 = st2.clone();
                        thread::spawn(move || handle_http_client(&mut stream, &p3, &db3, &st3));
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        // 1. GET on /api/* must return 405 and no Access-Control-Allow-Origin: *
        let r_get = send_raw_tcp(
            addr,
            b"GET /api/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        );
        assert!(r_get.starts_with("HTTP/1.1 405 Method Not Allowed"));
        assert!(!r_get.contains("Access-Control-Allow-Origin"));

        // 2. OPTIONS must also return 405
        let r_opt = send_raw_tcp(
            addr,
            b"OPTIONS /api/play HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        );
        assert!(r_opt.starts_with("HTTP/1.1 405 Method Not Allowed"));

        // 3. POST /api/playing_data returns fallback filepath/duration when player is Stopped
        let r_pd = send_raw_tcp(
            addr,
            b"POST /api/playing_data HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_pd.starts_with("HTTP/1.1 200 OK"));
        let body_pd = r_pd.split("\r\n\r\n").nth(1).unwrap();
        let json_pd: serde_json::Value = serde_json::from_str(body_pd).unwrap();
        assert_eq!(json_pd["current_index"], 0);
        assert_eq!(json_pd["current_track_filepath"], r"D:\Music\Track.flac");
        assert_eq!(json_pd["is_favorite"], true);
        assert_eq!(json_pd["status"]["duration"], 215000);

        // 4. POST with delayed body + Expect: 100-continue + string numeric value
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let body = b"{\"value\":\"0.42\"}";
        let hdr = format!(
            "POST /api/volume HTTP/1.1\r\nHost: localhost\r\nExpect: 100-continue\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        s.write_all(hdr.as_bytes()).unwrap();
        s.flush().unwrap();
        thread::sleep(Duration::from_millis(40));
        s.write_all(body).unwrap();
        s.flush().unwrap();
        let mut resp_vol = String::new();
        s.read_to_string(&mut resp_vol).unwrap();
        assert!(resp_vol.contains("HTTP/1.1 100 Continue"));
        assert!(resp_vol.contains("HTTP/1.1 200 OK"));
        assert!(resp_vol.contains("\"ok\":true"));

        // 5. POST /api/seek with Transfer-Encoding: chunked
        let r_chunked = send_raw_tcp(
            addr,
            b"POST /api/seek HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n11\r\n{\"position\":5000}\r\n0\r\n\r\n",
        );
        assert!(r_chunked.starts_with("HTTP/1.1 200 OK"));

        // 6. HTTP/1.1 Keep-Alive connection reuse across multiple sequential POST requests (OkHttp style)
        let mut ka = TcpStream::connect(addr).unwrap();
        ka.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut ka_buf = Vec::new();
        for ep in ["/api/check", "/api/status", "/api/playing_data"] {
            let req = format!(
                "POST {} HTTP/1.1\r\nHost: localhost\r\nConnection: Keep-Alive\r\nContent-Length: 0\r\n\r\n",
                ep
            );
            ka.write_all(req.as_bytes()).unwrap();
            ka.flush().unwrap();
            let resp = read_http_response_from_stream(&mut ka, &mut ka_buf);
            assert!(resp.starts_with("HTTP/1.1 200 OK"), "failed on {}", ep);
            assert!(resp.contains("Connection: keep-alive"), "missing keep-alive on {}", ep);
        }

        running.store(false, Ordering::SeqCst);
        let _ = srv_thread.join();

        // 7. Double start_web_server on the same port must remain running (no socket bind race)
        let probe_port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let srv_state = Arc::new(WebServerState::new());
        start_web_server(player.clone(), db.clone(), srv_state.clone(), probe_port, false).unwrap();
        start_web_server(player.clone(), db.clone(), srv_state.clone(), probe_port, true).unwrap();
        assert!(srv_state.is_running.load(Ordering::SeqCst));
        assert!(srv_state.allow_remote_shutdown.load(Ordering::SeqCst));
        let r_live = send_raw_tcp(
            format!("127.0.0.1:{}", probe_port).parse().unwrap(),
            b"POST /api/check HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        );
        assert!(r_live.starts_with("HTTP/1.1 200 OK"));
        assert!(r_live.contains("computer_name"));
        stop_web_server(srv_state);

        let _ = std::fs::remove_file(db_path);
    }
}
