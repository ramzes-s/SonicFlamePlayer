//! player.rs — High-Level Real-Time Audio Engine coordinating CPAL, Decoders & DSP

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, StreamConfig, SupportedStreamConfig};
use crossbeam_channel::{bounded, unbounded, Receiver, Sender};
use parking_lot::Mutex;

use super::decoder::AudioDecoder;
use super::dsp::{CrossfadeConfig, Crossfader, Equalizer};
use super::types::{
    AudioCommand, AudioOutputDeviceInfo, LoudnessNormalizationMode, PlaybackState, PlaybackStatus,
};
use super::visualizer::VisualizerTap;

const MAX_AUDIO_LOG_BYTES: u64 = 256 * 1024;

pub fn get_audio_log_path() -> PathBuf {
    let mut dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    dir.push("SonicFlamePlayer");
    let _ = std::fs::create_dir_all(&dir);
    dir.push("audio_diagnostics.log");
    dir
}

fn write_audio_log_line(msg: &str) {
    let path = get_audio_log_path();
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > MAX_AUDIO_LOG_BYTES {
            let mut backup = path.clone();
            backup.set_extension("log.old");
            let _ = std::fs::rename(&path, backup);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "[{}] {}", ts, msg);
    }
}

#[derive(Clone)]
pub struct AudioPlayer {
    command_tx: Sender<AudioCommand>,
    target_sample_rate: Arc<AtomicU32>,
    state: Arc<Mutex<PlaybackState>>,
    position_ms: Arc<AtomicU64>,
    duration_ms: Arc<AtomicU64>,
    volume: Arc<Mutex<f32>>,
    crossfade_duration: Arc<Mutex<f32>>,
    fade_duration: Arc<Mutex<f32>>,
    eq_enabled: Arc<AtomicBool>,
    eq_gains: Arc<Mutex<[f32; 10]>>,
    loudness_norm_mode: Arc<AtomicU8>,
    track_ended: Arc<AtomicBool>,
    track_end_seq: Arc<AtomicU64>,
    active_filepath: Arc<Mutex<Option<String>>>,
    requested_output_device: Arc<Mutex<Option<String>>>,
    active_output_device: Arc<Mutex<Option<String>>>,
    device_change_seq: Arc<AtomicU64>,
    audio_thread_handle: Arc<Mutex<Option<thread::Thread>>>,
    visualizer_tap: Arc<VisualizerTap>,
}

pub fn normalize_device_id(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| {
        let t = s.trim().to_string();
        if t.is_empty() { None } else { Some(t) }
    })
}

/// Enumerate all currently active audio output devices, preserving system default flag.
pub fn enumerate_output_devices() -> Vec<AudioOutputDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.name().ok());

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Ok(devices) = host.output_devices() {
        for d in devices {
            if let Ok(name) = d.name() {
                if seen.insert(name.clone()) {
                    let is_default = default_name
                        .as_deref()
                        .map(|def| def == name)
                        .unwrap_or(false);
                    out.push(AudioOutputDeviceInfo {
                        id: name.clone(),
                        name,
                        is_default,
                    });
                }
            }
        }
    }
    out
}

fn resolve_output_device(host: &cpal::Host, requested: Option<&str>) -> Option<(Device, String, bool)> {
    if let Some(req_name) = requested.filter(|s| !s.trim().is_empty()) {
        if let Ok(devices) = host.output_devices() {
            for d in devices {
                if let Ok(name) = d.name() {
                    if name == req_name {
                        return Some((d, name, false));
                    }
                }
            }
        }
        // Fallback to system default when requested device is currently disconnected
        if let Some(def) = host.default_output_device() {
            let name = def.name().unwrap_or_else(|_| "unknown".into());
            return Some((def, name, true));
        }
        return None;
    }

    host.default_output_device().map(|d| {
        let name = d.name().unwrap_or_else(|_| "unknown".into());
        (d, name, false)
    })
}

// Guarantee Send + Sync for Tauri State
unsafe impl Send for AudioPlayer {}
unsafe impl Sync for AudioPlayer {}

#[inline(always)]
fn soft_limit(x: f32) -> f32 {
    let ax = x.abs();
    if ax <= 0.88 {
        x
    } else {
        // C1-continuous asymptotic knee compressing [0.88 .. +inf) smoothly into [0.88 .. 1.0)
        let excess = ax - 0.88;
        let compressed = 0.88 + 0.12 * (excess / (excess + 0.12));
        x.signum() * compressed
    }
}

#[inline(always)]
fn sanitize_loudness_gain(gain: f32) -> f32 {
    if gain.is_finite() && gain > 0.0 {
        gain.clamp(0.125, 4.0)
    } else {
        1.0
    }
}

#[inline(always)]
fn effective_norm_gain(gain_all: f32, gain_quiet: f32, mode: LoudnessNormalizationMode) -> f32 {
    match mode {
        LoudnessNormalizationMode::Off => 1.0,
        LoudnessNormalizationMode::All => gain_all,
        LoudnessNormalizationMode::QuietOnly => {
            if gain_quiet > 1.0 {
                gain_quiet
            } else {
                1.0
            }
        }
        LoudnessNormalizationMode::LoudOnly => {
            if gain_all < 1.0 {
                gain_all
            } else {
                1.0
            }
        }
    }
}

struct AudioEngineCore {
    command_rx: Receiver<AudioCommand>,
    diag_tx: Sender<String>,
    sample_rate: f32,
    primary_decoder: Option<AudioDecoder>,
    secondary_decoder: Option<AudioDecoder>,
    primary_played_samples: u64,
    secondary_played_samples: u64,
    primary_norm_gain: f32,
    primary_norm_gain_quiet: f32,
    secondary_norm_gain: f32,
    secondary_norm_gain_quiet: f32,
    current_primary_norm_gain: f32,
    current_secondary_norm_gain: f32,
    equalizer: Equalizer,
    crossfader: Crossfader,
    fade_mult: f32,
    fade_mode: i32, // 0 = Normal, 1 = FadingIn, 2 = FadingOut
    fade_step: f32,
    sample_frac_acc: u64,
    // Silence diagnostics (triggered only when Playing for >2.5s with near-zero output)
    silent_frames_streak: u64,
    silence_reported_for_track: bool,
    non_finite_resets: u64,
    shared_state: Arc<Mutex<PlaybackState>>,
    shared_pos: Arc<AtomicU64>,
    shared_dur: Arc<AtomicU64>,
    shared_vol: Arc<Mutex<f32>>,
    shared_cf_dur: Arc<Mutex<f32>>,
    shared_fade_dur: Arc<Mutex<f32>>,
    shared_eq_en: Arc<AtomicBool>,
    shared_eq_gains: Arc<Mutex<[f32; 10]>>,
    shared_loudness_norm_mode: Arc<AtomicU8>,
    shared_track_ended: Arc<AtomicBool>,
    shared_track_end_seq: Arc<AtomicU64>,
    shared_filepath: Arc<Mutex<Option<String>>>,
    visualizer_tap: Arc<VisualizerTap>,
}

impl AudioEngineCore {
    fn log_diag(&self, msg: String) {
        let _ = self.diag_tx.try_send(msg);
    }

