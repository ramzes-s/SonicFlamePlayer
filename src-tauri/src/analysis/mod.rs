//! analysis/mod.rs — Acoustic Audio Feature Extraction (FFT/DSP) & Recommendations Engine
//!
//! Provides 6-dimensional acoustic profiling:
//! 1. Tempo (BPM via log-spectral onset autocorrelation + tempo prior)
//! 2. Energy (Log-spectral onset density + dynamic transient punch)
//! 3. Mood (Energy-weighted Spectral Centroid / Brightness)
//! 4. ZCR (Sample-rate normalized Zero-Crossing Rate)
//! 5. Spectral Flux (STFT Temporal Variance, two-sided)
//! 6. HPSS Ratio (Harmonic vs Percussive balance / 1 - Spectral Flatness)
//!
//! Plus precision-first similarity computation with dynamic per-dimension tolerances,
//! zero-kill gate, bipartite genre scoring, artist diversity penalty, and language filtering.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use rustfft::{num_complex::Complex, FftPlanner};
use serde::{Deserialize, Serialize};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::db::TrackRecord;

// Constants aligned with SonicFlame calibration
pub const TEMPO_MIN: f32 = 50.0;
pub const TEMPO_MAX: f32 = 199.0;
pub const ENERGY_MIN: f32 = 0.01;
pub const ENERGY_MAX: f32 = 1.0;
pub const MOOD_MIN: f32 = 0.01;
pub const MOOD_MAX: f32 = 1.0;
pub const FLUX_MIN: f32 = 0.0;
pub const FLUX_MAX: f32 = 140.0;
pub const HPSS_NORM_MIN: f32 = 0.5;
pub const HPSS_NORM_MAX: f32 = 1.0;

// Macro weights (sum = 1.0)
pub const GENRE_WEIGHT: f32 = 0.35;
pub const AUDIO_WEIGHT: f32 = 0.58;
pub const YEAR_WEIGHT: f32 = 0.07;

// 6D Audio sub-weights (sum = 1.44)
pub const AUDIO_WEIGHT_TEMPO: f32 = 0.30;
pub const AUDIO_WEIGHT_ENERGY: f32 = 0.25;
pub const AUDIO_WEIGHT_FLUX: f32 = 0.25;
pub const AUDIO_WEIGHT_MOOD: f32 = 0.22;
pub const AUDIO_WEIGHT_HPSS: f32 = 0.22;
pub const AUDIO_WEIGHT_ZCR: f32 = 0.20;
const AUDIO_WEIGHT_SUM: f32 = AUDIO_WEIGHT_TEMPO
    + AUDIO_WEIGHT_ENERGY
    + AUDIO_WEIGHT_FLUX
    + AUDIO_WEIGHT_MOOD
    + AUDIO_WEIGHT_HPSS
    + AUDIO_WEIGHT_ZCR;

// Similarity tuning & penalties
pub const TOL_BASELINE: f32 = 0.40;
pub const ZERO_KILL_TOL_FLOOR: f32 = 0.16;
pub const PARTIAL_GENRE_BOOST_FACTOR: f32 = 1.15;
pub const MAX_GENRES_FOR_COMPARISON: usize = 3;
pub const PENALTY_ARTIST: f32 = 0.08;
pub const PENALTY_LANGUAGE: f32 = 0.35;
pub const SIMILARITY_THRESHOLD_BASE: f32 = 0.54;

