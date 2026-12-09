//! windows_integration/smtc.rs — Windows System Media Transport Controls (SMTC) Integration
//!
//! Connects SonicFlame Player to Windows 10/11 hardware media keys, headset buttons,
//! lock screen media widget, and Quick Settings / Volume Flyout media card.

use std::sync::{Arc, OnceLock};
use crossbeam_channel::{unbounded, Sender};
use tauri::{AppHandle, Emitter};
use windows::core::{self as windows_core, h, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{
    RoGetActivationFactory, RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
};

use crate::audio::{AudioPlayer, PlaybackState};

windows_core::imp::define_interface!(
    ISystemMediaTransportControlsInterop,
    ISystemMediaTransportControlsInterop_Vtbl,
    0xddb0472d_c911_4a1f_86d9_dc3d71a95f5a
);
windows_core::imp::interface_hierarchy!(
    ISystemMediaTransportControlsInterop,
    windows_core::IUnknown,
    windows_core::IInspectable
);
#[allow(non_snake_case)]
impl ISystemMediaTransportControlsInterop {
    pub unsafe fn GetForWindow<T>(&self, appwindow: HWND) -> windows_core::Result<T>
    where
        T: windows_core::Interface,
    {
        let mut result__ = core::ptr::null_mut();
        unsafe {
            (windows_core::Interface::vtable(self).GetForWindow)(
                windows_core::Interface::as_raw(self),
                appwindow,
                &T::IID,
                &mut result__,
            )
            .and_then(|| windows_core::Type::from_abi(result__))
        }
    }
}
#[allow(non_snake_case)]
#[repr(C)]
#[doc(hidden)]
pub struct ISystemMediaTransportControlsInterop_Vtbl {
    pub base__: windows_core::IInspectable_Vtbl,
    pub GetForWindow: unsafe extern "system" fn(
        *mut core::ffi::c_void,
        HWND,
        *const windows_core::GUID,
        *mut *mut core::ffi::c_void,
    ) -> windows_core::HRESULT,
}

#[derive(Clone, Debug)]
enum SmtcCommand {
    UpdateTrack {
        title: String,
        artist: String,
        album: String,
        filepath: String,
        duration_ms: u64,
        position_ms: u64,
        playing: bool,
    },
    SetPlayback {
        playing: bool,
        position_ms: Option<u64>,
    },
    SetStopped,
    SetPosition(u64),
    Shutdown,
}

static SMTC_TX: OnceLock<Sender<SmtcCommand>> = OnceLock::new();

pub fn init(hwnd_isize: isize, app: AppHandle, player: Arc<AudioPlayer>) {
    if SMTC_TX.get().is_some() || hwnd_isize == 0 {
        return;
    }

    // Create SMTC on the window thread (required by ISystemMediaTransportControlsInterop::GetForWindow).
    // If WinRT isn't initialized on the calling thread yet, initialize STA briefly for factory acquisition.
    let smtc = match create_smtc_for_hwnd(hwnd_isize) {
        Ok(ctrl) => ctrl,
        Err(first_err) => {
            let ro_init_hr = unsafe {
                RoInitialize(windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED)
            };
            let res = create_smtc_for_hwnd(hwnd_isize);
            if ro_init_hr.is_ok() {
                unsafe {
                    windows::Win32::System::WinRT::RoUninitialize();
                }
            }
            match res {
                Ok(ctrl) => ctrl,
                Err(e) => {
                    log::warn!(
                        "SMTC init failed for HWND {}: {} (initial: {})",
                        hwnd_isize,
                        e,
                        first_err
                    );
                    return;
                }
            }
        }
    };

    let _ = smtc.SetIsEnabled(true);
    let _ = smtc.SetIsPlayEnabled(true);
    let _ = smtc.SetIsPauseEnabled(true);
    let _ = smtc.SetIsNextEnabled(true);
    let _ = smtc.SetIsPreviousEnabled(true);
    let _ = smtc.SetIsStopEnabled(true);
    let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Stopped);

    let btn_player = Arc::clone(&player);
    let btn_app = app.clone();
    let btn_token = smtc.ButtonPressed(&TypedEventHandler::<
        SystemMediaTransportControls,
        SystemMediaTransportControlsButtonPressedEventArgs,
    >::new(move |sender, args| {
        if let Some(args_ref) = args.as_ref() {
            if let Ok(button) = args_ref.Button() {
                handle_smtc_button(button, sender.as_ref(), &btn_player, &btn_app);
            }
        }
        Ok(())
    }));

    let seek_player = Arc::clone(&player);
    let seek_app = app.clone();
    let seek_token = smtc.PlaybackPositionChangeRequested(&TypedEventHandler::<
        SystemMediaTransportControls,
        PlaybackPositionChangeRequestedEventArgs,
    >::new(move |_sender, args| {
        if let Some(args_ref) = args.as_ref() {
            if let Ok(ts) = args_ref.RequestedPlaybackPosition() {
                let ms = (ts.Duration.max(0) as u64) / 10_000;
                let _ = seek_player.seek(ms);
                let _ = seek_app.emit(
                    "smtc-control",
                    serde_json::json!({ "action": "seek", "positionMs": ms }),
                );
                set_position(ms);
            }
        }
        Ok(())
    }));

    let (tx, rx) = unbounded::<SmtcCommand>();
    if SMTC_TX.set(tx).is_err() {
        if let Ok(tok) = btn_token {
            let _ = smtc.RemoveButtonPressed(tok);
        }
        if let Ok(tok) = seek_token {
            let _ = smtc.RemovePlaybackPositionChangeRequested(tok);
        }
        return;
    }

    std::thread::Builder::new()
        .name("sonicflame-smtc-worker".into())
        .spawn(move || {
            let ro_init = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };

            let mut last_duration_ms: u64 = 0;
            let mut last_cover_path: String = String::new();
            let mut last_thumb: Option<RandomAccessStreamReference> = None;
            // Hold stream reference alive so SMTC can read asynchronously without truncation
            let mut _held_thumb_stream: Option<InMemoryRandomAccessStream> = None;

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    SmtcCommand::UpdateTrack {
                        title,
                        artist,
                        album,
                        filepath,
                        duration_ms,
                        position_ms,
                        playing,
                    } => {
                        last_duration_ms = duration_ms;

                        if filepath != last_cover_path {
                            last_cover_path = filepath.clone();
                            last_thumb = None;
                            _held_thumb_stream = None;

                            if let Ok(Some((bytes, _mime))) =
                                crate::commands::tags::read_raw_cover_bytes(&filepath)
                            {
                                if let Some((stream, thumb_ref)) = build_thumbnail_ref(&bytes) {
                                    _held_thumb_stream = Some(stream);
                                    last_thumb = Some(thumb_ref);
                                }
                            }
                        }

                        if let Ok(updater) = smtc.DisplayUpdater() {
                            let _ = updater.SetType(MediaPlaybackType::Music);
                            let _ = updater.SetAppMediaId(h!("SonicFlamePlayer"));
                            if let Ok(music) = updater.MusicProperties() {
                                let _ = music.SetTitle(&HSTRING::from(if title.is_empty() {
                                    "SonicFlame Player"
                                } else {
                                    title.as_str()
                                }));
                                let _ = music.SetArtist(&HSTRING::from(artist.as_str()));
                                let _ = music.SetAlbumTitle(&HSTRING::from(album.as_str()));
                            }
                            if let Some(ref thumb) = last_thumb {
                                let _ = updater.SetThumbnail(thumb);
                            } else {
                                let _ = updater.SetThumbnail(None);
                            }
                            let _ = updater.Update();
                        }

                        let _ = smtc.SetPlaybackStatus(if playing {
                            MediaPlaybackStatus::Playing
                        } else {
                            MediaPlaybackStatus::Paused
                        });

                        if duration_ms > 0 {
                            update_timeline(&smtc, duration_ms, position_ms);
                        }
                    }
                    SmtcCommand::SetPlayback {
                        playing,
                        position_ms,
                    } => {
                        let _ = smtc.SetPlaybackStatus(if playing {
                            MediaPlaybackStatus::Playing
                        } else {
                            MediaPlaybackStatus::Paused
                        });
                        if let Some(pos) = position_ms {
                            if last_duration_ms > 0 {
                                update_timeline(&smtc, last_duration_ms, pos);
                            }
                        }
                    }
                    SmtcCommand::SetStopped => {
                        let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Stopped);
                        if last_duration_ms > 0 {
                            update_timeline(&smtc, last_duration_ms, 0);
                        }
                    }
                    SmtcCommand::SetPosition(pos_ms) => {
                        if last_duration_ms > 0 {
                            update_timeline(&smtc, last_duration_ms, pos_ms);
                        }
                    }
                    SmtcCommand::Shutdown => {
                        let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);
                        let _ = smtc.SetIsEnabled(false);
                        break;
                    }
                }
            }

            if let Ok(tok) = btn_token {
                let _ = smtc.RemoveButtonPressed(tok);
            }
            if let Ok(tok) = seek_token {
                let _ = smtc.RemovePlaybackPositionChangeRequested(tok);
            }
            if ro_init.is_ok() {
                unsafe { RoUninitialize() };
            }
        })
        .ok();
}

