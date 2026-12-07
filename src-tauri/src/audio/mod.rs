pub mod decoder;
pub mod dsp;
pub mod player;
pub mod types;
pub mod visualizer;

pub use decoder::AudioDecoder;
pub use dsp::{Equalizer, EqualizerConfig, EqPreset, Crossfader, CrossfadeConfig};
pub use player::AudioPlayer;
pub use types::{
    AudioCommand, AudioOutputDeviceInfo, LoudnessNormalizationMode, PlaybackState, PlaybackStatus,
};
pub use visualizer::{spawn_visualizer_worker, VisualizerFrame, VisualizerTap};
