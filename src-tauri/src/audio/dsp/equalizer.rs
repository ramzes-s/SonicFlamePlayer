//! equalizer.rs — 10-Band Graphic/Parametric Equalizer with Genre Auto-Mapping

use super::biquad::{BiquadCoeffs, StereoBiquad};
use serde::{Deserialize, Serialize};

pub const EQ_BAND_FREQUENCIES: [f32; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

pub const EQ_Q_FACTOR: f32 = 1.414; // Constant Q for 1-octave spacing

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EqualizerConfig {
    pub enabled: bool,
    pub gains: [f32; 10], // gain in dB (-12.0 to +12.0)
    pub auto_genre_enabled: bool,
}

impl Default for EqualizerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            gains: [0.0; 10],
            auto_genre_enabled: true,
        }
    }
}

pub struct Equalizer {
    sample_rate: f32,
    filters: Vec<StereoBiquad>,
    gains: [f32; 10],
    enabled: bool,
}

impl Equalizer {
    pub fn new(sample_rate: f32) -> Self {
        let mut filters = Vec::with_capacity(10);
        let gains = [0.0; 10];

        for &freq in &EQ_BAND_FREQUENCIES {
            let coeffs = BiquadCoeffs::peaking_eq(sample_rate, freq, 0.0, EQ_Q_FACTOR);
            filters.push(StereoBiquad::new(coeffs));
        }

        Self {
            sample_rate,
            filters,
            gains,
            enabled: true,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        if (self.sample_rate - sample_rate).abs() > 1.0 {
            self.sample_rate = sample_rate;
            self.update_coefficients();
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_gains(&mut self, gains: [f32; 10]) {
        self.gains = gains;
        self.update_coefficients();
    }

    pub fn get_gains(&self) -> [f32; 10] {
        self.gains
    }

    pub fn set_band_gain(&mut self, band_idx: usize, gain_db: f32) {
        if band_idx < 10 {
            self.gains[band_idx] = gain_db.clamp(-12.0, 12.0);
            let freq = EQ_BAND_FREQUENCIES[band_idx];
            let coeffs = BiquadCoeffs::peaking_eq(self.sample_rate, freq, self.gains[band_idx], EQ_Q_FACTOR);
            self.filters[band_idx].set_coeffs(coeffs);
        }
    }

    fn update_coefficients(&mut self) {
        for (i, &freq) in EQ_BAND_FREQUENCIES.iter().enumerate() {
            let gain = self.gains[i].clamp(-12.0, 12.0);
            let coeffs = BiquadCoeffs::peaking_eq(self.sample_rate, freq, gain, EQ_Q_FACTOR);
            self.filters[i].set_coeffs(coeffs);
        }
    }

    #[inline(always)]
    pub fn process(&mut self, mut left: f32, mut right: f32) -> (f32, f32) {
        if !self.enabled {
            return (left, right);
        }

        for filter in &mut self.filters {
            let (l, r) = filter.process(left, right);
            left = l;
            right = r;
        }

        (left, right)
    }

    pub fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.reset();
        }
    }
}

/// Standard Equalizer Presets
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqPreset {
    Flat,
    Rock,
    Metal,
    Pop,
    Jazz,
    Classical,
    Electronic,
    Acoustic,
    BassBoost,
    Vocal,
}

impl EqPreset {
    pub fn gains(&self) -> [f32; 10] {
        match self {
            EqPreset::Flat => [0.0; 10],
            EqPreset::Rock => [4.5, 3.0, 1.5, 0.0, -1.0, -0.5, 1.5, 3.0, 4.0, 4.5],
            EqPreset::Metal => [5.5, 4.0, 2.0, -0.5, -2.5, -1.0, 2.0, 4.5, 5.5, 6.0],
            EqPreset::Pop => [-1.0, 1.5, 3.5, 4.0, 3.0, 0.0, -1.0, -1.5, 1.0, 2.0],
            EqPreset::Jazz => [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.0],
            EqPreset::Classical => [4.0, 3.0, 2.5, 2.0, -1.0, -1.0, 0.0, 2.0, 3.0, 3.5],
            EqPreset::Electronic => [5.0, 4.5, 2.0, 0.0, -1.5, 2.0, 1.0, 2.0, 4.5, 5.0],
            EqPreset::Acoustic => [3.5, 2.5, 1.5, 1.0, 1.0, 1.5, 2.5, 3.5, 3.0, 2.5],
            EqPreset::BassBoost => [7.0, 6.0, 4.5, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            EqPreset::Vocal => [-2.0, -1.5, -0.5, 2.0, 4.0, 4.5, 3.0, 1.5, 0.0, -1.0],
        }
    }

    /// Match a genre tag to the most suitable preset
    pub fn from_genre(genre_str: &str) -> Option<Self> {
        let lower = genre_str.to_lowercase();
        if lower.contains("metal") || lower.contains("deathcore") || lower.contains("thrash") {
            Some(EqPreset::Metal)
        } else if lower.contains("rock") || lower.contains("punk") || lower.contains("grunge") {
            Some(EqPreset::Rock)
        } else if lower.contains("pop") || lower.contains("dance") {
            Some(EqPreset::Pop)
        } else if lower.contains("jazz") || lower.contains("blues") || lower.contains("soul") {
            Some(EqPreset::Jazz)
        } else if lower.contains("classic") || lower.contains("orchestr") || lower.contains("symphon") {
            Some(EqPreset::Classical)
        } else if lower.contains("electronic") || lower.contains("techno") || lower.contains("house") || lower.contains("edm") || lower.contains("synth") {
            Some(EqPreset::Electronic)
        } else if lower.contains("acoustic") || lower.contains("folk") || lower.contains("country") {
            Some(EqPreset::Acoustic)
        } else if lower.contains("hip-hop") || lower.contains("rap") || lower.contains("trap") || lower.contains("bass") {
            Some(EqPreset::BassBoost)
        } else {
            None
        }
    }
}
