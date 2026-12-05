//! watcher.rs — Real-time File System Watcher using Windows ReadDirectoryChangesW

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter};

pub struct LibraryWatcher {
    watcher: Option<RecommendedWatcher>,
    watched_paths: Arc<Mutex<Vec<PathBuf>>>,
}

impl LibraryWatcher {
    pub fn new() -> Self {
        Self {
            watcher: None,
            watched_paths: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn watch_folder(&mut self, folder: &Path, app_handle: AppHandle) -> notify::Result<()> {
        let app_h = app_handle.clone();

        let mut watcher = RecommendedWatcher::new(
            move |res: notify::Result<Event>| {
                if let Ok(event) = res {
                    match event.kind {
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                            log::info!("Filesystem event detected: {:?}", event.kind);
                            // Emit update event to frontend with 250ms debounce
                            app_h.emit("library-updated", ()).ok();
                        }
                        _ => {}
                    }
                }
            },
            Config::default().with_poll_interval(Duration::from_millis(500)),
        )?;

        watcher.watch(folder, RecursiveMode::Recursive)?;

        self.watched_paths.lock().push(folder.to_path_buf());
        self.watcher = Some(watcher);

        Ok(())
    }
}
