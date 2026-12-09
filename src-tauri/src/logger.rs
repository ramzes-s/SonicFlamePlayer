//! logger.rs — Centralized Error-Only File Logger (max 300 lines)
//!
//! Captures:
//! - Rust `log::error!` calls across all backend modules
//! - Rust panics via `std::panic::set_hook`
//! - Frontend uncaught errors / unhandled rejections via `log_frontend_error_cmd`

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use log::{Level, LevelFilter, Metadata, Record};
use parking_lot::Mutex;

const MAX_ERROR_LOG_LINES: usize = 300;

static ERROR_LOG_LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static LOGGER_INITIALIZED: OnceLock<()> = OnceLock::new();

pub fn get_error_log_path() -> PathBuf {
    let mut dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("SonicFlamePlayer");
    let _ = fs::create_dir_all(&dir);
    dir.push("errors.log");
    dir
}

fn get_lines_store() -> &'static Mutex<VecDeque<String>> {
    ERROR_LOG_LINES.get_or_init(|| {
        let path = get_error_log_path();
        let mut deque = VecDeque::with_capacity(MAX_ERROR_LOG_LINES + 1);
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                if !line.trim().is_empty() {
                    deque.push_back(line.to_string());
                }
            }
            while deque.len() > MAX_ERROR_LOG_LINES {
                deque.pop_front();
            }
        }
        Mutex::new(deque)
    })
}

pub fn append_error_line(source: &str, message: &str) {
    let clean_source = source.replace(['\r', '\n'], " ");
    let clean_msg = message
        .replace(['\r', '\n'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if clean_msg.is_empty() {
        return;
    }

    let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let entry = format!("[{}] [{}] {}", ts, clean_source.trim(), clean_msg);

    let snapshot: Vec<String> = {
        let mut guard = get_lines_store().lock();
        guard.push_back(entry);
        while guard.len() > MAX_ERROR_LOG_LINES {
            guard.pop_front();
        }
        guard.iter().cloned().collect()
    };

    let path = get_error_log_path();
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)
    {
        for line in &snapshot {
            let _ = writeln!(file, "{}", line);
        }
        let _ = file.flush();
    }
}

pub fn ensure_error_log_file() -> Result<PathBuf, String> {
    let path = get_error_log_path();
    if !path.exists() {
        fs::write(&path, "").map_err(|e| format!("Не удалось создать файл лога ошибок: {}", e))?;
    }
    Ok(path)
}

struct ErrorFileLogger;

impl log::Log for ErrorFileLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Error
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let target = record.target();
            let msg = format!("{}", record.args());
            append_error_line(target, &msg);
        }
    }

    fn flush(&self) {}
}

static ERROR_LOGGER: ErrorFileLogger = ErrorFileLogger;

pub fn init_error_logger() {
    LOGGER_INITIALIZED.get_or_init(|| {
        // Pre-warm lines cache from disk
        let _ = get_lines_store();

        if log::set_logger(&ERROR_LOGGER).is_ok() {
            log::set_max_level(LevelFilter::Error);
        }

        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_else(|| "unknown".to_string());
            let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
                (*s).to_string()
            } else if let Some(s) = info.payload().downcast_ref::<String>() {
                s.clone()
            } else {
                "Box<dyn Any>".to_string()
            };
            append_error_line("rust:panic", &format!("{} (at {})", payload, location));
            prev_hook(info);
        }));
    });
}

#[tauri::command]
pub fn log_frontend_error_cmd(source: String, message: String) {
    let src = if source.trim().is_empty() {
        "frontend".to_string()
    } else {
        format!("frontend:{}", source.trim())
    };
    append_error_line(&src, &message);
}

#[tauri::command]
pub fn open_error_log_cmd() -> Result<(), String> {
    let path = ensure_error_log_file()?;
    #[cfg(target_os = "windows")]
    {
        let path_str = path.to_string_lossy().to_string();
        std::process::Command::new("rundll32.exe")
            .args(["shell32.dll,OpenAs_RunDLL", &path_str])
            .spawn()
            .map_err(|e| format!("Не удалось открыть окно выбора редактора: {}", e))?;
        return Ok(());
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("Открытие лога поддерживается только на Windows".to_string())
    }
}