const GENRE_GROUPS_JSON: &str = include_str!("../../../res/genres/genre_groups.json");
const GENRE_MAP_JSON: &str = include_str!("../../../res/genres/genre_map.json");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioFeatures {
    pub tempo: f32,
    pub energy: f32,
    pub mood: f32,
    pub zcr: f32,
    pub spectral_flux: f32,
    pub hpss_ratio: f32,
    pub loudness_lufs: Option<f32>,
    pub peak_amplitude: Option<f32>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct GenreGroupItem {
    name: String,
    genres: Vec<String>,
}

#[derive(Deserialize)]
struct GenreGroupsWrapper {
    groups: Vec<GenreGroupItem>,
}

fn normalize_tag_key(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_lowercase()
}

fn loose_tag_key(clean_lower: &str) -> String {
    clean_lower
        .replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub struct GenreDatabase {
    pub genre_map: HashMap<String, String>,
    pub genre_groups: HashMap<String, Vec<usize>>,
}

impl GenreDatabase {
    pub fn new() -> Self {
        let raw_map: HashMap<String, String> =
            serde_json::from_str(GENRE_MAP_JSON).unwrap_or_default();

        // Store all canonical keys and targets lowercased, plus loose hyphen/underscore aliases
        let mut genre_map = HashMap::with_capacity(raw_map.len() * 2);
        for (k, v) in raw_map {
            let k_norm = normalize_tag_key(&k);
            let v_norm = normalize_tag_key(&v);
            if k_norm.is_empty() || v_norm.is_empty() {
                continue;
            }
            let k_loose = loose_tag_key(&k_norm);
            genre_map.insert(k_norm, v_norm.clone());
            if !k_loose.is_empty() {
                genre_map.entry(k_loose).or_insert(v_norm);
            }
        }

        let mut genre_groups: HashMap<String, Vec<usize>> = HashMap::new();
        if let Ok(wrapper) = serde_json::from_str::<GenreGroupsWrapper>(GENRE_GROUPS_JSON) {
            for (idx, grp) in wrapper.groups.into_iter().enumerate() {
                for g in grp.genres {
                    let g_norm = normalize_tag_key(&g);
                    if g_norm.is_empty() {
                        continue;
                    }
                    let canonical = genre_map.get(&g_norm).cloned().unwrap_or_else(|| g_norm.clone());
                    for key in [g_norm, canonical] {
                        let entry = genre_groups.entry(key).or_default();
                        if !entry.contains(&idx) {
                            entry.push(idx);
                        }
                    }
                }
            }
        }

        Self {
            genre_map,
            genre_groups,
        }
    }

    pub fn normalize_genre(&self, raw: &str) -> String {
        let clean = normalize_tag_key(raw);
        if clean.is_empty() {
            return clean;
        }
        if let Some(canonical) = self.genre_map.get(&clean) {
            return canonical.clone();
        }
        let loose = loose_tag_key(&clean);
        if let Some(canonical) = self.genre_map.get(&loose) {
            return canonical.clone();
        }
        clean
    }
}

static GENRE_DB: OnceLock<GenreDatabase> = OnceLock::new();

pub fn get_genre_db() -> &'static GenreDatabase {
    GENRE_DB.get_or_init(GenreDatabase::new)
}

#[derive(Clone)]
struct KWeightBiquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl KWeightBiquad {
    fn stage1_high_shelf(sample_rate: f64) -> Self {
        let db = 3.999843853973347_f64;
        let f0 = 1681.974450955533_f64;
        let q = 0.7071752369554196_f64;
        let k = (std::f64::consts::PI * f0 / sample_rate.max(8000.0)).tan();
        let vh = 10.0_f64.powf(db / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        Self {
            b0: (vh + vb * k / q + k * k) / a0,
            b1: 2.0 * (k * k - vh) / a0,
            b2: (vh - vb * k / q + k * k) / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn stage2_high_pass(sample_rate: f64) -> Self {
        let f0 = 38.13547087602444_f64;
        let q = 0.5003270373238773_f64;
        let k = (std::f64::consts::PI * f0 / sample_rate.max(8000.0)).tan();
        let a0 = 1.0 + k / q + k * k;
        Self {
            b0: 1.0 / a0,
            b1: -2.0 / a0,
            b2: 1.0 / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// ITU-R BS.1770-4 / EBU R128 K-weighted integrated loudness (LUFS) & sample peak meter.
pub struct LoudnessMeter {
    stage1_l: KWeightBiquad,
    stage2_l: KWeightBiquad,
    stage1_r: KWeightBiquad,
    stage2_r: KWeightBiquad,
    step_samples: usize,
    step_fill: usize,
    cur_step_sum_sq: f64,
    step_means: Vec<f64>,
    peak: f32,
}

impl LoudnessMeter {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8000) as f64;
        let step_samples = ((sr * 0.1).round() as usize).max(1);
        Self {
            stage1_l: KWeightBiquad::stage1_high_shelf(sr),
            stage2_l: KWeightBiquad::stage2_high_pass(sr),
            stage1_r: KWeightBiquad::stage1_high_shelf(sr),
            stage2_r: KWeightBiquad::stage2_high_pass(sr),
            step_samples,
            step_fill: 0,
            cur_step_sum_sq: 0.0,
            step_means: Vec::with_capacity(600),
            peak: 0.0,
        }
    }

    #[inline]
    pub fn push_stereo(&mut self, left: f32, right: f32) {
        let l = if left.is_finite() { left } else { 0.0 };
        let r = if right.is_finite() { right } else { 0.0 };
        let abs_max = l.abs().max(r.abs());
        if abs_max > self.peak {
            self.peak = abs_max;
        }

        let wl = self.stage2_l.process(self.stage1_l.process(l as f64));
        let wr = self.stage2_r.process(self.stage1_r.process(r as f64));
        self.cur_step_sum_sq += wl * wl + wr * wr;
        self.step_fill += 1;

        if self.step_fill >= self.step_samples {
            self.step_means
                .push(self.cur_step_sum_sq / self.step_samples as f64);
            self.cur_step_sum_sq = 0.0;
            self.step_fill = 0;
        }
    }

    /// Returns `(integrated_lufs, peak_amplitude)`.
    pub fn finalize(mut self) -> (f32, f32) {
        // Flush trailing partial block if meaningful (>= 25ms)
        if self.step_means.is_empty() && self.step_fill > 0 {
            self.step_means
                .push(self.cur_step_sum_sq / self.step_fill as f64);
        }

        if self.step_means.is_empty() {
            return (-70.0, self.peak);
        }

        // 400 ms sliding gating blocks (4 consecutive 100 ms steps), or all available steps if shorter
        let mut block_powers = Vec::new();
        if self.step_means.len() >= 4 {
            for w in self.step_means.windows(4) {
                block_powers.push((w[0] + w[1] + w[2] + w[3]) * 0.25);
            }
        } else {
            let avg = self.step_means.iter().sum::<f64>() / self.step_means.len() as f64;
            block_powers.push(avg);
        }

        // Absolute gate: -70 LUFS => z > 10^((-70 + 0.691) / 10)
        let abs_thresh = 10.0_f64.powf((-70.0 + 0.691) / 10.0);
        let abs_blocks: Vec<f64> = block_powers
            .into_iter()
            .filter(|&p| p > abs_thresh)
            .collect();

        if abs_blocks.is_empty() {
            return (-70.0, self.peak);
        }

        let ungated_mean = abs_blocks.iter().sum::<f64>() / abs_blocks.len() as f64;
        let gamma_r = (-0.691 + 10.0 * ungated_mean.log10()) - 10.0;
        let rel_thresh = 10.0_f64.powf((gamma_r + 0.691) / 10.0);

        let mut rel_sum = 0.0f64;
        let mut rel_count = 0usize;
        for &p in &abs_blocks {
            if p > rel_thresh {
                rel_sum += p;
                rel_count += 1;
            }
        }

        let final_power = if rel_count > 0 {
            rel_sum / rel_count as f64
        } else {
            ungated_mean
        };

        let lufs = if final_power > 1e-12 {
            (-0.691 + 10.0 * final_power.log10()).clamp(-70.0, 6.0) as f32
        } else {
            -70.0
        };

        (lufs, self.peak)
    }
}

/// Decode first N seconds of audio, returning mono samples, sample rate, and BS.1770 loudness + peak
fn decode_audio_with_loudness(
    filepath: &str,
    max_seconds: f64,
) -> Result<(Vec<f32>, u32, f32, f32)> {
    let path = Path::new(filepath);
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let meta_opts = MetadataOptions::default();
    let fmt_opts = FormatOptions::default();

    let probed = match symphonia::default::get_probe().format(
        &hint,
        MediaSourceStream::new(Box::new(File::open(path)?), Default::default()),
        &fmt_opts,
        &meta_opts,
    ) {
        Ok(p) => p,
        Err(_) => symphonia::default::get_probe().format(
            &Hint::new(),
            MediaSourceStream::new(Box::new(File::open(path)?), Default::default()),
            &fmt_opts,
            &meta_opts,
        )?,
    };
    let mut format = probed.format;

    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow!("No supported audio track in {}", filepath))?;

    let track_id = track.id;
    let mut codec_params = track.codec_params.clone();
    crate::audio::decoder::sanitize_codec_params(&mut codec_params);
    let sample_rate = codec_params.sample_rate.unwrap_or(44100);
    let channels = codec_params.channels.map(|c| c.count()).unwrap_or(2);

    let dec_opts = DecoderOptions::default();
    let mut decoder = crate::audio::decoder::get_codec_registry().make(&codec_params, &dec_opts)?;

    let max_samples = (sample_rate as f64 * max_seconds) as usize;
    let mut mono_samples = Vec::with_capacity(max_samples);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut loudness_meter = LoudnessMeter::new(sample_rate);

    while mono_samples.len() < max_samples {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                if sample_buf.is_none() {
                    let spec = *decoded.spec();
                    let dur = decoded.capacity() as u64;
                    sample_buf = Some(SampleBuffer::new(dur, spec));
                }

                if let Some(buf) = sample_buf.as_mut() {
                    buf.copy_interleaved_ref(decoded);
                    let samples = buf.samples();

                    if channels <= 1 {
                        for &s in samples {
                            loudness_meter.push_stereo(s, s);
                            mono_samples.push(s);
                            if mono_samples.len() >= max_samples {
                                break;
                            }
                        }
                    } else {
                        let frame_count = samples.len() / channels;
                        for i in 0..frame_count {
                            let l = samples[i * channels];
                            let r = samples[i * channels + 1];
                            loudness_meter.push_stereo(l, r);

                            let mut sum = 0.0f32;
                            for c in 0..channels {
                                sum += samples[i * channels + c];
                            }
                            mono_samples.push(sum / channels as f32);
                            if mono_samples.len() >= max_samples {
                                break;
                            }
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }

    let (lufs, peak) = loudness_meter.finalize();
    Ok((mono_samples, sample_rate, lufs, peak))
}

/// Decode first N seconds of audio and return mono samples + sample rate
pub fn decode_audio_snippet(filepath: &str, max_seconds: f64) -> Result<(Vec<f32>, u32)> {
    let (mono, sr, _, _) = decode_audio_with_loudness(filepath, max_seconds)?;
    Ok((mono, sr))
}

/// Select representative active audio segment (skipping long intros / leading silence) and RMS-normalize.
fn prepare_analysis_samples(samples: &[f32], sr: u32, duration_secs: f64) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }

    let sr_usize = sr.max(8000) as usize;
    let target_len = ((sr as f64 * duration_secs) as usize).max(2048);

    // Skip first 20s intro on full-length tracks (> 55s) so main verse/chorus body dominates spectral features;
    // skip 10s on medium tracks (> 35s), otherwise skip leading digital silence.
    let start_idx = if samples.len() > sr_usize * 55 {
        sr_usize * 20
    } else if samples.len() > sr_usize * 35 {
        sr_usize * 10
    } else {
        // Otherwise skip leading digital silence / quiet fade-in (up to first 10s)
        let search_limit = samples.len().min(sr_usize * 10);
        let first_active = samples[..search_limit]
            .iter()
            .position(|&s| s.abs() >= 0.002)
            .unwrap_or(0);
        if samples.len().saturating_sub(first_active) >= sr_usize * 4 {
            first_active
        } else {
            0
        }
    };

    let end_idx = (start_idx + target_len).min(samples.len());
    let slice = &samples[start_idx..end_idx];
    if slice.is_empty() {
        return Vec::new();
    }

    // RMS normalize to target_rms = 0.15 so quiet vinyl/acoustic masters compare fairly with loud masters
    let mean_sq = slice.iter().map(|&s| s * s).sum::<f32>() / slice.len() as f32;
    let rms = mean_sq.sqrt();
    let gain = if rms > 1e-6 {
        (0.15 / rms).clamp(0.1, 12.0)
    } else {
        1.0
    };

    slice.iter().map(|&s| (s * gain).clamp(-2.0, 2.0)).collect()
}

/// Target integrated loudness (EBU R128 / streaming standard) used for balanced All/LoudOnly leveling.
pub const TARGET_LOUDNESS_LUFS: f32 = -14.0;
/// Target level for `QuietOnly` mode where loud tracks stay untouched (typical modern library median ~ -9..-10 LUFS).
pub const QUIET_ONLY_TARGET_LUFS: f32 = -10.5;
/// Deviations within `±2.0 LU` around `-14.0 LUFS` (`-16.0 .. -12.0 LUFS`) are left untouched in All/LoudOnly.
pub const LOUDNESS_DEADBAND_DB: f32 = 2.0;
/// Threshold for `QuietOnly`: tracks quieter than `-12.0 LUFS` (`diff >= 1.5 LU` below `-10.5`) get boosted.
pub const QUIET_ONLY_DEADBAND_DB: f32 = 1.5;

fn compute_boost_with_limiter_headroom(
    mut diff_db: f32,
    peak_amplitude: Option<f32>,
    max_limiter_overrun: f32,
) -> f32 {
    if diff_db > 3.0 {
        diff_db *= 0.90;
    }
    diff_db = diff_db.clamp(-18.0, 12.0);

    let mut gain = 10.0_f32.powf(diff_db / 20.0);

    if gain > 1.0 {
        if let Some(peak) = peak_amplitude {
            if peak.is_finite() && peak > 1e-4 {
                // Allow sparse transients above 1.0 into the soft limiter while preventing excessive saturation
                let max_safe_gain = (max_limiter_overrun / peak).max(1.0);
                gain = gain.min(max_safe_gain);
            }
        }
    }

    gain.clamp(0.125, 4.0)
}

/// Compute linear playback gain to normalize track loudness toward `TARGET_LOUDNESS_LUFS` (-14 LUFS).
/// - Tracks within `±2.0 LU` of target return `1.0` (only noticeable deviations trigger leveling).
/// - Large upward boosts (> +3 dB) are damped by 10% to keep natural dynamics and allow for windowed analysis tolerance.
pub fn compute_loudness_gain(loudness_lufs: Option<f32>, peak_amplitude: Option<f32>) -> f32 {
    let Some(lufs) = loudness_lufs else {
        return 1.0;
    };
    if !lufs.is_finite() || lufs <= -69.5 || lufs > 6.0 {
        return 1.0;
    }

    let diff_db = TARGET_LOUDNESS_LUFS - lufs;
    if diff_db.abs() <= LOUDNESS_DEADBAND_DB {
        return 1.0;
    }

    compute_boost_with_limiter_headroom(diff_db, peak_amplitude, 1.50)
}

/// Compute linear playback gain for `QuietOnly` mode, raising quiet tracks (`< -12.0 LUFS`)
/// toward `-10.5 LUFS` so they match typical unattenuated loud tracks without lowering loud tracks.
pub fn compute_quiet_only_loudness_gain(
    loudness_lufs: Option<f32>,
    peak_amplitude: Option<f32>,
) -> f32 {
    let Some(lufs) = loudness_lufs else {
        return 1.0;
    };
    if !lufs.is_finite() || lufs <= -69.5 || lufs > 6.0 {
        return 1.0;
    }

    let diff_db = QUIET_ONLY_TARGET_LUFS - lufs;
    if diff_db <= QUIET_ONLY_DEADBAND_DB {
        return 1.0;
    }

    compute_boost_with_limiter_headroom(diff_db, peak_amplitude, 1.90)
}

/// Compute 6-dimensional acoustic features calibrated with 2048-point STFT & onset strength
pub fn analyze_audio_file(filepath: &str, duration_secs: f64) -> Result<AudioFeatures> {
    // Decode up to +20s extra so 20s intro-skipping still gets a full `duration_secs` window
    let decode_secs = if duration_secs >= 25.0 {
        duration_secs + 20.0
    } else {
        duration_secs
    };
    let (raw_samples, sr, loudness_lufs, peak_amplitude) =
        decode_audio_with_loudness(filepath, decode_secs)?;
    let samples = prepare_analysis_samples(&raw_samples, sr, duration_secs);

    if samples.len() < 2048 {
        return Ok(AudioFeatures {
            tempo: 120.0,
            energy: 0.5,
            mood: 0.5,
            zcr: 0.1,
            spectral_flux: 20.0,
            hpss_ratio: 0.75,
            loudness_lufs: Some(loudness_lufs),
            peak_amplitude: Some(peak_amplitude),
        });
    }

    let n = samples.len();
    let sr_f = sr as f32;

    // 1. Sample-rate normalized Zero Crossing Rate [0.0 .. 1.0]
    let mut crossings = 0usize;
    for i in 1..n {
        if (samples[i] >= 0.0 && samples[i - 1] < 0.0)
            || (samples[i] < 0.0 && samples[i - 1] >= 0.0)
        {
            crossings += 1;
        }
    }
    let zcr = ((crossings as f32 / n as f32) * (44100.0 / sr_f) * 4.0).clamp(0.0, 1.0);

    // 2. STFT Analysis (FFT size 2048, hop 512) — zero per-frame Vec retention
    let fft_size = 2048usize;
    let hop_size = 512usize;
    let half = fft_size / 2;
    let num_frames = (n - fft_size) / hop_size + 1;

    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(fft_size);

    let window: Vec<f32> = (0..fft_size)
        .map(|i| {
            0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (fft_size - 1) as f32).cos())
        })
        .collect();

    let mut buffer: Vec<Complex<f32>> = vec![Complex::new(0.0, 0.0); fft_size];
    let mut prev_mags: Vec<f32> = Vec::with_capacity(half);
    let mut prev_log_mags: Vec<f32> = Vec::with_capacity(half);
    let mut curr_mags: Vec<f32> = vec![0.0; half];
    let mut curr_log_mags: Vec<f32> = vec![0.0; half];

    let freq_step = (sr_f / 2.0) / half as f32;
    let musical_max_bin = ((12000.0 / freq_step).ceil() as usize).clamp(8, half);
    let musical_min_bin = ((35.0 / freq_step).floor() as usize).clamp(1, musical_max_bin - 1);
    let log_band_count = (musical_max_bin - musical_min_bin) as f32;

    let mut frame_rms_values = Vec::with_capacity(num_frames);
    let mut onset_envelope = Vec::with_capacity(num_frames);
    let mut flux_sum = 0.0f32;
    let mut weighted_centroid_num = 0.0f32;
    let mut weighted_centroid_den = 0.0f32;
    let mut flatness_sum = 0.0f32;
    let mut flatness_count = 0usize;

    for f_idx in 0..num_frames {
        let start = f_idx * hop_size;

        let mut time_sq = 0.0f32;
        for i in 0..fft_size {
            let s = samples[start + i];
            time_sq += s * s;
            buffer[i] = Complex::new(s * window[i], 0.0);
        }
        let frame_rms = (time_sq / fft_size as f32).sqrt();
        frame_rms_values.push(frame_rms);

        fft.process(&mut buffer);

        let mut sum_mag = 0.0f32;
        let mut weighted_freq_sum = 0.0f32;
        let mut log_sum = 0.0f32;

        for k in 0..half {
            let m = buffer[k].norm();
            curr_mags[k] = m;
            curr_log_mags[k] = (1.0 + m).ln();
            sum_mag += m;
            weighted_freq_sum += (k as f32 * freq_step) * m;
            log_sum += (m + 1e-7).ln();
        }

        // Energy-weighted Spectral Centroid & Spectral Flatness
        if sum_mag > 1e-4 {
            let frame_centroid = weighted_freq_sum / sum_mag;
            weighted_centroid_num += frame_centroid * frame_rms;
            weighted_centroid_den += frame_rms;

            let geom_mean = (log_sum / half as f32).exp();
            let arith_mean = sum_mag / half as f32;
            if arith_mean > 1e-6 {
                flatness_sum += (geom_mean / arith_mean).clamp(0.0, 1.0);
                flatness_count += 1;
            }
        }

        // Two-sided Spectral Flux & Log-Spectral Onset Strength
        if f_idx > 0 {
            let mut diff_sq = 0.0f32;
            let mut onset_pos = 0.0f32;
            for k in 0..half {
                let d = curr_mags[k] - prev_mags[k];
                diff_sq += d * d;
                if k >= musical_min_bin && k < musical_max_bin {
                    let ld = curr_log_mags[k] - prev_log_mags[k];
                    if ld > 0.0 {
                        onset_pos += ld;
                    }
                }
            }
            flux_sum += diff_sq.sqrt();
            onset_envelope.push(onset_pos / log_band_count);
        } else {
            onset_envelope.push(0.0);
        }

        if prev_mags.is_empty() {
            prev_mags.extend_from_slice(&curr_mags);
            prev_log_mags.extend_from_slice(&curr_log_mags);
        } else {
            prev_mags.copy_from_slice(&curr_mags);
            prev_log_mags.copy_from_slice(&curr_log_mags);
        }
    }

    // 3. Energy: loudness-independent onset strength (70%) + dynamic frame contrast (30%)
    let mean_onset = if onset_envelope.len() > 1 {
        onset_envelope[1..].iter().sum::<f32>() / (onset_envelope.len() - 1) as f32
    } else {
        0.15
    };
    let onset_norm = (mean_onset / 0.24).clamp(0.0, 1.0);

    let dynamic_norm = if frame_rms_values.len() > 4 {
        let mut sorted_rms = frame_rms_values.clone();
        sorted_rms.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p90 = sorted_rms[(sorted_rms.len() * 9) / 10];
        let p50 = sorted_rms[sorted_rms.len() / 2].max(0.02);
        ((p90 / p50 - 1.0) / 1.5).clamp(0.0, 1.0)
    } else {
        0.4
    };
    let energy = (0.70 * onset_norm + 0.30 * dynamic_norm).clamp(ENERGY_MIN, ENERGY_MAX);

    // 4. Mood: Energy-weighted Spectral Centroid normalized by capped Nyquist (22.05 kHz)
    let mean_centroid = if weighted_centroid_den > 1e-6 {
        weighted_centroid_num / weighted_centroid_den
    } else {
        1500.0
    };
    let nyquist_ref = (sr_f / 2.0).min(22050.0);
    let mood = ((mean_centroid / nyquist_ref) * 3.0).clamp(MOOD_MIN, MOOD_MAX);

    // 5. Spectral Flux (two-sided 2048-FFT delta scaled into [0..FLUX_MAX])
    let spectral_flux = if num_frames > 1 {
        (flux_sum / (num_frames - 1) as f32).clamp(FLUX_MIN, FLUX_MAX)
    } else {
        10.0
    };

    // 6. HPSS Ratio (1.0 - mean spectral flatness), kept in [HPSS_NORM_MIN..HPSS_NORM_MAX]
    let mean_flatness = if flatness_count > 0 {
        flatness_sum / flatness_count as f32
    } else {
        0.3
    };
    let hpss_ratio = (1.0 - mean_flatness).clamp(HPSS_NORM_MIN, HPSS_NORM_MAX);

    // 7. Tempo Estimation via log-spectral onset autocorrelation + Gaussian BPM prior
    let tempo = estimate_tempo(&onset_envelope, hop_size as f32 / sr_f);

    Ok(AudioFeatures {
        tempo,
        energy,
        mood,
        zcr,
        spectral_flux,
        hpss_ratio,
        loudness_lufs: Some(loudness_lufs),
        peak_amplitude: Some(peak_amplitude),
    })
}

/// Autocorrelation-based tempo estimator on the log-spectral onset envelope
/// with adaptive local-mean removal, soft Gaussian log-BPM prior, and parabolic refinement.
fn estimate_tempo(onsets: &[f32], hop_time: f32) -> f32 {
    if onsets.len() < 64 || hop_time <= 0.0 {
        return 120.0;
    }

    // Local mean subtraction (~0.5s window) so steady tones do not create DC lag bias
    let win = ((0.5 / hop_time).round() as usize).clamp(8, 64);
    let mut centered = Vec::with_capacity(onsets.len());
    for i in 0..onsets.len() {
        let lo = i.saturating_sub(win / 2);
        let hi = (i + win / 2 + 1).min(onsets.len());
        let local_mean = onsets[lo..hi].iter().sum::<f32>() / (hi - lo) as f32;
        centered.push((onsets[i] - local_mean).max(0.0));
    }

    let min_lag = (60.0 / (TEMPO_MAX * hop_time)).round().max(2.0) as usize;
    let max_lag = ((60.0 / (TEMPO_MIN * hop_time)).round() as usize).min(centered.len() / 2);
    if max_lag <= min_lag {
        return 120.0;
    }

    let mut scores = vec![0.0f32; max_lag + 1];
    let mut best_lag = min_lag;
    let mut max_score = f32::NEG_INFINITY;

    // Soft Gaussian log-BPM prior centered at 115 BPM (width 0.70 octaves) to resolve 2x/0.5x ambiguities
    let prior_center_log = 115.0f32.log2();
    let prior_sigma = 0.70f32;

    for lag in min_lag..=max_lag {
        let count = (centered.len() - lag) as f32;
        let mut corr = 0.0f32;
        for i in 0..(centered.len() - lag) {
            corr += centered[i] * centered[i + lag];
        }
        let norm_corr = corr / count.max(1.0);
        let bpm_at_lag = 60.0 / (lag as f32 * hop_time);
        let oct_dist = (bpm_at_lag.log2() - prior_center_log) / prior_sigma;
        let prior = (-0.5 * oct_dist * oct_dist).exp();
        let score = norm_corr * prior;
        scores[lag] = score;
        if score > max_score {
            max_score = score;
            best_lag = lag;
        }
    }

    if max_score <= 1e-12 {
        return 120.0;
    }

    // Parabolic interpolation around best_lag for sub-frame precision
    let refined_lag = if best_lag > min_lag && best_lag < max_lag {
        let y0 = scores[best_lag - 1];
        let y1 = scores[best_lag];
        let y2 = scores[best_lag + 1];
        let denom = y0 - 2.0 * y1 + y2;
        if denom.abs() > 1e-12 {
            let delta = (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5);
            best_lag as f32 + delta
        } else {
            best_lag as f32
        }
    } else {
        best_lag as f32
    };

    (60.0 / (refined_lag * hop_time)).clamp(TEMPO_MIN, TEMPO_MAX)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ScriptKind {
    Cyrillic,
    Latin,
    Other,
}

fn detect_script(t: &TrackRecord) -> ScriptKind {
    let mut has_cyrillic = false;
    let mut has_latin = false;

    for text in [&t.title, &t.artist] {
        for c in text.chars() {
            if ('\u{0400}'..='\u{04FF}').contains(&c) {
                has_cyrillic = true;
            } else if c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&c) {
                has_latin = true;
            }
        }
    }

    if has_cyrillic {
        ScriptKind::Cyrillic
    } else if has_latin {
        ScriptKind::Latin
    } else {
        ScriptKind::Other
    }
}

fn parse_artists(raw: &str) -> HashSet<String> {
    raw.split(|c| c == ';' || c == ',' || c == '/' || c == '&')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty() && s != "unknown artist")
        .collect()
}

fn has_shared_artist(a1: &str, a2: &str) -> bool {
    let set1 = parse_artists(a1);
    if set1.is_empty() {
        return false;
    }
    let set2 = parse_artists(a2);
    set1.iter().any(|x| set2.contains(x))
}

#[inline]
fn dim_similarity(v1: f32, v2: f32, tol: f32) -> f32 {
    let dist = (v1 - v2).abs();
    if dist >= tol || tol <= 0.0 {
        0.0
    } else {
        1.0 - dist / tol
    }
}

/// Normalize feature into [0..1] over [min..max]
#[inline]
fn norm_range(v: f32, min: f32, max: f32) -> f32 {
    ((v - min) / (max - min)).clamp(0.0, 1.0)
}

/// Dynamic per-dimension tolerances based on precision [0..40].
/// Matches SonicFlame: baseline tol 0.36 * 0.5 = 0.18 at precision=0, tightening to 0.09 at precision=40.
fn get_dim_tolerance(precision: u32) -> f32 {
    let prec = precision.clamp(0, 40) as f32;
    let mult = 1.0 - (prec / 40.0) * 0.5;
    TOL_BASELINE * 0.5 * mult
}

fn calculate_genre_score(t1: &TrackRecord, t2: &TrackRecord, precision: u32) -> f32 {
    let db = get_genre_db();

    let parse_unique = |raw_genre: &str| -> Vec<String> {
        let mut out = Vec::new();
        for g in crate::tags::parse_and_normalize_genres(raw_genre) {
            let norm = db.normalize_genre(&g);
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
                if out.len() >= MAX_GENRES_FOR_COMPARISON {
                    break;
                }
            }
        }
        out
    };

    let genres1 = parse_unique(&t1.genre);
    let genres2 = parse_unique(&t2.genre);

    if genres1.is_empty() && genres2.is_empty() {
        return 0.15;
    }
    if genres1.is_empty() || genres2.is_empty() {
        return if precision > 20 { 0.0 } else { 0.10 };
    }

    // Optimal bipartite greedy matching: each genre in track2 can match at most once
    let mut used2 = vec![false; genres2.len()];
    let mut total_match = 0.0f32;

    for g1 in &genres1 {
        let mut best_j: Option<usize> = None;
        let mut best_score = 0.0f32;

        for (j, g2) in genres2.iter().enumerate() {
            if used2[j] {
                continue;
            }
            let pair_score = if g1 == g2 {
                1.0
            } else if db
                .genre_groups
                .get(g1)
                .zip(db.genre_groups.get(g2))
                .is_some_and(|(grp1, grp2)| grp1.iter().any(|id| grp2.contains(id)))
            {
                0.90
            } else if g1.len() >= 3 && g2.len() >= 3 && (g1.contains(g2) || g2.contains(g1)) {
                0.50
            } else {
                0.0
            };

            if pair_score > best_score {
                best_score = pair_score;
                best_j = Some(j);
            }
        }

        if let Some(j) = best_j {
            used2[j] = true;
            total_match += best_score;
        }
    }

    let denom = genres1.len().max(genres2.len()) as f32;
    let avg_sim = total_match / denom;
    if avg_sim > 0.0 && (genres1.len() > 1 || genres2.len() > 1) {
        (avg_sim * PARTIAL_GENRE_BOOST_FACTOR).clamp(0.0, 1.0)
    } else {
        avg_sim.clamp(0.0, 1.0)
    }
}

fn calculate_year_score(t1: &TrackRecord, t2: &TrackRecord) -> f32 {
    match (t1.year, t2.year) {
        (Some(y1), Some(y2)) if (1900..=2100).contains(&y1) && (1900..=2100).contains(&y2) => {
            let diff = (y1 - y2).abs();
            if diff <= 2 {
                1.0
            } else if diff <= 5 {
                0.70
            } else if diff <= 10 {
                0.40
            } else if diff <= 20 {
                0.15
            } else {
                0.0
            }
        }
        _ => 0.30,
    }
}

/// Precision-first similarity score in [0.0 .. 1.0].
pub fn calculate_track_similarity(
    t1: &TrackRecord,
    t2: &TrackRecord,
    precision: u32,
    lang_filter_mode: &str,
) -> f32 {
    if t1.filepath == t2.filepath {
        return 0.0;
    }

    let prec = precision.clamp(0, 40);

    // 1. Language Filter (script-based: Cyrillic vs Latin)
    let s1 = detect_script(t1);
    let s2 = detect_script(t2);
    let script_mismatch =
        (s1 == ScriptKind::Cyrillic && s2 == ScriptKind::Latin)
            || (s1 == ScriptKind::Latin && s2 == ScriptKind::Cyrillic);

    let lang_penalty = if script_mismatch {
        match lang_filter_mode {
            "exclude" => return 0.0,
            "penalty" => PENALTY_LANGUAGE,
            _ => 0.0,
        }
    } else {
        0.0
    };

    // 2. Genre Score (35%)
    let genre_score = calculate_genre_score(t1, t2, prec);

    // 3. 6D Acoustic Similarity (58%) with dynamic tolerances & zero-kill gate
    let t1_analyzed = t1.tempo > 0.0 && t1.energy > 0.0;
    let t2_analyzed = t2.tempo > 0.0 && t2.energy > 0.0;

    let audio_score = if t1_analyzed && t2_analyzed {
        let tol = get_dim_tolerance(prec);

        // Octave-symmetric BPM matching (1x, 2x, 0.5x) normalized onto [TEMPO_MIN..TEMPO_MAX]
        let bpm_span = TEMPO_MAX - TEMPO_MIN;
        let nt1 = norm_range(t1.tempo, TEMPO_MIN, TEMPO_MAX);
        let nt2 = norm_range(t2.tempo, TEMPO_MIN, TEMPO_MAX);
        let ne1 = norm_range(t1.energy, ENERGY_MIN, ENERGY_MAX);
        let ne2 = norm_range(t2.energy, ENERGY_MIN, ENERGY_MAX);
        let nm1 = norm_range(t1.mood, MOOD_MIN, MOOD_MAX);
        let nm2 = norm_range(t2.mood, MOOD_MIN, MOOD_MAX);
        let nz1 = t1.zcr.clamp(0.0, 1.0);
        let nz2 = t2.zcr.clamp(0.0, 1.0);
        let nf1 = norm_range(t1.spectral_flux, FLUX_MIN, FLUX_MAX);
        let nf2 = norm_range(t2.spectral_flux, FLUX_MIN, FLUX_MAX);
        let nh1 = norm_range(t1.hpss_ratio, HPSS_NORM_MIN, HPSS_NORM_MAX);
        let nh2 = norm_range(t2.hpss_ratio, HPSS_NORM_MIN, HPSS_NORM_MAX);

        let err_double = (t1.tempo - 2.0 * t2.tempo).abs() / (2.0 * bpm_span);
        let err_half = (2.0 * t1.tempo - t2.tempo).abs() / (2.0 * bpm_span);

        // Zero-kill gate at strict precision (> 20), relaxed to minimum 16% (ZERO_KILL_TOL_FLOOR)
        // so minor single-axis timbre/HPSS variations do not discard otherwise close tracks.
        if prec > 20 {
            let zk_tol = tol.max(ZERO_KILL_TOL_FLOOR);
            let min_tempo_err = (nt1 - nt2).abs().min(err_double).min(err_half);
            if min_tempo_err >= zk_tol
                || (ne1 - ne2).abs() >= zk_tol
                || (nm1 - nm2).abs() >= zk_tol
                || (nz1 - nz2).abs() >= zk_tol
                || (nf1 - nf2).abs() >= zk_tol
                || (nh1 - nh2).abs() >= zk_tol
            {
                return 0.0;
            }
        }

        let sim_direct = dim_similarity(nt1, nt2, tol);
        let sim_double = if err_double < tol {
            0.85 * (1.0 - err_double / tol)
        } else {
            0.0
        };
        let sim_half = if err_half < tol {
            0.85 * (1.0 - err_half / tol)
        } else {
            0.0
        };
        let s_tempo = sim_direct.max(sim_double).max(sim_half);

        let s_energy = dim_similarity(ne1, ne2, tol);
        let s_mood = dim_similarity(nm1, nm2, tol);
        let s_zcr = dim_similarity(nz1, nz2, tol);
        let s_flux = dim_similarity(nf1, nf2, tol);
        let s_hpss = dim_similarity(nh1, nh2, tol);

        (AUDIO_WEIGHT_TEMPO * s_tempo
            + AUDIO_WEIGHT_ENERGY * s_energy
            + AUDIO_WEIGHT_FLUX * s_flux
            + AUDIO_WEIGHT_MOOD * s_mood
            + AUDIO_WEIGHT_HPSS * s_hpss
            + AUDIO_WEIGHT_ZCR * s_zcr)
            / AUDIO_WEIGHT_SUM
    } else if prec >= 15 {
        // Precision > quantity: unanalyzed tracks are excluded once precision is moderate/strict
        return 0.0;
    } else {
        0.40
    };

    // 4. Year Affinity (7%)
    let year_score = calculate_year_score(t1, t2);

    // 5. Same-Artist Discovery Penalty (prevents playlist flooding with tracks from the same album)
    let artist_penalty = if has_shared_artist(&t1.artist, &t2.artist) {
        PENALTY_ARTIST
    } else {
        0.0
    };

    let total = GENRE_WEIGHT * genre_score + AUDIO_WEIGHT * audio_score + YEAR_WEIGHT * year_score
        - artist_penalty
        - lang_penalty;

    total.clamp(0.0, 1.0)
}

/// Find similar tracks in library with strict precision-first threshold and artist diversity limit.
pub fn find_similar_tracks(
    target: &TrackRecord,
    pool: &[TrackRecord],
    limit: usize,
    precision: u32,
    lang_filter_mode: &str,
) -> Vec<TrackRecord> {
    let prec = precision.clamp(0, 40);
    // Slightly relaxed threshold scaling (~+20% more bordering matches): 0.42 (prec=0) -> 0.535 (prec=20) -> 0.65 (prec=40)
    let base_threshold = 0.42 + (prec as f32 / 40.0) * 0.23;

    let collect_ranked = |threshold: f32| -> Vec<(f32, TrackRecord)> {
        let mut list = Vec::new();
        for track in pool {
            if track.filepath == target.filepath {
                continue;
            }
            let score = calculate_track_similarity(target, track, prec, lang_filter_mode);
            if score >= threshold {
                list.push((score, track.clone()));
            }
        }
        list.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        list
    };

    let mut ranked = collect_ranked(base_threshold);

    // Precision > quantity: only allow one tiny -0.04 relaxation when precision <= 20 and ZERO results matched
    if ranked.is_empty() && prec <= 20 {
        ranked = collect_ranked((base_threshold - 0.04).max(0.40));
    }

    // Artist diversity filter: cap at most 5 tracks per artist without polluting with low-score tracks
    let mut selected: Vec<TrackRecord> = Vec::new();
    let mut artist_counts: HashMap<String, usize> = HashMap::new();
    let max_per_artist = 5usize;

    for (_score, track) in ranked {
        if selected.len() >= limit {
            break;
        }
        let artist_key = track.artist.trim().to_lowercase();
        let count = artist_counts.entry(artist_key.clone()).or_insert(0);
        if *count < max_per_artist || artist_key.is_empty() {
            *count += 1;
            selected.push(track);
        }
    }

    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_track(
        filepath: &str,
        artist: &str,
        title: &str,
        genre: &str,
        year: Option<i32>,
        tempo: f32,
        energy: f32,
    ) -> TrackRecord {
        TrackRecord {
            filepath: filepath.to_string(),
            mtime: 0,
            size: 1024,
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Test Album".to_string(),
            duration: 210.0,
            genre: genre.to_string(),
            is_lossless: false,
            play_count: 0,
            is_favorite: false,
            year,
            track_number: None,
            comment: None,
            bitrate: Some(320),
            sample_rate: Some(44100),
            cover_hash: None,
            tempo,
            energy,
            mood: 0.45,
            zcr: 0.25,
            spectral_flux: 45.0,
            hpss_ratio: 0.78,
            loudness_lufs: Some(-14.0),
            peak_amplitude: Some(0.95),
            date_added: 0,
        }
    }

    #[test]
    fn genre_db_handles_case_and_hyphens() {
        let db = get_genre_db();
        assert_eq!(db.normalize_genre("Hard Rock"), "hard rock");
        assert_eq!(db.normalize_genre("hard-rock"), "hard rock");
        assert_eq!(db.normalize_genre("  POP ROCK "), "pop rock");
        assert_eq!(db.normalize_genre("Edmgenre"), "edm");
        assert_eq!(db.normalize_genre("DnB"), "drum & bass");
        assert!(db.genre_groups.contains_key("hard rock"));
        assert!(db.genre_groups.contains_key("pop rock"));
        assert!(db.genre_groups.contains_key("club"));
        assert!(db.genre_groups.contains_key("melodic house"));
    }

    #[test]
    fn genre_scoring_prevents_double_counting() {
        let t1 = make_track("a.mp3", "A", "One", "Rock; Metal", Some(2010), 120.0, 0.7);
        let t2 = make_track("b.mp3", "B", "Two", "Rock", Some(2010), 120.0, 0.7);
        let score = calculate_genre_score(&t1, &t2, 20);
        // Should match 1 of 2 (0.5 * 1.15 = 0.575), NOT match both Rock and Metal against Rock
        assert!((score - 0.575).abs() < 0.02, "unexpected genre score: {}", score);
    }

    #[test]
    fn precision_zero_kill_rejects_single_dimension_mismatch() {
        let t1 = make_track("a.mp3", "Artist 1", "Song A", "Synthpop", Some(2020), 122.0, 0.65);
        let mut t2 = make_track("b.mp3", "Artist 2", "Song B", "Synthpop", Some(2020), 122.0, 0.65);
        t2.mood = 0.90; // delta = 0.45 -> strictly outside strict tolerance 0.09..0.135

        let loose_score = calculate_track_similarity(&t1, &t2, 10, "off");
        let strict_score = calculate_track_similarity(&t1, &t2, 30, "off");
        assert!(loose_score > 0.5, "loose precision should tolerate minor mood shift: {}", loose_score);
        assert_eq!(strict_score, 0.0, "precision > 20 must zero-kill failed mood dimension");

        // At delta=0.12 (< 0.16 ZERO_KILL_TOL_FLOOR), zero-kill should NOT immediately drop the track at prec=40
        let mut t3 = make_track("c.mp3", "Artist 3", "Song C", "Synthpop", Some(2020), 122.0, 0.65);
        t3.mood = 0.57;
        let soft_zk_score = calculate_track_similarity(&t1, &t3, 40, "off");
        assert!(
            soft_zk_score > 0.70,
            "modest 0.12 diff must survive relaxed 0.16 zero-kill gate: {}",
            soft_zk_score
        );
    }

    #[test]
    fn octave_tempo_matching_is_symmetric() {
        let t1 = make_track("a.mp3", "A", "Slow", "Drum & Bass", Some(2021), 87.0, 0.8);
        let t2 = make_track("b.mp3", "B", "Fast", "Drum & Bass", Some(2021), 174.0, 0.8);
        let s12 = calculate_track_similarity(&t1, &t2, 20, "off");
        let s21 = calculate_track_similarity(&t2, &t1, 20, "off");
        assert!(s12 > 0.85, "octave tempo match should score high: {}", s12);
        assert!((s12 - s21).abs() < 1e-4, "similarity must be symmetric: {} vs {}", s12, s21);
    }

    #[test]
    fn language_filter_modes_and_artist_penalty() {
        let en = make_track("en.mp3", "Artist A", "Midnight City", "Synthwave", Some(2015), 110.0, 0.6);
        let ru = make_track("ru.mp3", "Артист Б", "Ночной Город", "Synthwave", Some(2015), 110.0, 0.6);
        let en_same_artist =
            make_track("en2.mp3", "Artist A", "Neon Drive", "Synthwave", Some(2015), 110.0, 0.6);
        let en_other_artist =
            make_track("en3.mp3", "Artist C", "Neon Drive", "Synthwave", Some(2015), 110.0, 0.6);

        let off_score = calculate_track_similarity(&en, &ru, 20, "off");
        let pen_score = calculate_track_similarity(&en, &ru, 20, "penalty");
        let exc_score = calculate_track_similarity(&en, &ru, 20, "exclude");

        assert!(off_score > 0.90);
        assert!((off_score - pen_score - PENALTY_LANGUAGE).abs() < 0.02);
        assert_eq!(exc_score, 0.0);

        let same_artist_score = calculate_track_similarity(&en, &en_same_artist, 20, "off");
        let other_artist_score = calculate_track_similarity(&en, &en_other_artist, 20, "off");
        assert!(
            other_artist_score > same_artist_score,
            "different artist discovery should outrank same artist ({} vs {})",
            other_artist_score,
            same_artist_score
        );
    }

    #[test]
    fn find_similar_rejects_mismatched_tracks_instead_of_garbage_fallback() {
        let target = make_track("t.mp3", "Target", "Pulse", "Techno", Some(2022), 132.0, 0.85);
        let good = make_track("g.mp3", "Good", "Drive", "Techno", Some(2021), 130.0, 0.82);
        let mut bad = make_track("bad.mp3", "Bad", "Lullaby", "Classical", Some(1975), 62.0, 0.12);
        bad.mood = 0.05;
        bad.spectral_flux = 5.0;

        let res = find_similar_tracks(&target, &[target.clone(), good.clone(), bad], 50, 20, "off");
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].filepath, "g.mp3");
    }

    #[test]
    fn loudness_meter_measures_lufs_delta_peak_and_gates_silence() {
        let sr = 48000u32;
        let freq = 1000.0f32;
        let total_samples = sr as usize * 2; // 2 seconds

        // Reference loud stereo 1 kHz sine at amplitude 0.5
        let mut loud = LoudnessMeter::new(sr);
        // Quiet stereo 1 kHz sine at amplitude 0.05 (-20 dB relative to 0.5)
        let mut quiet = LoudnessMeter::new(sr);
        // Mixed: 3s of pure silence followed by 1s of loud signal (ungated would drop by ~6 LU)
        let mut gated = LoudnessMeter::new(sr);

        for i in 0..total_samples {
            let phase = 2.0 * std::f32::consts::PI * freq * (i as f32 / sr as f32);
            let s_loud = 0.5 * phase.sin();
            let s_quiet = 0.05 * phase.sin();
            loud.push_stereo(s_loud, s_loud);
            quiet.push_stereo(s_quiet, s_quiet);
        }
        for i in 0..(sr as usize * 4) {
            if i < sr as usize * 3 {
                gated.push_stereo(0.0, 0.0);
            } else {
                let phase = 2.0 * std::f32::consts::PI * freq * (i as f32 / sr as f32);
                let s_loud = 0.5 * phase.sin();
                gated.push_stereo(s_loud, s_loud);
            }
        }

        let (loud_lufs, loud_peak) = loud.finalize();
        let (quiet_lufs, quiet_peak) = quiet.finalize();
        let (gated_lufs, _) = gated.finalize();

        assert!((loud_peak - 0.5).abs() < 0.002);
        assert!((quiet_peak - 0.05).abs() < 0.001);

        let delta = loud_lufs - quiet_lufs;
        assert!(
            (delta - 20.0).abs() < 0.2,
            "expected ~20 LU difference between 0.5 and 0.05 amplitude, got {} ({} vs {})",
            delta,
            loud_lufs,
            quiet_lufs
        );

        // Leading 3s silence must be excluded by BS.1770 gating instead of dropping by -6 LU
        assert!(
            (loud_lufs - gated_lufs).abs() < 1.0,
            "gating should exclude silence blocks: loud={} gated={}",
            loud_lufs,
            gated_lufs
        );

        // Pure digital silence stays at -70 LUFS floor with 0 peak
        let mut silence = LoudnessMeter::new(sr);
        for _ in 0..sr {
            silence.push_stereo(0.0, 0.0);
        }
        let (sil_lufs, sil_peak) = silence.finalize();
        assert_eq!(sil_lufs, -70.0);
        assert_eq!(sil_peak, 0.0);
    }

    #[test]
    fn db_migrates_existing_table_and_persists_loudness() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        // Simulate legacy schema before loudness_lufs / peak_amplitude existed
        conn.execute_batch(
            r#"
            CREATE TABLE tracks (
                filepath TEXT PRIMARY KEY,
                mtime INTEGER NOT NULL,
                size INTEGER NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                duration REAL NOT NULL,
                genre TEXT NOT NULL,
                is_lossless INTEGER NOT NULL DEFAULT 0,
                play_count INTEGER NOT NULL DEFAULT 0,
                is_favorite INTEGER NOT NULL DEFAULT 0,
                year INTEGER,
                track_number INTEGER,
                comment TEXT,
                bitrate INTEGER,
                sample_rate INTEGER,
                cover_hash TEXT,
                tempo REAL DEFAULT 0.0,
                energy REAL DEFAULT 0.0,
                mood REAL DEFAULT 0.0,
                zcr REAL DEFAULT 0.0,
                spectral_flux REAL DEFAULT 0.0,
                hpss_ratio REAL DEFAULT 0.0,
                date_added INTEGER NOT NULL
            );
            INSERT INTO tracks (filepath, mtime, size, title, artist, album, duration, genre, tempo, energy, date_added)
            VALUES ('legacy.mp3', 1, 100, 'Song', 'Artist', 'Album', 180.0, 'Rock', 120.0, 0.7, 1);
            "#,
        )
        .unwrap();

        crate::db::schema::init_schema(&conn).unwrap();

        // Already-analyzed legacy track without loudness_lufs must be queued for loudness backfill
        let pending = crate::db::queries::get_unanalyzed_track_paths(&conn, 10).unwrap();
        assert_eq!(pending, vec!["legacy.mp3".to_string()]);

        let feats = AudioFeatures {
            tempo: 120.0,
            energy: 0.7,
            mood: 0.5,
            zcr: 0.1,
            spectral_flux: 20.0,
            hpss_ratio: 0.75,
            loudness_lufs: Some(-18.4),
            peak_amplitude: Some(0.42),
        };
        crate::db::queries::update_track_analysis(&conn, "legacy.mp3", &feats).unwrap();

        let pending_after = crate::db::queries::get_unanalyzed_track_paths(&conn, 10).unwrap();
        assert!(pending_after.is_empty());

        let loaded = crate::db::queries::get_track_by_filepath(&conn, "legacy.mp3")
            .unwrap()
            .unwrap();
        assert!((loaded.loudness_lufs.unwrap() - (-18.4)).abs() < 1e-4);
        assert!((loaded.peak_amplitude.unwrap() - 0.42).abs() < 1e-4);
    }

    #[test]
    fn compute_loudness_gain_levels_and_damps_large_boosts() {
        // Unanalyzed / sentinel / silence -> unity 1.0
        assert_eq!(compute_loudness_gain(None, None), 1.0);
        assert_eq!(compute_loudness_gain(Some(-100.0), Some(0.0)), 1.0);
        assert_eq!(compute_loudness_gain(Some(-70.0), Some(0.0)), 1.0);

        // Within ±2.0 LU deadband (-16.0 .. -12.0 LUFS) -> untouched 1.0
        assert_eq!(compute_loudness_gain(Some(-12.0), Some(0.95)), 1.0);
        assert_eq!(compute_loudness_gain(Some(-14.0), Some(0.85)), 1.0);
        assert_eq!(compute_loudness_gain(Some(-15.5), Some(0.75)), 1.0);
        assert_eq!(compute_loudness_gain(Some(-16.0), Some(0.80)), 1.0);

        // Loud track (-8.0 LUFS vs -14.0 target => -6 dB => ~0.501)
        let loud_gain = compute_loudness_gain(Some(-8.0), Some(1.0));
        assert!((loud_gain - 0.5012).abs() < 0.01, "loud_gain={}", loud_gain);

        // Noticeably quiet track outside deadband (-16.5 LUFS, diff +2.5 dB <= 3 dB, no 10% damping)
        let mod_gain = compute_loudness_gain(Some(-16.5), Some(0.60));
        let expected_mod = 10.0_f32.powf(2.5 / 20.0);
        assert!((mod_gain - expected_mod).abs() < 0.005, "mod_gain={}", mod_gain);

        // Very quiet track (-24.0 LUFS, diff +10 dB > 3 dB => 10% boost reduction => +9.0 dB => ~2.818)
        let quiet_gain = compute_loudness_gain(Some(-24.0), Some(0.25));
        let expected_damped = 10.0_f32.powf((10.0 * 0.90) / 20.0);
        assert!((quiet_gain - expected_damped).abs() < 0.01, "quiet_gain={}", quiet_gain);

        // Peak protection clamps boost to 1.50 / peak for All mode
        let peak_capped = compute_loudness_gain(Some(-24.0), Some(0.95));
        assert!((peak_capped - (1.50 / 0.95)).abs() < 0.005, "peak_capped={}", peak_capped);

        // QuietOnly targets -10.5 LUFS (raising -15.5 LUFS track even with peak 0.85, leaving loud -9 LUFS at 1.0)
        assert_eq!(compute_quiet_only_loudness_gain(Some(-9.0), Some(1.0)), 1.0);
        assert_eq!(compute_quiet_only_loudness_gain(Some(-11.8), Some(0.9)), 1.0);
        let q_gain = compute_quiet_only_loudness_gain(Some(-15.5), Some(0.85));
        let expected_q = 10.0_f32.powf((5.0 * 0.90) / 20.0); // +4.5 dB => ~1.679 (< 1.90/0.85 = 2.235)
        assert!((q_gain - expected_q).abs() < 0.01, "q_gain={}", q_gain);
    }
}