fn create_smtc_for_hwnd(hwnd_isize: isize) -> windows::core::Result<SystemMediaTransportControls> {
    let interop: ISystemMediaTransportControlsInterop = unsafe {
        RoGetActivationFactory(h!("Windows.Media.SystemMediaTransportControls"))?
    };
    unsafe { interop.GetForWindow(HWND(hwnd_isize as _)) }
}

fn build_thumbnail_ref(
    bytes: &[u8],
) -> Option<(InMemoryRandomAccessStream, RandomAccessStreamReference)> {
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let output = stream.GetOutputStreamAt(0).ok()?;
    let writer = DataWriter::CreateDataWriter(&output).ok()?;
    writer.WriteBytes(bytes).ok()?;
    writer.StoreAsync().ok()?.join().ok()?;
    writer.FlushAsync().ok()?.join().ok()?;
    // Detach underlying stream before dropping DataWriter so the memory stream stays open
    let _ = writer.DetachStream();
    let thumb_ref = RandomAccessStreamReference::CreateFromStream(&stream).ok()?;
    Some((stream, thumb_ref))
}

fn update_timeline(smtc: &SystemMediaTransportControls, duration_ms: u64, position_ms: u64) {
    if let Ok(tl) = SystemMediaTransportControlsTimelineProperties::new() {
        let dur_ticks = (duration_ms as i64).saturating_mul(10_000);
        let pos_ticks = (position_ms.min(duration_ms) as i64).saturating_mul(10_000);
        let _ = tl.SetStartTime(TimeSpan { Duration: 0 });
        let _ = tl.SetMinSeekTime(TimeSpan { Duration: 0 });
        let _ = tl.SetMaxSeekTime(TimeSpan { Duration: dur_ticks });
        let _ = tl.SetEndTime(TimeSpan { Duration: dur_ticks });
        let _ = tl.SetPosition(TimeSpan { Duration: pos_ticks });
        let _ = smtc.UpdateTimelineProperties(&tl);
    }
}

