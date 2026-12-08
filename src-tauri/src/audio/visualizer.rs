//! visualizer.rs — Lock-free real-time audio tap and RustFFT spectrum/beat analyzer

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use rustfft::{num_complex::Complex, Fft, FftPlanner};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::player::AudioPlayer;
use super::types::PlaybackState;

const VIS_RING_SIZE: usize = 4096; // Power of 2 for bitmask indexing
const FFT_SIZE: usize = 2048;
const NUM_BANDS: usize = 48;

#[derive(Clone, Debug, Serialize)]
pub struct VisualizerFrame {
    pub bands: Vec<f32>,
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    pub rms: f32,
    pub beat: f32,
    pub playing: bool,
}

impl VisualizerFrame {
    pub fn zero(playing: bool) -> Self {
        Self {
            bands: vec![0.0; NUM_BANDS],
            bass: 0.0,
            mid: 0.0,
            high: 0.0,
            rms: 0.0,
            beat: 0.0,
            playing,
        }
    }
}

/// Lock-free single-producer / single-consumer ring buffer for real-time audio callback.
pub struct VisualizerTap {
    active: AtomicBool,
    sample_rate: AtomicU32,
    write_pos: AtomicUsize,
    samples: Vec<AtomicU32>,
    worker_thread: Mutex<Option<thread::Thread>>,
}

impl VisualizerTap {
    pub fn new(initial_sample_rate: u32) -> Self {
        let mut samples = Vec::with_capacity(VIS_RING_SIZE);
        for _ in 0..VIS_RING_SIZE {
            samples.push(AtomicU32::new(0.0f32.to_bits()));
        }
        Self {
            active: AtomicBool::new(false),
            sample_rate: AtomicU32::new(initial_sample_rate.max(8000)),
            write_pos: AtomicUsize::new(0),
            samples,
            worker_thread: Mutex::new(None),
        }
    }

    pub fn set_worker_thread(&self, handle: thread::Thread) {
        *self.worker_thread.lock() = Some(handle);
    }

