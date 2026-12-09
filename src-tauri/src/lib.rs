//! lib.rs — SonicFlame Player Application Entry

pub mod audio;
pub mod db;
pub mod scanner;
pub mod tags;
pub mod analysis;
pub mod logger;
pub mod plugins;
pub mod windows_integration;
pub mod web;
pub mod commands;

use audio::AudioPlayer;
use commands::AppState;
use tauri::Manager;

struct TauriWebBridge(tauri::AppHandle);

impl web::WebAppBridge for TauriWebBridge {
    fn emit_json(&self, event: &str, payload: serde_json::Value) {
        use tauri::Emitter;
        let _ = self.0.emit(event, payload);
    }

    fn exit_app(&self) {
        self.0.exit(0);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logger::init_error_logger();
    let player = std::sync::Arc::new(AudioPlayer::new().expect("Failed to initialize audio engine"));
    let db = db::init_db_pool().expect("Failed to initialize SQLite database pool");
    let scan_cancel_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let web_server = std::sync::Arc::new(web::WebServerState::new());

    // Spawn continuous acoustic analysis worker in the background
    commands::analysis::spawn_continuous_analysis_worker(db.clone());

    let state = AppState {
        player: player.clone(),
        db: db.clone(),
        scan_cancel_flag,
        web_server: web_server.clone(),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            web_server.set_app_bridge(std::sync::Arc::new(TauriWebBridge(app.handle().clone())));
            audio::spawn_visualizer_worker(app.handle().clone(), player.clone());
            if let Ok(conn) = db.get() {
                // Restore loudness normalization mode on startup (enabled for all by default; fallback to legacy bool key)
                let norm_mode = if let Some(mode_str) =
                    db::queries::get_setting(&conn, "loudness_normalization_mode").unwrap_or(None)
                {
                    audio::LoudnessNormalizationMode::from_setting_str(&mode_str)
                } else if let Some(en_str) =
                    db::queries::get_setting(&conn, "loudness_normalization_enabled").unwrap_or(None)
                {
                    audio::LoudnessNormalizationMode::from_setting_str(&en_str)
                } else {
                    audio::LoudnessNormalizationMode::All
                };
                let _ = player.set_loudness_normalization_mode(norm_mode);

                // Restore preferred audio output device on startup (empty = follow system default)
                if let Ok(Some(dev_id)) = db::queries::get_setting(&conn, "audio_output_device") {
                    let normalized = audio::player::normalize_device_id(Some(dev_id));
                    player.set_output_device(normalized.clone());
                    plugins::wasm_host::sync_preview_output_device(normalized);
                }

                // Restore equalizer settings on startup
                let eq_enabled_setting = db::queries::get_setting(&conn, "eq_enabled").unwrap_or(None);
                if let Some(en_str) = eq_enabled_setting {
                    let is_en = en_str == "true" || en_str == "1";
                    let _ = player.set_equalizer_enabled(is_en);
                }
                let eq_gains_setting = db::queries::get_setting(&conn, "eq_gains").unwrap_or(None);
                if let Some(gains_json) = eq_gains_setting {
                    if let Ok(parsed) = serde_json::from_str::<Vec<f32>>(&gains_json) {
                        if parsed.len() == 10 {
                            let mut arr = [0.0f32; 10];
                            arr.copy_from_slice(&parsed);
                            let _ = player.set_equalizer_gains(arr);
                        }
                    }
                }

                if let Ok(Some(acc)) = db::queries::get_setting(&conn, "active_accent_color")
                    .or_else(|_| db::queries::get_setting(&conn, "accent_color"))
                {
                    if !acc.is_empty() {
                        web_server.snapshot.lock().accent_color = acc;
                    }
                } else if let Ok(Some(acc)) = db::queries::get_setting(&conn, "accent_color") {
                    if !acc.is_empty() {
                        web_server.snapshot.lock().accent_color = acc;
                    }
                }
                if let Ok(Some(sm)) = db::queries::get_setting(&conn, "playlist_sort_mode") {
                    if !sm.is_empty() {
                        web_server.snapshot.lock().sort_mode = sm;
                    }
                }

                let is_enabled = db::queries::get_setting(&conn, "web_server_enabled").unwrap_or(None).unwrap_or_default();
                if is_enabled == "true" || is_enabled == "1" {
                    let port_str = db::queries::get_setting(&conn, "web_server_port").unwrap_or(None).unwrap_or_else(|| "8080".to_string());
                    let port = port_str.parse::<u16>().unwrap_or(8080);
                    let shutdown_str = db::queries::get_setting(&conn, "allow_remote_shutdown").unwrap_or(None).unwrap_or_default();
                    let allow_shutdown = shutdown_str == "true" || shutdown_str == "1";
                    if let Err(e) = web::start_web_server(player.clone(), db.clone(), web_server.clone(), port, allow_shutdown) {
                        log::error!("Failed to auto-start web server on startup: {}", e);
                    }
                }
            }
            #[cfg(target_os = "windows")]
            {
                if let Some(main_win) = app.get_webview_window("main") {
                    let startup_theme = db
                        .get()
                        .ok()
                        .and_then(|conn| db::queries::get_setting(&conn, "ui_theme").ok().flatten())
                        .unwrap_or_else(|| "oled-black".to_string());
                    commands::apply_dwm_window_theme(&main_win, &startup_theme);
                    if let Ok(hwnd) = main_win.hwnd() {
                        crate::windows_integration::init_smtc(
                            hwnd.0 as isize,
                            app.handle().clone(),
                            player.clone(),
                        );
                    }
                }
            }

            // Setup system tray icon & menu (hidden until player minimizes with mini-widget)
            if let Some(tray) = app.tray_by_id("main") {
                if let (Ok(show_item), Ok(quit_item)) = (
                    tauri::menu::MenuItemBuilder::with_id("tray_show", "Показать").build(app),
                    tauri::menu::MenuItemBuilder::with_id("tray_quit", "Выход").build(app),
                ) {
                    if let Ok(menu) = tauri::menu::MenuBuilder::new(app)
                        .items(&[&show_item, &quit_item])
                        .build()
                    {
                        let _ = tray.set_menu(Some(menu));
                    }
                }
                let _ = tray.set_tooltip(Some("SonicFlame Player"));
                let _ = tray.set_visible(false);

                tray.on_menu_event(move |app_handle, event| {
                    match event.id().as_ref() {
                        "tray_show" => {
                            commands::window::restore_from_mini_widget_impl(app_handle);
                        }
                        "tray_quit" => {
                            if let Some(mini) = app_handle.get_webview_window("mini-widget-window") {
                                let _ = mini.close();
                            }
                            if let Some(t) = app_handle.tray_by_id("main") {
                                let _ = t.set_visible(false);
                            }
                            if let Some(st) = app_handle.try_state::<AppState>() {
                                windows_integration::graceful_shutdown(&st);
                            }
                            app_handle.exit(0);
                        }
                        _ => {}
                    }
                });

                tray.on_tray_icon_event(move |tray_icon, event| {
                    if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                        commands::window::restore_from_mini_widget_impl(tray_icon.app_handle());
                    }
                });
            }

            Ok(())
        })
        .manage(state)
        .on_window_event(|window, event| {
            match event {
                tauri::WindowEvent::CloseRequested { .. } => {
                    if window.label() == "main" {
                        if let Some(mini) = window.app_handle().get_webview_window("mini-widget-window") {
                            let _ = mini.close();
                        }
                        if let Some(tray) = window.app_handle().tray_by_id("main") {
                            let _ = tray.set_visible(false);
                        }
                        if let Some(app_state) = window.try_state::<AppState>() {
                            windows_integration::graceful_shutdown(&app_state);
                        }
                        window.app_handle().exit(0);
                    } else {
                        if window.label().starts_with("tageditor") || window.label().starts_with("tag-editor") {
                            for child_label in &["cover-search-window", "track-search-window", "move-folder-window"] {
                                if let Some(child) = window.app_handle().get_webview_window(child_label) {
                                    let _ = child.close();
                                }
                            }
                        }

                        // Persist subwindow dimensions on close
                        if let Ok(size) = window.inner_size() {
                            let factor = window.scale_factor().unwrap_or(1.0);
                            let lw = size.width as f64 / factor;
                            let lh = size.height as f64 / factor;
                            if lw >= 400.0 && lh >= 300.0 {
                                if let Some(app_state) = window.try_state::<AppState>() {
                                    if let Ok(conn) = app_state.db.get() {
                                        let key = if window.label().starts_with("tageditor") || window.label().starts_with("tag-editor") {
                                            "tag_editor"
                                        } else {
                                            window.label()
                                        };
                                        let _ = db::queries::save_setting(
                                            &conn,
                                            &format!("window_size_{}", key),
                                            &format!("{:.1},{:.1}", lw, lh),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                tauri::WindowEvent::Resized(size) => {
                    if window.label() == "main" {
                        if window.is_minimized().unwrap_or(false) && window.is_visible().unwrap_or(false) {
                            let should_mini = window
                                .try_state::<AppState>()
                                .and_then(|st| st.db.get().ok())
                                .and_then(|conn| db::queries::get_setting(&conn, "mini_widget_on_minimize").ok().flatten())
                                .map(|v| v == "true" || v == "1")
                                .unwrap_or(false);
                            if should_mini {
                                commands::window::minimize_to_mini_widget_impl(window.app_handle());
                            }
                        }
                    } else if window.label() != "mini-widget-window" {
                        let factor = window.scale_factor().unwrap_or(1.0);
                        let lw = size.width as f64 / factor;
                        let lh = size.height as f64 / factor;
                        if lw >= 400.0 && lh >= 300.0 {
                            if let Some(app_state) = window.try_state::<AppState>() {
                                if let Ok(conn) = app_state.db.get() {
                                    let key = if window.label().starts_with("tageditor") || window.label().starts_with("tag-editor") {
                                        "tag_editor"
                                    } else {
                                        window.label()
                                    };
                                    let _ = db::queries::save_setting(
                                        &conn,
                                        &format!("window_size_{}", key),
                                        &format!("{:.1},{:.1}", lw, lh),
                                    );
                                }
                            }
                        }
                    }
                }
                tauri::WindowEvent::Destroyed => {
                    if window.label() != "main" {
                        commands::window::unlock_main_window_for_subwindow(
                            window.app_handle(),
                            window.label(),
                        );
                    }
                }
                tauri::WindowEvent::Focused(true) => {
                    if window.label() == "main" {
                        if let Some(active_label) = commands::window::get_active_locking_window_label() {
                            if let Some(pw) = window.app_handle().get_webview_window(&active_label) {
                                let _ = pw.unminimize();
                                let _ = pw.show();
                                let _ = pw.set_focus();
                            }
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            // Playback & DSP
            commands::play_track,
            commands::pause,
            commands::resume,
            commands::stop,
            commands::seek,
            commands::set_volume,
            commands::set_crossfade_duration,
            commands::set_fade_duration_cmd,
            commands::set_loudness_normalization_mode_cmd,
            commands::get_current_playing_track_info_cmd,
            commands::set_equalizer_gains,
            commands::set_equalizer_enabled,
            commands::apply_eq_preset,
            commands::get_playback_status,
            commands::acknowledge_track_ended_cmd,
            commands::increment_track_play_count_cmd,
            commands::get_audio_devices_cmd,
            commands::set_audio_output_device_cmd,
            commands::set_visualizer_active_cmd,
            // Library & Playlists
            commands::pick_folder_cmd,
            commands::start_background_scan_cmd,
            commands::cancel_scan_cmd,
            commands::get_scan_status_cmd,
            commands::get_library_folder_cmd,
            commands::get_library_folders_cmd,
            commands::get_library_tracks_cmd,
            commands::get_library_artists_cmd,
            commands::get_all_genres_cmd,
            commands::get_folder_tracks_cmd,
            commands::save_setting_cmd,
            commands::get_setting_cmd,
            commands::get_all_settings_cmd,
            commands::get_library_stats_cmd,
            commands::reset_database_cmd,
            commands::cleanup_missing_tracks_cmd,
            commands::scan_folder_cmd,
            commands::get_playlist_tracks,
            commands::get_track_by_filepath_cmd,
            commands::toggle_track_favorite_cmd,
            commands::search_library_cmd,
            commands::show_in_folder,
            commands::delete_file_to_trash,
            commands::move_track_to_folder_cmd,
            commands::create_custom_playlist_cmd,
            commands::delete_custom_playlist_cmd,
            commands::rename_custom_playlist_cmd,
            commands::get_custom_playlists_cmd,
            commands::add_track_to_custom_playlist_cmd,
            commands::remove_track_from_custom_playlist_cmd,
            commands::save_session_state_cmd,
            commands::get_session_state_cmd,
            // Tag Editor & Online Covers
            commands::get_track_tags,
            commands::get_track_cover_cmd,
            commands::get_artist_collages_batch_cmd,
            commands::clear_cover_cache_cmd,
            commands::save_track_tags_cmd,
            commands::rename_track_file_cmd,
            commands::search_online_covers_cmd,
            commands::search_online_track_metadata_cmd,
            commands::search_online_track_matches_cmd,
            commands::pick_cover_image_cmd,
            // Acoustic Analysis & Recommendations
            commands::analyze_track_cmd,
            commands::get_similar_tracks_cmd,
            commands::analyze_library_batch_cmd,
            commands::get_analysis_status_cmd,
            commands::start_full_analysis_cmd,
            // External Plugins Subsystem
            commands::get_plugins_cmd,
            commands::install_plugin_cmd,
            commands::update_plugin_cmd,
            commands::remove_plugin_cmd,
            commands::get_plugin_ui_bundle_cmd,
            commands::call_plugin_action_cmd,
            commands::stop_plugin_preview_cmd,
            commands::toggle_plugin_cmd,
            commands::open_plugins_folder_cmd,
            commands::search_deezer_tracks_cmd,
            commands::download_flac_track_cmd,
            commands::search_ym_tracks_cmd,
            commands::get_ym_preview_url_cmd,
            commands::download_ym_track_cmd,
            // Subwindow & Multi-window Manager
            commands::open_subwindow_cmd,
            commands::close_subwindow_cmd,
            commands::set_windows_theme_corners_cmd,
            commands::get_main_window_lock_state_cmd,
            commands::minimize_to_mini_widget_cmd,
            commands::restore_from_mini_widget_cmd,
            // Remote Web Server
            commands::start_web_server_cmd,
            commands::stop_web_server_cmd,
            commands::get_web_server_status_cmd,
            commands::get_local_ip_cmd,
            commands::sync_web_server_state_cmd,
            commands::open_external_url_cmd,
            // App Updates
            commands::get_cached_update_state_cmd,
            commands::check_app_update_cmd,
            commands::dismiss_update_badge_cmd,
            commands::download_and_run_update_cmd,
            // Error Logger
            logger::log_frontend_error_cmd,
            logger::open_error_log_cmd,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