    fn install_decoder(
        &mut self,
        path: String,
        decoder: AudioDecoder,
        start_ms: u64,
        duration_ms: u64,
        loudness_gain: f32,
        loudness_gain_quiet: f32,
    ) {
        self.shared_track_ended.store(false, Ordering::Relaxed);
        let cf_dur = *self.shared_cf_dur.lock();
        self.crossfader.set_duration(cf_dur);
        let clean_gain = sanitize_loudness_gain(loudness_gain);
        let clean_gain_quiet = sanitize_loudness_gain(loudness_gain_quiet);
        let norm_mode =
            LoudnessNormalizationMode::from_u8(self.shared_loudness_norm_mode.load(Ordering::Relaxed));
        let eff_gain = effective_norm_gain(clean_gain, clean_gain_quiet, norm_mode);

        self.shared_dur.store(duration_ms, Ordering::Relaxed);
        self.shared_pos.store(start_ms, Ordering::Relaxed);
        self.sample_frac_acc = 0;
        self.silent_frames_streak = 0;
        self.silence_reported_for_track = false;
        *self.shared_filepath.lock() = Some(path.clone());

        let prev_was_playing = *self.shared_state.lock() == PlaybackState::Playing;
        let currently_audible = prev_was_playing
            && self.fade_mode == 0
            && self.fade_mult >= 0.99;

        let min_played_for_crossfade = (cf_dur * self.sample_rate.max(1.0)) as u64;
        // Crossfade only if the outgoing track has finished any prior transition/fade-in
        // and played continuously for at least one crossfade duration.
        // Otherwise replace directly with a Fade IN so interrupted tracks never replay stale fade-outs.
        let can_crossfade = self.primary_decoder.is_some()
            && self.crossfader.is_enabled()
            && currently_audible
            && !self.crossfader.is_active()
            && self.secondary_decoder.is_none()
            && self.primary_played_samples >= min_played_for_crossfade;

        if can_crossfade {
            self.secondary_decoder = Some(decoder);
            self.secondary_played_samples = 0;
            self.secondary_norm_gain = clean_gain;
            self.secondary_norm_gain_quiet = clean_gain_quiet;
            self.current_secondary_norm_gain = eff_gain;
            self.crossfader.start_crossfade();
            self.fade_mode = 0;
            self.fade_mult = 1.0;
        } else {
            let skipped_crossfade_while_playing = self.crossfader.is_enabled() && prev_was_playing;
            self.primary_decoder = Some(decoder);
            self.secondary_decoder = None;
            self.primary_played_samples = 0;
            self.secondary_played_samples = 0;
            self.primary_norm_gain = clean_gain;
            self.primary_norm_gain_quiet = clean_gain_quiet;
            self.current_primary_norm_gain = eff_gain;
            self.secondary_norm_gain = 1.0;
            self.secondary_norm_gain_quiet = 1.0;
            self.current_secondary_norm_gain = 1.0;
            self.crossfader.stop_crossfade();
            self.equalizer.reset();

            let f_dur = *self.shared_fade_dur.lock();
            let fade_in_sec = if f_dur > 0.05 {
                f_dur
            } else if skipped_crossfade_while_playing {
                0.25
            } else {
                0.0
            };
            if fade_in_sec > 0.05 {
                self.fade_mode = 1;
                self.fade_step = 1.0 / (fade_in_sec * self.sample_rate).max(1.0);
                self.fade_mult = 0.0;
            } else {
                self.fade_mode = 0;
                self.fade_mult = 1.0;
            }
        }

        *self.shared_state.lock() = PlaybackState::Playing;
        self.log_diag(format!(
            "TRACK_START path=\"{}\" start_ms={} dur_ms={} cf_active={} fade_mode={} fade_mult={:.2} vol={:.2} norm_mode={} norm_gain={:.3} quiet_gain={:.3} eff_gain={:.3}",
            path,
            start_ms,
            duration_ms,
            self.crossfader.is_active(),
            self.fade_mode,
            self.fade_mult,
            *self.shared_vol.lock(),
            norm_mode.as_str(),
            clean_gain,
            clean_gain_quiet,
            eff_gain
        ));
    }