    pub fn set_active(&self, active: bool) {
        let prev = self.active.swap(active, Ordering::SeqCst);
        if active && !prev {
            if let Some(t) = self.worker_thread.lock().as_ref() {
                t.unpark();
            }
        }
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set_sample_rate(&self, sr: u32) {
        if sr >= 8000 {
            self.sample_rate.store(sr, Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn push_sample(&self, sample: f32) {
        let pos = self.write_pos.load(Ordering::Relaxed);
        let idx = pos & (VIS_RING_SIZE - 1);
        let clean = if sample.is_finite() { sample } else { 0.0 };
        self.samples[idx].store(clean.to_bits(), Ordering::Relaxed);
        self.write_pos.store(pos.wrapping_add(1), Ordering::Release);
    }

    pub fn read_latest_window(&self, out: &mut [f32]) -> u32 {
        let len = out.len().min(VIS_RING_SIZE);
        let end = self.write_pos.load(Ordering::Acquire);
        let start = end.wrapping_sub(len);
        for (i, slot) in out.iter_mut().take(len).enumerate() {
            let idx = start.wrapping_add(i) & (VIS_RING_SIZE - 1);
            *slot = f32::from_bits(self.samples[idx].load(Ordering::Relaxed));
        }
        self.sample_rate.load(Ordering::Relaxed)
    }
}

struct VisualizerAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    hann: Vec<f32>,
    time_buf: Vec<f32>,
    fft_buf: Vec<Complex<f32>>,
    smoothed_bands: [f32; NUM_BANDS],
    prev_mapped: [f32; NUM_BANDS],
    agc_peak: f32,
    bass_avg: f32,
    flux_avg: f32,
    beat_level: f32,
    beat_cooldown: u8,
}

impl VisualizerAnalyzer {
    fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let hann = (0..FFT_SIZE)
            .map(|i| {
                let x = (std::f32::consts::PI * 2.0 * i as f32) / (FFT_SIZE as f32 - 1.0);
                0.5 * (1.0 - x.cos())
            })
            .collect();
        Self {
            fft,
            hann,
            time_buf: vec![0.0; FFT_SIZE],
            fft_buf: vec![Complex { re: 0.0, im: 0.0 }; FFT_SIZE],
            smoothed_bands: [0.0; NUM_BANDS],
            prev_mapped: [0.0; NUM_BANDS],
            agc_peak: 0.25,
            bass_avg: 0.05,
            flux_avg: 0.03,
            beat_level: 0.0,
            beat_cooldown: 0,
        }
    }

    fn reset(&mut self) {
        self.smoothed_bands = [0.0; NUM_BANDS];
        self.prev_mapped = [0.0; NUM_BANDS];
        self.agc_peak = 0.25;
        self.bass_avg = 0.05;
        self.flux_avg = 0.03;
        self.beat_level = 0.0;
        self.beat_cooldown = 0;
    }

    fn process(&mut self, tap: &VisualizerTap) -> VisualizerFrame {
        let sample_rate = tap.read_latest_window(&mut self.time_buf) as f32;

        let mut sum_sq = 0.0f32;
        for i in 0..FFT_SIZE {
            let s = self.time_buf[i];
            sum_sq += s * s;
            self.fft_buf[i] = Complex {
                re: s * self.hann[i],
                im: 0.0,
            };
        }
        let rms = (sum_sq / FFT_SIZE as f32).sqrt().clamp(0.0, 1.0);

        self.fft.process(&mut self.fft_buf);

        let half = FFT_SIZE / 2;
        let inv_norm = 2.0 / (FFT_SIZE as f32 * 0.5);
        let bin_hz = sample_rate.max(8000.0) / FFT_SIZE as f32;

        let min_freq = 32.0f32;
        let max_freq = (sample_rate * 0.45).min(15500.0).max(4000.0);
        let ratio = max_freq / min_freq;

        let mut raw_bands = [0.0f32; NUM_BANDS];
        let mut frame_max = 0.0f32;

        for b in 0..NUM_BANDS {
            let t0 = b as f32 / NUM_BANDS as f32;
            let t1 = (b + 1) as f32 / NUM_BANDS as f32;
            let f0 = min_freq * ratio.powf(t0);
            let f1 = min_freq * ratio.powf(t1);

            let mut idx0 = (f0 / bin_hz).floor() as usize;
            let mut idx1 = (f1 / bin_hz).ceil() as usize;
            idx0 = idx0.clamp(1, half - 1);
            idx1 = idx1.clamp(idx0, half - 1);

            let mut energy = 0.0f32;
            let mut count = 0usize;
            for k in idx0..=idx1 {
                let c = self.fft_buf[k];
                let mag = (c.re * c.re + c.im * c.im).sqrt() * inv_norm;
                energy = energy.max(mag);
                count += 1;
            }
            if count == 0 {
                energy = 0.0;
            }

            // Slight perceptual tilt toward mid/highs so highs stay lively
            let tilt = 1.0 + t0 * 1.15;
            let val = energy * tilt;
            raw_bands[b] = val;
            if val > frame_max {
                frame_max = val;
            }
        }

        // Smooth AGC peak tracking so quiet & loud tracks both fill the display nicely
        if frame_max > self.agc_peak {
            self.agc_peak = self.agc_peak * 0.72 + frame_max * 0.28;
        } else {
            self.agc_peak = (self.agc_peak * 0.994).max(0.08);
        }

        let mut out_bands = Vec::with_capacity(NUM_BANDS);
        let mut weighted_flux = 0.0f32;
        for b in 0..NUM_BANDS {
            let norm = (raw_bands[b] / self.agc_peak.max(1e-4)).clamp(0.0, 1.5);
            // Log-compressed curve for natural visual dynamics
            let db = 20.0 * (norm + 1e-4).log10();
            let mapped = ((db + 42.0) / 42.0).clamp(0.0, 1.0).powf(0.9);

            let diff = (mapped - self.prev_mapped[b]).max(0.0);
            let weight = if b < 12 {
                1.35
            } else if b < 32 {
                1.0
            } else {
                0.7
            };
            weighted_flux += diff * weight;
            self.prev_mapped[b] = mapped;

            // Fast attack, smooth release
            let prev = self.smoothed_bands[b];
            let next = if mapped > prev {
                prev * 0.25 + mapped * 0.75
            } else {
                prev * 0.72 + mapped * 0.28
            };
            self.smoothed_bands[b] = next;
            out_bands.push(next);
        }

        let bass = out_bands[0..10].iter().sum::<f32>() / 10.0;
        let mid = out_bands[10..30].iter().sum::<f32>() / 20.0;
        let high = out_bands[30..NUM_BANDS].iter().sum::<f32>() / (NUM_BANDS - 30) as f32;

        // Multi-band spectral flux + bass onset detector (responsive on both verses and drops)
        if self.beat_cooldown > 0 {
            self.beat_cooldown -= 1;
        }
        let flux = weighted_flux / NUM_BANDS as f32;
        let bass_delta = (bass - self.bass_avg).max(0.0);
        self.bass_avg = self.bass_avg * 0.90 + bass * 0.10;
        let onset = flux * 2.6 + bass_delta * 2.2;
        self.flux_avg = self.flux_avg * 0.90 + onset * 0.10;

        if onset > self.flux_avg * 1.18 + 0.015 && self.beat_cooldown == 0 {
            let strength = ((onset - self.flux_avg) * 6.5).clamp(0.45, 1.0);
            self.beat_level = self.beat_level.max(strength);
            self.beat_cooldown = 3;
        } else {
            self.beat_level *= 0.84;
        }

        VisualizerFrame {
            bands: out_bands,
            bass,
            mid,
            high,
            rms: (rms * 3.0).clamp(0.0, 1.0),
            beat: self.beat_level,
            playing: true,
        }
    }
}

pub fn spawn_visualizer_worker(app: AppHandle, player: Arc<AudioPlayer>) {
    let tap = player.visualizer_tap();
    let _ = thread::Builder::new()
        .name("sonicflame-visualizer-fft".into())
        .spawn(move || {
            tap.set_worker_thread(thread::current());
            let mut analyzer = VisualizerAnalyzer::new();
            let mut was_playing = false;

            loop {
                if !tap.is_active() {
                    if was_playing {
                        was_playing = false;
                        analyzer.reset();
                        let _ = app.emit("visualizer-frame", VisualizerFrame::zero(false));
                    }
                    thread::park_timeout(Duration::from_millis(180));
                    continue;
                }

                let is_playing = player.get_status().state == PlaybackState::Playing;
                if is_playing {
                    was_playing = true;
                    let frame = analyzer.process(&tap);
                    let _ = app.emit("visualizer-frame", &frame);
                    thread::sleep(Duration::from_millis(18));
                } else {
                    if was_playing {
                        was_playing = false;
                        analyzer.reset();
                        let _ = app.emit("visualizer-frame", VisualizerFrame::zero(false));
                    }
                    thread::sleep(Duration::from_millis(80));
                }
            }
        });
}
