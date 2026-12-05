//! types.rs — Audio Engine Core Types & Data Structures

use serde::{Deserialize, Serialize};
use super::decoder::AudioDecoder;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioOutputDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoudnessNormalizationMode {
    Off,
    All,
    QuietOnly,
    LoudOnly,
}

impl Default for LoudnessNormalizationMode {
    fn default() -> Self {
        Self::All
    }
}

impl LoudnessNormalizationMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Off,
            1 => Self::All,
            2 => Self::QuietOnly,
            3 => Self::LoudOnly,
            _ => Self::All,
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::All => 1,
            Self::QuietOnly => 2,
            Self::LoudOnly => 3,
        }
    }

    pub fn from_setting_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "disabled" => Self::Off,
            "quiet_only" | "quiet" => Self::QuietOnly,
            "loud_only" | "loud" => Self::LoudOnly,
            _ => Self::All,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::All => "all",
            Self::QuietOnly => "quiet_only",
            Self::LoudOnly => "loud_only",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlaybackStatus {
    pub state: PlaybackState,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub volume: f32, // 0.0 - 1.0
    pub crossfade_duration: f32,
    pub fade_duration: f32,
    pub eq_enabled: bool,
    pub eq_gains: [f32; 10],
    pub loudness_normalization_enabled: bool,
    pub loudness_normalization_mode: LoudnessNormalizationMode,
    pub is_track_ended: bool,
    pub track_end_seq: u64,
    pub active_filepath: Option<String>,
}

pub enum AudioCommand {
    PlayPrepared {
        path: String,
        decoder: Box<AudioDecoder>,
        start_ms: u64,
        duration_ms: u64,
        is_auto_advance: bool,
        loudness_gain: f32,
        loudness_gain_quiet: f32,
    },
    Play {
        path: String,
        start_ms: u64,
        expected_duration_ms: Option<u64>,
        is_auto_advance: bool,
        loudness_gain: f32,
        loudness_gain_quiet: f32,
    },
    Pause,
    Resume,
    Stop,
    Seek(u64),
    SetVolume(f32),
    SetCrossfadeDuration(f32),
    SetFadeDuration(f32),
    SetEqualizerGains([f32; 10]),
    SetEqualizerEnabled(bool),
    SetLoudnessNormalizationMode(LoudnessNormalizationMode),
}

impl std::fmt::Debug for AudioCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioCommand::PlayPrepared { path, start_ms, duration_ms, is_auto_advance, loudness_gain, loudness_gain_quiet, .. } => {
                f.debug_struct("PlayPrepared")
                    .field("path", path)
                    .field("start_ms", start_ms)
                    .field("duration_ms", duration_ms)
                    .field("is_auto_advance", is_auto_advance)
                    .field("loudness_gain", loudness_gain)
                    .field("loudness_gain_quiet", loudness_gain_quiet)
                    .finish()
            }
            AudioCommand::Play { path, start_ms, expected_duration_ms, is_auto_advance, loudness_gain, loudness_gain_quiet } => {
                f.debug_struct("Play")
                    .field("path", path)
                    .field("start_ms", start_ms)
                    .field("expected_duration_ms", expected_duration_ms)
                    .field("is_auto_advance", is_auto_advance)
                    .field("loudness_gain", loudness_gain)
                    .field("loudness_gain_quiet", loudness_gain_quiet)
                    .finish()
            }
            AudioCommand::Pause => write!(f, "Pause"),
            AudioCommand::Resume => write!(f, "Resume"),
            AudioCommand::Stop => write!(f, "Stop"),
            AudioCommand::Seek(ms) => write!(f, "Seek({})", ms),
            AudioCommand::SetVolume(v) => write!(f, "SetVolume({})", v),
            AudioCommand::SetCrossfadeDuration(d) => write!(f, "SetCrossfadeDuration({})", d),
            AudioCommand::SetFadeDuration(d) => write!(f, "SetFadeDuration({})", d),
            AudioCommand::SetEqualizerGains(g) => write!(f, "SetEqualizerGains({:?})", g),
            AudioCommand::SetEqualizerEnabled(e) => write!(f, "SetEqualizerEnabled({})", e),
            AudioCommand::SetLoudnessNormalizationMode(m) => {
                write!(f, "SetLoudnessNormalizationMode({:?})", m)
            }
        }
    }
}