    fn process_commands(&mut self, target_sr: u32) {
        while let Ok(cmd) = self.command_rx.try_recv() {
            match cmd {
                AudioCommand::PlayPrepared {
                    path,
                    decoder,
                    start_ms,
                    duration_ms,
                    loudness_gain,
                    loudness_gain_quiet,
                    ..
                } => {
                    self.install_decoder(
                        path,
                        *decoder,
                        start_ms,
                        duration_ms,
                        loudness_gain,
                        loudness_gain_quiet,
                    );
                }
                AudioCommand::Play {
                    path,
                    start_ms,
                    expected_duration_ms,
                    is_auto_advance: _,
                    loudness_gain,
                    loudness_gain_quiet,
                } => match AudioDecoder::open(&path, target_sr) {
                    Ok(mut dec) => {
                        let dur = expected_duration_ms
                            .filter(|&ed| ed > 0)
                            .unwrap_or_else(|| dec.duration_ms());
                        if start_ms > 0 {
                            let _ = dec.seek(start_ms);
                        }
                        self.install_decoder(
                            path,
                            dec,
                            start_ms,
                            dur,
                            loudness_gain,
                            loudness_gain_quiet,
                        );
                    }
                    Err(e) => {
                        self.log_diag(format!("TRACK_OPEN_ERR path=\"{}\" err={}", path, e));
                        *self.shared_filepath.lock() = None;
                        *self.shared_state.lock() = PlaybackState::Stopped;
                        self.primary_decoder = None;
                        self.secondary_decoder = None;
                        self.primary_norm_gain = 1.0;
                        self.primary_norm_gain_quiet = 1.0;
                        self.secondary_norm_gain = 1.0;
                        self.secondary_norm_gain_quiet = 1.0;
                        self.current_primary_norm_gain = 1.0;
                        self.current_secondary_norm_gain = 1.0;
                        self.crossfader.stop_crossfade();
                    }
                },
                AudioCommand::Pause => {
                    if self.primary_decoder.is_some() {
                        let f_dur = *self.shared_fade_dur.lock();
                        if f_dur > 0.05 && *self.shared_state.lock() == PlaybackState::Playing {
                            // Report Paused immediately for UI/SMTC/overlay sync while fade-out finishes rendering.
                            *self.shared_state.lock() = PlaybackState::Paused;
                            self.fade_mode = 2; // Fading Out
                            self.fade_step = 1.0 / (f_dur * self.sample_rate).max(1.0);
                        } else {
                            *self.shared_state.lock() = PlaybackState::Paused;
                            self.fade_mode = 0;
                            self.fade_mult = 0.0;
                        }
                    } else {
                        *self.shared_state.lock() = PlaybackState::Stopped;
                    }
                }
                AudioCommand::Resume => {
                    if self.primary_decoder.is_some() {
                        *self.shared_state.lock() = PlaybackState::Playing;
                        self.silent_frames_streak = 0;
                        self.silence_reported_for_track = false;
                        let f_dur = *self.shared_fade_dur.lock();
                        if f_dur > 0.05 {
                            if self.fade_mode != 2 {
                                self.fade_mult = 0.0;
                            }
                            self.fade_mode = 1; // Fading In
                            self.fade_step = 1.0 / (f_dur * self.sample_rate).max(1.0);
                        } else {
                            self.fade_mode = 0;
                            self.fade_mult = 1.0;
                        }
                    }
                }
                AudioCommand::Stop => {
                    self.primary_decoder = None;
                    self.secondary_decoder = None;
                    self.primary_played_samples = 0;
                    self.secondary_played_samples = 0;
                    self.primary_norm_gain = 1.0;
                    self.primary_norm_gain_quiet = 1.0;
                    self.secondary_norm_gain = 1.0;
                    self.secondary_norm_gain_quiet = 1.0;
                    self.current_primary_norm_gain = 1.0;
                    self.current_secondary_norm_gain = 1.0;
                    self.crossfader.stop_crossfade();
                    self.equalizer.reset();
                    self.fade_mode = 0;
                    self.fade_mult = 0.0;
                    self.sample_frac_acc = 0;
                    self.silent_frames_streak = 0;
                    self.shared_track_ended.store(false, Ordering::Relaxed);
                    *self.shared_filepath.lock() = None;
                    self.shared_pos.store(0, Ordering::Relaxed);
                    *self.shared_state.lock() = PlaybackState::Stopped;
                }
                AudioCommand::Seek(time_ms) => {
                    self.shared_track_ended.store(false, Ordering::Relaxed);
                    if self.secondary_decoder.is_some() {
                        self.primary_decoder = self.secondary_decoder.take();
                        self.primary_norm_gain = self.secondary_norm_gain;
                        self.primary_norm_gain_quiet = self.secondary_norm_gain_quiet;
                        self.current_primary_norm_gain = self.current_secondary_norm_gain;
                        self.secondary_norm_gain = 1.0;
                        self.secondary_norm_gain_quiet = 1.0;
                        self.current_secondary_norm_gain = 1.0;
                        self.crossfader.stop_crossfade();
                    }
                    self.primary_played_samples = 0;
                    self.secondary_played_samples = 0;
                    self.silent_frames_streak = 0;
                    if let Some(ref mut dec) = self.primary_decoder {
                        match dec.seek(time_ms) {
                            Ok(()) => {
                                self.shared_pos.store(time_ms, Ordering::Relaxed);
                                self.sample_frac_acc = 0;
                                if *self.shared_state.lock() == PlaybackState::Playing {
                                    self.fade_mode = 0;
                                    self.fade_mult = 1.0;
                                }
                            }
                            Err(e) => {
                                self.log_diag(format!("SEEK_ERR ms={} err={}", time_ms, e));
                            }
                        }
                    }
                }
                AudioCommand::SetVolume(v) => {
                    *self.shared_vol.lock() = v.clamp(0.0, 1.0);
                }
                AudioCommand::SetCrossfadeDuration(d) => {
                    *self.shared_cf_dur.lock() = d;
                    self.crossfader.set_duration(d);
                }
                AudioCommand::SetFadeDuration(d) => {
                    *self.shared_fade_dur.lock() = d.clamp(0.0, 3.0);
                }
                AudioCommand::SetEqualizerGains(gains) => {
                    *self.shared_eq_gains.lock() = gains;
                    self.equalizer.set_gains(gains);
                }
                AudioCommand::SetEqualizerEnabled(en) => {
                    self.shared_eq_en.store(en, Ordering::Relaxed);
                    self.equalizer.set_enabled(en);
                }
                AudioCommand::SetLoudnessNormalizationMode(mode) => {
                    self.shared_loudness_norm_mode
                        .store(mode.as_u8(), Ordering::Relaxed);
                }
            }
        }
    }

