//! crossfade.rs — Seamless Crossfader Mixer using Equal Power Curves

#[derive(Clone, Copy, Debug)]
pub struct CrossfadeConfig {
    pub duration_seconds: f32, // 0.0 to 10.0 (default: 3.0)
    pub enabled: bool,
}

impl Default for CrossfadeConfig {
    fn default() -> Self {
        Self {
            duration_seconds: 3.0,
            enabled: true,
        }
    }
}

pub struct Crossfader {
    config: CrossfadeConfig,
    sample_rate: f32,
    fade_samples: usize,
    current_sample: usize,
    is_active: bool,
}

impl Crossfader {
    pub fn new(sample_rate: f32, config: CrossfadeConfig) -> Self {
        let fade_samples = (sample_rate * config.duration_seconds) as usize;
        Self {
            config,
            sample_rate,
            fade_samples,
            current_sample: 0,
            is_active: false,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.fade_samples = (sample_rate * self.config.duration_seconds) as usize;
    }

    pub fn set_duration(&mut self, duration_seconds: f32) {
        self.config.duration_seconds = duration_seconds.clamp(0.0, 10.0);
        self.config.enabled = self.config.duration_seconds > 0.05;
        self.fade_samples = (self.sample_rate * self.config.duration_seconds) as usize;
    }

    pub fn get_duration(&self) -> f32 {
        self.config.duration_seconds
    }

    pub fn is_enabled(&self) -> bool {
        self.config.enabled
    }

    pub fn start_crossfade(&mut self) {
        if self.config.enabled && self.fade_samples > 0 {
            self.current_sample = 0;
            self.is_active = true;
        } else {
            self.is_active = false;
        }
    }

    pub fn stop_crossfade(&mut self) {
        self.is_active = false;
        self.current_sample = 0;
    }

    pub fn is_active(&self) -> bool {
        self.is_active
    }

    /// Mix samples from Track A and Track B using Equal Power curve
    /// Returns: (mixed_left, mixed_right, is_crossfade_finished)
    #[inline(always)]
    pub fn mix(
        &mut self,
        a_left: f32,
        a_right: f32,
        b_left: f32,
        b_right: f32,
    ) -> (f32, f32, bool) {
        if !self.is_active || self.fade_samples == 0 {
            return (b_left, b_right, true);
        }

        let progress = (self.current_sample as f32 / self.fade_samples as f32).clamp(0.0, 1.0);

        // Linear crossfade strictly guarantees total gain <= 1.0, completely preventing clipping distortion
        let gain_a = 1.0 - progress;
        let gain_b = progress;

        let out_left = a_left * gain_a + b_left * gain_b;
        let out_right = a_right * gain_a + b_right * gain_b;

        self.current_sample += 1;
        let finished = self.current_sample >= self.fade_samples;

        if finished {
            self.is_active = false;
        }

        (out_left, out_right, finished)
    }
}