fn handle_smtc_button(
    button: SystemMediaTransportControlsButton,
    sender: Option<&SystemMediaTransportControls>,
    player: &Arc<AudioPlayer>,
    app: &AppHandle,
) {
    if button == SystemMediaTransportControlsButton::Play {
        if crate::commands::window::is_main_window_locked() {
            return;
        }
        let status = player.get_status();
        if status.state == PlaybackState::Paused {
            let _ = player.resume();
            super::enable_sleep_blocking();
            if let Some(s) = sender {
                let _ = s.SetPlaybackStatus(MediaPlaybackStatus::Playing);
            }
            let _ = app.emit(
                "smtc-control",
                serde_json::json!({ "action": "sync_play" }),
            );
        } else {
            let _ = app.emit("smtc-control", serde_json::json!({ "action": "play" }));
        }
    } else if button == SystemMediaTransportControlsButton::Pause {
        let _ = player.pause();
        super::disable_sleep_blocking();
        if let Some(s) = sender {
            let _ = s.SetPlaybackStatus(MediaPlaybackStatus::Paused);
        }
        let _ = app.emit("smtc-control", serde_json::json!({ "action": "pause" }));
    } else if button == SystemMediaTransportControlsButton::Stop {
        let _ = player.stop();
        super::disable_sleep_blocking();
        if let Some(s) = sender {
            let _ = s.SetPlaybackStatus(MediaPlaybackStatus::Stopped);
        }
        let _ = app.emit("smtc-control", serde_json::json!({ "action": "pause" }));
    } else if button == SystemMediaTransportControlsButton::Next {
        if !crate::commands::window::is_main_window_locked() {
            let _ = app.emit("smtc-control", serde_json::json!({ "action": "next" }));
        }
    } else if button == SystemMediaTransportControlsButton::Previous {
        if !crate::commands::window::is_main_window_locked() {
            let _ = app.emit("smtc-control", serde_json::json!({ "action": "prev" }));
        }
    }
}

pub fn update_track(
    title: String,
    artist: String,
    album: String,
    filepath: String,
    duration_ms: u64,
    position_ms: u64,
    playing: bool,
) {
    if let Some(tx) = SMTC_TX.get() {
        let _ = tx.try_send(SmtcCommand::UpdateTrack {
            title,
            artist,
            album,
            filepath,
            duration_ms,
            position_ms,
            playing,
        });
    }
}

pub fn set_playing(playing: bool, position_ms: Option<u64>) {
    if let Some(tx) = SMTC_TX.get() {
        let _ = tx.try_send(SmtcCommand::SetPlayback {
            playing,
            position_ms,
        });
    }
}

pub fn set_stopped() {
    if let Some(tx) = SMTC_TX.get() {
        let _ = tx.try_send(SmtcCommand::SetStopped);
    }
}

pub fn set_position(position_ms: u64) {
    if let Some(tx) = SMTC_TX.get() {
        let _ = tx.try_send(SmtcCommand::SetPosition(position_ms));
    }
}

pub fn shutdown() {
    if let Some(tx) = SMTC_TX.get() {
        let _ = tx.try_send(SmtcCommand::Shutdown);
    }
}