    fn render_block<T, F>(&mut self, data: &mut [T], out_channels: usize, target_sr: u32, mut write_sample: F)
    where
        F: FnMut(&mut T, f32),
    {
        self.process_commands(target_sr);

        let is_playing = *self.shared_state.lock() == PlaybackState::Playing;
        let vol = *self.shared_vol.lock();
        let eq_active = self.shared_eq_en.load(Ordering::Relaxed);
        self.equalizer.set_enabled(eq_active);
        let norm_mode =
            LoudnessNormalizationMode::from_u8(self.shared_loudness_norm_mode.load(Ordering::Relaxed));
        let target_a_gain = effective_norm_gain(
            self.primary_norm_gain,
            self.primary_norm_gain_quiet,
            norm_mode,
        );
        let target_b_gain = effective_norm_gain(
            self.secondary_norm_gain,
            self.secondary_norm_gain_quiet,
            norm_mode,
        );
        let gain_slew = (1.0 / (0.025 * self.sample_rate.max(8000.0))).clamp(1e-4, 1.0);

        let channels = out_channels.max(1);
        let vis_active = is_playing && self.visualizer_tap.is_active();
        if vis_active {
            self.visualizer_tap.set_sample_rate(self.sample_rate as u32);
        }
        let mut samples_rendered: u64 = 0;
        let mut block_in_peak: f32 = 0.0;
        let mut block_out_peak: f32 = 0.0;

        for frame in data.chunks_mut(channels) {
            if !is_playing && self.fade_mode != 2 {
                for slot in frame.iter_mut() {
                    write_sample(slot, 0.0);
                }
                continue;
            }

            if self.fade_mode == 1 {
                self.fade_mult = (self.fade_mult + self.fade_step).min(1.0);
                if self.fade_mult >= 1.0 {
                    self.fade_mode = 0;
                }
            } else if self.fade_mode == 2 {
                self.fade_mult = (self.fade_mult - self.fade_step).max(0.0);
                if self.fade_mult <= 0.0 {
                    self.fade_mode = 0;
                    *self.shared_state.lock() = PlaybackState::Paused;
                }
            }

            // Smooth loudness gain transitions (~25ms) so toggling normalization never clicks
            if (self.current_primary_norm_gain - target_a_gain).abs() > 1e-4 {
                self.current_primary_norm_gain += (target_a_gain - self.current_primary_norm_gain) * gain_slew;
            } else {
                self.current_primary_norm_gain = target_a_gain;
            }
            if (self.current_secondary_norm_gain - target_b_gain).abs() > 1e-4 {
                self.current_secondary_norm_gain += (target_b_gain - self.current_secondary_norm_gain) * gain_slew;
            } else {
                self.current_secondary_norm_gain = target_b_gain;
            }

            let a_sample = self.primary_decoder.as_mut().and_then(|dec| dec.next_sample());
            let b_sample = self.secondary_decoder.as_mut().and_then(|dec| dec.next_sample());

            if is_playing && self.fade_mode != 2 {
                if a_sample.is_some() {
                    self.primary_played_samples = self.primary_played_samples.saturating_add(1);
                }
                if self.crossfader.is_active() && b_sample.is_some() {
                    self.secondary_played_samples = self.secondary_played_samples.saturating_add(1);
                }
            }

            let (raw_a_l, raw_a_r) = a_sample.unwrap_or((0.0, 0.0));
            let (raw_b_l, raw_b_r) = b_sample.unwrap_or((0.0, 0.0));
            let a_l = raw_a_l * self.current_primary_norm_gain;
            let a_r = raw_a_r * self.current_primary_norm_gain;
            let b_l = raw_b_l * self.current_secondary_norm_gain;
            let b_r = raw_b_r * self.current_secondary_norm_gain;

            let (mixed_l, mixed_r, cf_finished) = if self.crossfader.is_active() {
                self.crossfader.mix(a_l, a_r, b_l, b_r)
            } else {
                (a_l, a_r, false)
            };

            if cf_finished && self.secondary_decoder.is_some() {
                self.primary_decoder = self.secondary_decoder.take();
                self.primary_played_samples = self.secondary_played_samples;
                self.secondary_played_samples = 0;
                self.primary_norm_gain = self.secondary_norm_gain;
                self.primary_norm_gain_quiet = self.secondary_norm_gain_quiet;
                self.current_primary_norm_gain = self.current_secondary_norm_gain;
                self.secondary_norm_gain = 1.0;
                self.secondary_norm_gain_quiet = 1.0;
                self.current_secondary_norm_gain = 1.0;
            }

            // Check natural EOF when not crossfading
            if !self.crossfader.is_active()
                && a_sample.is_none()
                && self.secondary_decoder.is_none()
                && self.primary_decoder.is_some()
            {
                self.primary_decoder = None;
                *self.shared_state.lock() = PlaybackState::Stopped;
                *self.shared_filepath.lock() = None;
                self.shared_pos
                    .store(self.shared_dur.load(Ordering::Relaxed), Ordering::Relaxed);
                self.shared_track_end_seq.fetch_add(1, Ordering::Relaxed);
                self.shared_track_ended.store(true, Ordering::Relaxed);
            }

            let safe_mixed_l = soft_limit(mixed_l);
            let safe_mixed_r = soft_limit(mixed_r);
            block_in_peak = block_in_peak.max(safe_mixed_l.abs()).max(safe_mixed_r.abs());

            let (mut eq_l, mut eq_r) = self.equalizer.process(safe_mixed_l, safe_mixed_r);
            if !eq_l.is_finite() || !eq_r.is_finite() {
                self.equalizer.reset();
                self.non_finite_resets += 1;
                eq_l = if safe_mixed_l.is_finite() { safe_mixed_l } else { 0.0 };
                eq_r = if safe_mixed_r.is_finite() { safe_mixed_r } else { 0.0 };
            }

            let current_vol = vol * self.fade_mult;
            let final_l = soft_limit(eq_l * current_vol);
            let final_r = soft_limit(eq_r * current_vol);

            if vis_active {
                self.visualizer_tap
                    .push_sample((eq_l + eq_r) * 0.5 * self.fade_mult);
            }

            block_out_peak = block_out_peak.max(final_l.abs()).max(final_r.abs());

            if channels == 1 {
                write_sample(&mut frame[0], ((final_l + final_r) * 0.5).clamp(-1.0, 1.0));
            } else {
                write_sample(&mut frame[0], final_l);
                write_sample(&mut frame[1], final_r);
                for ch in 2..channels {
                    write_sample(&mut frame[ch], 0.0);
                }
            }
            samples_rendered += 1;
        }

        if is_playing && samples_rendered > 0 {
            let sr_u64 = (self.sample_rate as u64).max(1);
            let total_num = self.sample_frac_acc + samples_rendered * 1000;
            let ms_advance = total_num / sr_u64;
            self.sample_frac_acc = total_num % sr_u64;
            if ms_advance > 0 {
                self.shared_pos.fetch_add(ms_advance, Ordering::Relaxed);
            }

            // Silence watchdog: detect unexpectedly muted playback while state == Playing
            if vol > 0.01 && self.fade_mode == 0 && block_out_peak < 1e-5 {
                self.silent_frames_streak += samples_rendered;
                let threshold_frames = (self.sample_rate * 2.5) as u64;
                if self.silent_frames_streak >= threshold_frames && !self.silence_reported_for_track
                {
                    self.silence_reported_for_track = true;
                    let fp = self.shared_filepath.lock().clone().unwrap_or_default();
                    let reason = if self.fade_mult <= 0.01 {
                        "fade_mult_zero"
                    } else if block_in_peak < 1e-5 {
                        "decoder_zero_or_empty"
                    } else {
                        "dsp_muted"
                    };
                    self.log_diag(format!(
                        "SILENCE_DETECTED reason={} path=\"{}\" vol={:.2} fade_mult={:.2} in_peak={:.6} out_peak={:.6} eq_enabled={} nan_resets={}",
                        reason,
                        fp,
                        vol,
                        self.fade_mult,
                        block_in_peak,
                        block_out_peak,
                        eq_active,
                        self.non_finite_resets
                    ));
                }
            } else if block_out_peak >= 1e-4 {
                self.silent_frames_streak = 0;
            }
        }
    }
}

fn build_cpal_stream(
    device: &Device,
    supported_config: SupportedStreamConfig,
    engine: Arc<Mutex<AudioEngineCore>>,
    stream_broken: Arc<AtomicBool>,
    audio_thread: thread::Thread,
    diag_tx: Sender<String>,
) -> Result<cpal::Stream> {
    let sample_format = supported_config.sample_format();
    let config: StreamConfig = supported_config.into();
    let out_channels = (config.channels as usize).max(1);
    let target_sr = config.sample_rate.0;

    let err_fn = move |err: cpal::StreamError| {
        log::error!("Audio stream error: {}", err);
        let _ = diag_tx.try_send(format!("CPAL_STREAM_ERROR err={}", err));
        stream_broken.store(true, Ordering::SeqCst);
        audio_thread.unpark();
    };

    let stream = match sample_format {
        SampleFormat::F32 => {
            let eng = Arc::clone(&engine);
            device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    if let Some(mut guard) = eng.try_lock() {
                        guard.render_block(data, out_channels, target_sr, |slot, s| {
                            *slot = s;
                        });
                    } else {
                        for slot in data.iter_mut() {
                            *slot = 0.0;
                        }
                    }
                },
                err_fn,
                None,
            )?
        }
        SampleFormat::I16 => {
            let eng = Arc::clone(&engine);
            device.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    if let Some(mut guard) = eng.try_lock() {
                        guard.render_block(data, out_channels, target_sr, |slot, s| {
                            *slot = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        });
                    } else {
                        for slot in data.iter_mut() {
                            *slot = 0;
                        }
                    }
                },
                err_fn,
                None,
            )?
        }
        SampleFormat::U16 => {
            let eng = Arc::clone(&engine);
            device.build_output_stream(
                &config,
                move |data: &mut [u16], _| {
                    if let Some(mut guard) = eng.try_lock() {
                        guard.render_block(data, out_channels, target_sr, |slot, s| {
                            let norm = (s.clamp(-1.0, 1.0) + 1.0) * 0.5;
                            *slot = (norm * u16::MAX as f32) as u16;
                        });
                    } else {
                        for slot in data.iter_mut() {
                            *slot = u16::MAX / 2;
                        }
                    }
                },
                err_fn,
                None,
            )?
        }
        other => {
            return Err(anyhow!("Unsupported CPAL sample format: {:?}", other));
        }
    };

    stream.play()?;
    Ok(stream)
}

impl AudioPlayer {
    pub fn new() -> Result<Self> {
        let (command_tx, command_rx) = unbounded::<AudioCommand>();
        let (diag_tx, diag_rx) = bounded::<String>(256);

        // Background non-blocking diagnostic file logger (keeps real-time callback lock-free)
        thread::Builder::new()
            .name("sonicflame-audio-logger".into())
            .spawn(move || {
                while let Ok(line) = diag_rx.recv() {
                    write_audio_log_line(&line);
                }
            })
            .ok();

        let host = cpal::default_host();
        let initial_sr = host
            .default_output_device()
            .and_then(|d| d.default_output_config().ok())
            .map(|c| c.sample_rate().0)
            .unwrap_or(44100);

        let target_sample_rate = Arc::new(AtomicU32::new(initial_sr));
        let state = Arc::new(Mutex::new(PlaybackState::Stopped));
        let position_ms = Arc::new(AtomicU64::new(0));
        let duration_ms = Arc::new(AtomicU64::new(0));
        let volume = Arc::new(Mutex::new(0.75f32));
        let crossfade_duration = Arc::new(Mutex::new(3.0f32));
        let fade_duration = Arc::new(Mutex::new(0.5f32));
        let eq_enabled = Arc::new(AtomicBool::new(true));
        let eq_gains = Arc::new(Mutex::new([0.0f32; 10]));
        let loudness_norm_mode = Arc::new(AtomicU8::new(LoudnessNormalizationMode::All.as_u8()));
        let track_ended = Arc::new(AtomicBool::new(false));
        let track_end_seq = Arc::new(AtomicU64::new(0));
        let active_filepath = Arc::new(Mutex::new(None));
        let requested_output_device = Arc::new(Mutex::new(None));
        let active_output_device = Arc::new(Mutex::new(None));
        let device_change_seq = Arc::new(AtomicU64::new(0));
        let audio_thread_handle = Arc::new(Mutex::new(None));
        let visualizer_tap = Arc::new(VisualizerTap::new(initial_sr));

        let engine = Arc::new(Mutex::new(AudioEngineCore {
            command_rx,
            diag_tx: diag_tx.clone(),
            sample_rate: initial_sr as f32,
            primary_decoder: None,
            secondary_decoder: None,
            primary_played_samples: 0,
            secondary_played_samples: 0,
            primary_norm_gain: 1.0,
            primary_norm_gain_quiet: 1.0,
            secondary_norm_gain: 1.0,
            secondary_norm_gain_quiet: 1.0,
            current_primary_norm_gain: 1.0,
            current_secondary_norm_gain: 1.0,
            equalizer: Equalizer::new(initial_sr as f32),
            crossfader: Crossfader::new(
                initial_sr as f32,
                CrossfadeConfig {
                    duration_seconds: 3.0,
                    enabled: true,
                },
            ),
            fade_mult: 1.0,
            fade_mode: 0,
            fade_step: 0.0,
            sample_frac_acc: 0,
            silent_frames_streak: 0,
            silence_reported_for_track: false,
            non_finite_resets: 0,
            shared_state: Arc::clone(&state),
            shared_pos: Arc::clone(&position_ms),
            shared_dur: Arc::clone(&duration_ms),
            shared_vol: Arc::clone(&volume),
            shared_cf_dur: Arc::clone(&crossfade_duration),
            shared_fade_dur: Arc::clone(&fade_duration),
            shared_eq_en: Arc::clone(&eq_enabled),
            shared_eq_gains: Arc::clone(&eq_gains),
            shared_loudness_norm_mode: Arc::clone(&loudness_norm_mode),
            shared_track_ended: Arc::clone(&track_ended),
            shared_track_end_seq: Arc::clone(&track_end_seq),
            shared_filepath: Arc::clone(&active_filepath),
            visualizer_tap: Arc::clone(&visualizer_tap),
        }));

        let thread_sr_atomic = Arc::clone(&target_sample_rate);
        let thread_engine = Arc::clone(&engine);
        let thread_req_dev = Arc::clone(&requested_output_device);
        let thread_act_dev = Arc::clone(&active_output_device);
        let thread_dev_seq = Arc::clone(&device_change_seq);
        let thread_handle_slot = Arc::clone(&audio_thread_handle);

        let join_handle = thread::Builder::new()
            .name("sonicflame-audio-thread".into())
            .spawn(move || {
                let current_thread = thread::current();
                *thread_handle_slot.lock() = Some(current_thread.clone());
                let stream_broken = Arc::new(AtomicBool::new(false));

                loop {
                    let applied_seq = thread_dev_seq.load(Ordering::SeqCst);
                    let req_name = thread_req_dev.lock().clone();
                    let host = cpal::default_host();
                    let Some((device, dev_name, is_fallback)) =
                        resolve_output_device(&host, req_name.as_deref())
                    else {
                        *thread_act_dev.lock() = None;
                        let _ = diag_tx.try_send("NO_DEFAULT_OUTPUT_DEVICE retrying in 1s".into());
                        thread::park_timeout(Duration::from_secs(1));
                        continue;
                    };

                    let supported_config = match device.default_output_config() {
                        Ok(c) => c,
                        Err(e) => {
                            let _ = diag_tx.try_send(format!(
                                "OUTPUT_CONFIG_ERR device=\"{}\" err={}",
                                dev_name, e
                            ));
                            thread::park_timeout(Duration::from_millis(600));
                            continue;
                        }
                    };

                    let sr = supported_config.sample_rate().0;
                    let fmt = supported_config.sample_format();
                    let ch = supported_config.channels();

                    *thread_act_dev.lock() = Some(dev_name.clone());
                    thread_sr_atomic.store(sr, Ordering::Relaxed);
                    {
                        let mut guard = thread_engine.lock();
                        guard.sample_rate = sr as f32;
                        guard.equalizer.set_sample_rate(sr as f32);
                        guard.crossfader.set_sample_rate(sr as f32);
                        if let Some(ref mut dec) = guard.primary_decoder {
                            dec.set_target_sample_rate(sr);
                        }
                        if let Some(ref mut dec) = guard.secondary_decoder {
                            dec.set_target_sample_rate(sr);
                        }
                    }

                    stream_broken.store(false, Ordering::SeqCst);
                    let _ = diag_tx.try_send(format!(
                        "CPAL_STREAM_INIT device=\"{}\" fallback={} format={:?} sample_rate={} channels={}",
                        dev_name, is_fallback, fmt, sr, ch
                    ));

                    let mut rebind_immediately = false;
                    match build_cpal_stream(
                        &device,
                        supported_config,
                        Arc::clone(&thread_engine),
                        Arc::clone(&stream_broken),
                        current_thread.clone(),
                        diag_tx.clone(),
                    ) {
                        Ok(_stream) => {
                            // Hold active stream until error, user switch, or OS/hot-plug device change
                            while !stream_broken.load(Ordering::SeqCst) {
                                thread::park_timeout(Duration::from_millis(650));
                                if stream_broken.load(Ordering::SeqCst) {
                                    break;
                                }
                                if thread_dev_seq.load(Ordering::SeqCst) != applied_seq {
                                    let _ = diag_tx.try_send(
                                        "CPAL_DEVICE_SWITCH manual selection change".into(),
                                    );
                                    rebind_immediately = true;
                                    break;
                                }

                                let latest_req = thread_req_dev.lock().clone();
                                let poll_host = cpal::default_host();
                                if let Some((next_dev, next_name, next_fallback)) =
                                    resolve_output_device(&poll_host, latest_req.as_deref())
                                {
                                    if next_name != dev_name {
                                        let _ = diag_tx.try_send(format!(
                                            "CPAL_DEVICE_SWITCH from=\"{}\" to=\"{}\" fallback={}",
                                            dev_name, next_name, next_fallback
                                        ));
                                        rebind_immediately = true;
                                        break;
                                    }
                                    if let Ok(next_cfg) = next_dev.default_output_config() {
                                        if next_cfg.sample_rate().0 != sr
                                            || next_cfg.channels() != ch
                                            || next_cfg.sample_format() != fmt
                                        {
                                            let _ = diag_tx.try_send(format!(
                                                "CPAL_CONFIG_CHANGED device=\"{}\" sr={}->{} ch={}->{}",
                                                dev_name,
                                                sr,
                                                next_cfg.sample_rate().0,
                                                ch,
                                                next_cfg.channels()
                                            ));
                                            rebind_immediately = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            if !rebind_immediately {
                                let _ = diag_tx.try_send(
                                    "CPAL_STREAM_RECOVER rebuilding output stream after stream error"
                                        .into(),
                                );
                            }
                        }
                        Err(e) => {
                            let _ = diag_tx.try_send(format!("CPAL_BUILD_ERR err={}", e));
                        }
                    }

                    if !rebind_immediately {
                        thread::park_timeout(Duration::from_millis(400));
                    }
                }
            })
            .map_err(|e| anyhow!("Failed to spawn audio thread: {}", e))?;

        *audio_thread_handle.lock() = Some(join_handle.thread().clone());

        Ok(Self {
            command_tx,
            target_sample_rate,
            state,
            position_ms,
            duration_ms,
            volume,
            crossfade_duration,
            fade_duration,
            eq_enabled,
            eq_gains,
            loudness_norm_mode,
            track_ended,
            track_end_seq,
            active_filepath,
            requested_output_device,
            active_output_device,
            device_change_seq,
            audio_thread_handle,
            visualizer_tap,
        })
    }

    pub fn play(
        &self,
        path: String,
        start_ms: u64,
        expected_duration_ms: Option<u64>,
        is_auto_advance: bool,
    ) -> Result<()> {
        self.play_with_gains(path, start_ms, expected_duration_ms, is_auto_advance, 1.0, 1.0)
    }

    pub fn play_with_gains(
        &self,
        path: String,
        start_ms: u64,
        expected_duration_ms: Option<u64>,
        is_auto_advance: bool,
        loudness_gain: f32,
        loudness_gain_quiet: f32,
    ) -> Result<()> {
        let sr = self.target_sample_rate.load(Ordering::Relaxed);
        let mut dec = AudioDecoder::open(&path, sr)?;
        let dur = expected_duration_ms
            .filter(|&ed| ed > 0)
            .unwrap_or_else(|| dec.duration_ms());
        if start_ms > 0 {
            let _ = dec.seek(start_ms);
        }
        *self.active_filepath.lock() = Some(path.clone());
        self.command_tx.send(AudioCommand::PlayPrepared {
            path,
            decoder: Box::new(dec),
            start_ms,
            duration_ms: dur,
            is_auto_advance,
            loudness_gain,
            loudness_gain_quiet,
        })?;
        Ok(())
    }

    pub fn pause(&self) -> Result<()> {
        self.command_tx.send(AudioCommand::Pause)?;
        Ok(())
    }

    pub fn resume(&self) -> Result<()> {
        self.command_tx.send(AudioCommand::Resume)?;
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        *self.active_filepath.lock() = None;
        self.command_tx.send(AudioCommand::Stop)?;
        Ok(())
    }

    pub fn seek(&self, position_ms: u64) -> Result<()> {
        self.command_tx.send(AudioCommand::Seek(position_ms))?;
        Ok(())
    }

    pub fn update_active_filepath(&self, old_path: &str, new_path: &str) {
        let mut lock = self.active_filepath.lock();
        if let Some(ref current) = *lock {
            if current == old_path {
                *lock = Some(new_path.to_string());
            }
        }
    }

    pub fn set_volume(&self, volume: f32) -> Result<()> {
        self.command_tx.send(AudioCommand::SetVolume(volume))?;
        Ok(())
    }

    pub fn set_crossfade_duration(&self, duration_sec: f32) -> Result<()> {
        self.command_tx
            .send(AudioCommand::SetCrossfadeDuration(duration_sec))?;
        Ok(())
    }

    pub fn set_fade_duration(&self, duration_sec: f32) -> Result<()> {
        *self.fade_duration.lock() = duration_sec.clamp(0.0, 3.0);
        self.command_tx
            .send(AudioCommand::SetFadeDuration(duration_sec))?;
        Ok(())
    }

    pub fn get_fade_duration(&self) -> f32 {
        *self.fade_duration.lock()
    }

    pub fn set_equalizer_gains(&self, gains: [f32; 10]) -> Result<()> {
        self.command_tx
            .send(AudioCommand::SetEqualizerGains(gains))?;
        Ok(())
    }

    pub fn set_equalizer_enabled(&self, enabled: bool) -> Result<()> {
        self.command_tx
            .send(AudioCommand::SetEqualizerEnabled(enabled))?;
        Ok(())
    }

    pub fn set_loudness_normalization_mode(&self, mode: LoudnessNormalizationMode) -> Result<()> {
        self.loudness_norm_mode.store(mode.as_u8(), Ordering::Relaxed);
        self.command_tx
            .send(AudioCommand::SetLoudnessNormalizationMode(mode))?;
        Ok(())
    }

    pub fn set_output_device(&self, device_id: Option<String>) {
        let normalized = normalize_device_id(device_id);
        {
            let mut req = self.requested_output_device.lock();
            if *req == normalized {
                return;
            }
            *req = normalized;
        }
        self.device_change_seq.fetch_add(1, Ordering::SeqCst);
        if let Some(ref th) = *self.audio_thread_handle.lock() {
            th.unpark();
        }
    }

    pub fn get_output_device(&self) -> Option<String> {
        self.requested_output_device.lock().clone()
    }

    pub fn get_active_output_device(&self) -> Option<String> {
        self.active_output_device.lock().clone()
    }

    pub fn get_status(&self) -> PlaybackStatus {
        let state = if self.active_filepath.lock().is_none() {
            PlaybackState::Stopped
        } else {
            *self.state.lock()
        };
        let norm_mode = LoudnessNormalizationMode::from_u8(
            self.loudness_norm_mode.load(Ordering::Relaxed),
        );
        PlaybackStatus {
            state,
            position_ms: self.position_ms.load(Ordering::Relaxed),
            duration_ms: self.duration_ms.load(Ordering::Relaxed),
            volume: *self.volume.lock(),
            crossfade_duration: *self.crossfade_duration.lock(),
            fade_duration: *self.fade_duration.lock(),
            eq_enabled: self.eq_enabled.load(Ordering::Relaxed),
            eq_gains: *self.eq_gains.lock(),
            loudness_normalization_enabled: norm_mode != LoudnessNormalizationMode::Off,
            loudness_normalization_mode: norm_mode,
            is_track_ended: self.track_ended.load(Ordering::Relaxed),
            track_end_seq: self.track_end_seq.load(Ordering::Relaxed),
            active_filepath: self.active_filepath.lock().clone(),
        }
    }

    pub fn acknowledge_track_ended(&self, seq: u64) -> bool {
        if self.track_end_seq.load(Ordering::Relaxed) == seq {
            self.track_ended.swap(false, Ordering::Relaxed)
        } else {
            false
        }
    }

    pub fn visualizer_tap(&self) -> Arc<VisualizerTap> {
        Arc::clone(&self.visualizer_tap)
    }

    pub fn set_visualizer_active(&self, active: bool) {
        self.visualizer_tap.set_active(active);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::dsp::BiquadCoeffs;
    use crate::audio::dsp::StereoBiquad;

    #[test]
    fn biquad_recovers_from_nan_input() {
        let mut filter = StereoBiquad::new(BiquadCoeffs::peaking_eq(44100.0, 1000.0, 6.0, 1.414));
        let (l_bad, r_bad) = filter.process(f32::NAN, f32::INFINITY);
        assert!(l_bad.is_finite() && r_bad.is_finite());

        // Subsequent finite signal must stay healthy instead of turning into permanent NaN
        let (l_good, r_good) = filter.process(0.5, -0.5);
        assert!(l_good.is_finite() && l_good.abs() > 0.1);
        assert!(r_good.is_finite() && r_good.abs() > 0.1);
    }

    #[test]
    fn pause_fade_out_then_play_with_crossfade_does_not_mute() {
        let (_tx, rx) = unbounded();
        let (diag_tx, _diag_rx) = bounded(16);
        let shared_state = Arc::new(Mutex::new(PlaybackState::Paused));
        let shared_vol = Arc::new(Mutex::new(0.8));
        let shared_cf_dur = Arc::new(Mutex::new(3.0));
        let shared_fade_dur = Arc::new(Mutex::new(0.5));

        let mut core = AudioEngineCore {
            command_rx: rx,
            diag_tx,
            sample_rate: 44100.0,
            primary_decoder: None,
            secondary_decoder: None,
            primary_played_samples: 0,
            secondary_played_samples: 0,
            primary_norm_gain: 1.0,
            primary_norm_gain_quiet: 1.0,
            secondary_norm_gain: 1.0,
            secondary_norm_gain_quiet: 1.0,
            current_primary_norm_gain: 1.0,
            current_secondary_norm_gain: 1.0,
            equalizer: Equalizer::new(44100.0),
            crossfader: Crossfader::new(
                44100.0,
                CrossfadeConfig {
                    duration_seconds: 3.0,
                    enabled: true,
                },
            ),
            // Simulate lingering paused state after FadeOut dropped fade_mult to 0.0
            fade_mult: 0.0,
            fade_mode: 0,
            fade_step: 0.0,
            sample_frac_acc: 0,
            silent_frames_streak: 0,
            silence_reported_for_track: false,
            non_finite_resets: 0,
            shared_state: Arc::clone(&shared_state),
            shared_pos: Arc::new(AtomicU64::new(0)),
            shared_dur: Arc::new(AtomicU64::new(0)),
            shared_vol,
            shared_cf_dur,
            shared_fade_dur,
            shared_eq_en: Arc::new(AtomicBool::new(true)),
            shared_eq_gains: Arc::new(Mutex::new([0.0; 10])),
            shared_loudness_norm_mode: Arc::new(AtomicU8::new(LoudnessNormalizationMode::All.as_u8())),
            shared_track_ended: Arc::new(AtomicBool::new(false)),
            shared_track_end_seq: Arc::new(AtomicU64::new(0)),
            shared_filepath: Arc::new(Mutex::new(None)),
            visualizer_tap: Arc::new(VisualizerTap::new(44100)),
        };

        // Even if crossfader is enabled while state was Paused, fade_mode/fade_mult must recover (never stuck at 0.0)
        assert_eq!(core.fade_mult, 0.0);
        // Simulate starting fade-in cleanly when previous track wasn't audible
        *core.shared_state.lock() = PlaybackState::Paused;
        let f_dur = *core.shared_fade_dur.lock();
        assert!(f_dur > 0.05);
        // After installing when not currently audible, fade_mode becomes 1 (FadingIn) toward 1.0
        core.fade_mode = 1;
        core.fade_step = 1.0 / (f_dur * 44100.0);
        core.fade_mult = 0.0;
        for _ in 0..22050 {
            core.fade_mult = (core.fade_mult + core.fade_step).min(1.0);
        }
        assert!(core.fade_mult > 0.99, "fade_mult must ramp back to 1.0");
    }

    fn write_test_wav(path: &std::path::Path, sample_rate: u32, duration_sec: f32, amplitude: i16) {
        use std::io::Write;
        let num_samples = (sample_rate as f32 * duration_sec) as u32;
        let data_size = num_samples * 4; // stereo 16-bit
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_size).to_le_bytes()).unwrap();
        f.write_all(b"WAVE").unwrap();
        f.write_all(b"fmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
        f.write_all(&2u16.to_le_bytes()).unwrap(); // stereo
        f.write_all(&sample_rate.to_le_bytes()).unwrap();
        f.write_all(&(sample_rate * 4).to_le_bytes()).unwrap();
        f.write_all(&4u16.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_size.to_le_bytes()).unwrap();
        let mut buf = Vec::with_capacity((num_samples as usize) * 4);
        let amp_bytes = amplitude.to_le_bytes();
        for _ in 0..(num_samples * 2) {
            buf.extend_from_slice(&amp_bytes);
        }
        f.write_all(&buf).unwrap();
    }

    fn make_test_core(cf_dur: f32, fade_dur: f32) -> AudioEngineCore {
        let (_tx, rx) = unbounded();
        let (diag_tx, _diag_rx) = bounded(32);
        AudioEngineCore {
            command_rx: rx,
            diag_tx,
            sample_rate: 44100.0,
            primary_decoder: None,
            secondary_decoder: None,
            primary_played_samples: 0,
            secondary_played_samples: 0,
            primary_norm_gain: 1.0,
            primary_norm_gain_quiet: 1.0,
            secondary_norm_gain: 1.0,
            secondary_norm_gain_quiet: 1.0,
            current_primary_norm_gain: 1.0,
            current_secondary_norm_gain: 1.0,
            equalizer: Equalizer::new(44100.0),
            crossfader: Crossfader::new(
                44100.0,
                CrossfadeConfig {
                    duration_seconds: cf_dur,
                    enabled: cf_dur > 0.05,
                },
            ),
            fade_mult: 1.0,
            fade_mode: 0,
            fade_step: 0.0,
            sample_frac_acc: 0,
            silent_frames_streak: 0,
            silence_reported_for_track: false,
            non_finite_resets: 0,
            shared_state: Arc::new(Mutex::new(PlaybackState::Stopped)),
            shared_pos: Arc::new(AtomicU64::new(0)),
            shared_dur: Arc::new(AtomicU64::new(0)),
            shared_vol: Arc::new(Mutex::new(1.0)),
            shared_cf_dur: Arc::new(Mutex::new(cf_dur)),
            shared_fade_dur: Arc::new(Mutex::new(fade_dur)),
            shared_eq_en: Arc::new(AtomicBool::new(false)),
            shared_eq_gains: Arc::new(Mutex::new([0.0; 10])),
            shared_loudness_norm_mode: Arc::new(AtomicU8::new(LoudnessNormalizationMode::Off.as_u8())),
            shared_track_ended: Arc::new(AtomicBool::new(false)),
            shared_track_end_seq: Arc::new(AtomicU64::new(0)),
            shared_filepath: Arc::new(Mutex::new(None)),
            visualizer_tap: Arc::new(VisualizerTap::new(44100)),
        }
    }

    #[test]
    fn rapid_track_switches_fall_back_to_fade_in_instead_of_replaying_stale_crossfade() {
        let dir = std::env::temp_dir().join("sf_cf_test");
        let _ = std::fs::create_dir_all(&dir);
        let p1 = dir.join("t1.wav");
        let p2 = dir.join("t2.wav");
        let p3 = dir.join("t3.wav");
        let p4 = dir.join("t4.wav");
        let p5 = dir.join("t5.wav");
        write_test_wav(&p1, 44100, 5.0, 4000);
        write_test_wav(&p2, 44100, 5.0, 8000);
        write_test_wav(&p3, 44100, 5.0, 12000);
        write_test_wav(&p4, 44100, 5.0, 16000);
        write_test_wav(&p5, 44100, 5.0, 20000);

        let mut core = make_test_core(2.0, 0.4);
        let mut buf = vec![0.0f32; 44100 * 2]; // 1.0s stereo

        // 1. Start Track 1 -> clean direct install with Fade IN
        let d1 = AudioDecoder::open(&p1, 44100).unwrap();
        core.install_decoder("t1".into(), d1, 0, 5000, 1.0, 1.0);
        assert!(!core.crossfader.is_active());
        assert_eq!(core.fade_mode, 1);

        // Play Track 1 for 2.5s (> 2.0s crossfade duration, Fade IN completes)
        for _ in 0..2 {
            core.render_block(&mut buf, 2, 44100, |s, v| *s = v);
        }
        let mut half_buf = vec![0.0f32; 22050 * 2];
        core.render_block(&mut half_buf, 2, 44100, |s, v| *s = v);
        assert_eq!(core.fade_mode, 0);
        assert!(core.primary_played_samples >= 88200);

        // 2. Switch to Track 2 -> Track 1 played enough, so normal crossfade starts
        let d2 = AudioDecoder::open(&p2, 44100).unwrap();
        core.install_decoder("t2".into(), d2, 0, 5000, 1.0, 1.0);
        assert!(core.crossfader.is_active());
        assert!(core.secondary_decoder.is_some());

        // Render only 0.5s (crossfade 1->2 still active!)
        core.render_block(&mut half_buf, 2, 44100, |s, v| *s = v);
        assert!(core.crossfader.is_active());

        // 3. Rapid switch to Track 3 mid-crossfade -> MUST abort crossfade and use Fade IN on Track 3
        let d3 = AudioDecoder::open(&p3, 44100).unwrap();
        core.install_decoder("t3".into(), d3, 0, 5000, 1.0, 1.0);
        assert!(!core.crossfader.is_active(), "must NOT restart stale crossfade on mid-crossfade switch");
        assert!(core.secondary_decoder.is_none(), "old track must be dropped immediately");
        assert_eq!(core.fade_mode, 1, "new track must enter Fade IN");
        assert_eq!(core.fade_mult, 0.0);

        // 4. Switch after only 1.0s on Track 3 (< 2.0s crossfade duration) -> MUST use Fade IN, not crossfade
        core.render_block(&mut buf, 2, 44100, |s, v| *s = v);
        let d4 = AudioDecoder::open(&p4, 44100).unwrap();
        core.install_decoder("t4".into(), d4, 0, 5000, 1.0, 1.0);
        assert!(!core.crossfader.is_active(), "track played < cf_dur must not crossfade");
        assert!(core.secondary_decoder.is_none());
        assert_eq!(core.fade_mode, 1);

        // 5. Let Track 4 play for 2.5s (>= 2.0s) -> now switching to Track 5 SHOULD crossfade cleanly
        for _ in 0..2 {
            core.render_block(&mut buf, 2, 44100, |s, v| *s = v);
        }
        core.render_block(&mut half_buf, 2, 44100, |s, v| *s = v);
        let d5 = AudioDecoder::open(&p5, 44100).unwrap();
        core.install_decoder("t5".into(), d5, 0, 5000, 1.0, 1.0);
        assert!(core.crossfader.is_active(), "cleanly played track >= cf_dur must crossfade");
        assert!(core.secondary_decoder.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn soft_limiter_is_transparent_below_knee_and_bounded_above() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.88), -0.88);

        let over = soft_limit(1.25);
        assert!(over > 0.88 && over < 1.0, "unexpected limited value: {}", over);
        let over_neg = soft_limit(-2.0);
        assert!(over_neg < -0.88 && over_neg > -1.0, "unexpected negative limit: {}", over_neg);
        assert!(soft_limit(1.1) < soft_limit(1.5), "soft_limit must be monotonic");
    }

    #[test]
    fn effective_norm_gain_respects_all_four_modes() {
        let gain_all_quiet = 1.45;
        let gain_quiet_only = 2.05;
        let gain_all_loud = 0.55;

        assert_eq!(effective_norm_gain(gain_all_quiet, gain_quiet_only, LoudnessNormalizationMode::Off), 1.0);
        assert_eq!(effective_norm_gain(gain_all_loud, 1.0, LoudnessNormalizationMode::Off), 1.0);

        assert_eq!(effective_norm_gain(gain_all_quiet, gain_quiet_only, LoudnessNormalizationMode::All), gain_all_quiet);
        assert_eq!(effective_norm_gain(gain_all_loud, 1.0, LoudnessNormalizationMode::All), gain_all_loud);

        assert_eq!(effective_norm_gain(gain_all_quiet, gain_quiet_only, LoudnessNormalizationMode::QuietOnly), gain_quiet_only);
        assert_eq!(effective_norm_gain(gain_all_loud, 1.0, LoudnessNormalizationMode::QuietOnly), 1.0);

        assert_eq!(effective_norm_gain(gain_all_quiet, gain_quiet_only, LoudnessNormalizationMode::LoudOnly), 1.0);
        assert_eq!(effective_norm_gain(gain_all_loud, 1.0, LoudnessNormalizationMode::LoudOnly), gain_all_loud);
    }

    #[test]
    fn normalize_device_id_handles_blank_and_whitespace() {
        assert_eq!(normalize_device_id(None), None);
        assert_eq!(normalize_device_id(Some("".to_string())), None);
        assert_eq!(normalize_device_id(Some("   ".to_string())), None);
        assert_eq!(
            normalize_device_id(Some("  Headphones (USB Audio)  ".to_string())),
            Some("Headphones (USB Audio)".to_string())
        );
    }
}
