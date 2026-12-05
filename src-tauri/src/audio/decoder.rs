//! decoder.rs — Symphonia-based Multi-Format Audio Decoder with Built-in Resampling

use std::fs::File;
use std::path::Path;
use anyhow::{anyhow, Result};
use lofty::file::AudioFile;
use std::sync::OnceLock;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    CodecParameters, CodecRegistry, Decoder, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_ALAC,
    CODEC_TYPE_FLAC, CODEC_TYPE_MP1, CODEC_TYPE_MP2, CODEC_TYPE_MP3, CODEC_TYPE_NULL,
    CODEC_TYPE_OPUS, CODEC_TYPE_PCM_F32LE, CODEC_TYPE_PCM_S16LE, CODEC_TYPE_PCM_S24LE,
    CODEC_TYPE_PCM_S32LE, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use symphonia_adapter_libopus::OpusDecoder;

/// Global codec registry with standard Symphonia codecs plus Opus support
pub fn get_codec_registry() -> &'static CodecRegistry {
    static REGISTRY: OnceLock<CodecRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_all::<OpusDecoder>();
        registry
    })
}

/// Ensure codec parameters have required fields for decoders (e.g. Opus in MP4 containers)
pub fn sanitize_codec_params(params: &mut CodecParameters) {
    if params.sample_rate == Some(0) {
        params.sample_rate = None;
    }
    if params.codec == CODEC_TYPE_OPUS {
        if params.channels.is_none() && params.channel_layout.is_none() {
            if let Some(ref extra) = params.extra_data {
                if extra.len() >= 10 && &extra[0..8] == b"OpusHead" {
                    let ch_count = extra[9];
                    if ch_count == 1 {
                        params.channels = Some(symphonia::core::audio::Channels::FRONT_CENTRE);
                    } else {
                        params.channels = Some(symphonia::core::audio::Channels::FRONT_LEFT | symphonia::core::audio::Channels::FRONT_RIGHT);
                    }
                }
            }
            // Fallback to stereo if header was absent or channel layout still unset
            if params.channels.is_none() && params.channel_layout.is_none() {
                params.channels = Some(symphonia::core::audio::Channels::FRONT_LEFT | symphonia::core::audio::Channels::FRONT_RIGHT);
            }
        }
        if params.sample_rate.is_none() {
            params.sample_rate = Some(48000);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AudioStreamProperties {
    pub duration_secs: f64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub is_lossless: bool,
    pub codec: &'static str,
}

/// Probe stream properties via Symphonia when tag/container metadata (`lofty`) lacks sample rate or duration.
pub fn probe_audio_properties(path: &Path, file_size: u64) -> Option<AudioStreamProperties> {
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = match symphonia::default::get_probe().format(
        &hint,
        MediaSourceStream::new(Box::new(File::open(path).ok()?), Default::default()),
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) {
        Ok(p) => p,
        Err(_) => symphonia::default::get_probe()
            .format(
                &Hint::new(),
                MediaSourceStream::new(Box::new(File::open(path).ok()?), Default::default()),
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .ok()?,
    };

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)?;

    let track_id = track.id;
    let mut params = track.codec_params.clone();
    sanitize_codec_params(&mut params);

    let mut sample_rate = params.sample_rate.filter(|&r| r > 0);
    if sample_rate.is_none() {
        if let Ok(mut dec) = get_codec_registry().make(&params, &DecoderOptions::default()) {
            for _ in 0..8 {
                let Ok(packet) = format.next_packet() else { break };
                if packet.track_id() != track_id {
                    continue;
                }
                if let Ok(decoded) = dec.decode(&packet) {
                    let sr = decoded.spec().rate;
                    if sr > 0 {
                        sample_rate = Some(sr);
                        break;
                    }
                }
            }
        }
    }

    let duration_secs = match (params.n_frames, params.time_base) {
        (Some(frames), Some(tb)) => {
            let t = tb.calc_time(frames);
            t.seconds as f64 + t.frac
        }
        (Some(frames), None) => match sample_rate {
            Some(sr) if sr > 0 => frames as f64 / sr as f64,
            _ => 0.0,
        },
        _ => 0.0,
    };

    let bitrate_kbps = if duration_secs > 0.5 && file_size > 0 {
        Some((((file_size as f64) * 8.0) / duration_secs / 1000.0).round() as u32)
    } else {
        None
    };

    let codec = match params.codec {
        CODEC_TYPE_FLAC => "flac",
        CODEC_TYPE_ALAC => "alac",
        CODEC_TYPE_MP3 | CODEC_TYPE_MP2 | CODEC_TYPE_MP1 => "mp3",
        CODEC_TYPE_AAC => "mp4",
        CODEC_TYPE_VORBIS | CODEC_TYPE_OPUS => "ogg",
        CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S24LE | CODEC_TYPE_PCM_S32LE | CODEC_TYPE_PCM_F32LE => "wav",
        _ => "audio",
    };

    let is_lossless = params.codec == CODEC_TYPE_FLAC
        || params.codec == CODEC_TYPE_ALAC
        || codec == "wav"
        || params.bits_per_sample.map(|b| b >= 24).unwrap_or(false);

    Some(AudioStreamProperties {
        duration_secs,
        bitrate_kbps,
        sample_rate,
        is_lossless,
        codec,
    })
}

pub struct AudioDecoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    sample_rate: u32,
    target_sample_rate: u32,
    resample_ratio: f64,
    phase: f64,
    curr_sample: (f32, f32),
    next_sample: (f32, f32),
    duration_ms: u64,
    channels: usize,
    sample_buf: Option<SampleBuffer<f32>>,
    sample_idx: usize,
    finished: bool,
}

impl AudioDecoder {
    pub fn open<P: AsRef<Path>>(path: P, target_sample_rate: u32) -> Result<Self> {
        let file = File::open(path.as_ref())?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.as_ref().extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }

        let meta_opts: MetadataOptions = Default::default();
        let fmt_opts: FormatOptions = Default::default();

        let probed = symphonia::default::get_probe()
            .format(&hint, mss, &fmt_opts, &meta_opts)
            .map_err(|e| anyhow!("Failed to probe audio format: {}", e))?;

        let format = probed.format;

        // Select the first supported audio track
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| anyhow!("No supported audio track found in file"))?;

        let track_id = track.id;
        let mut codec_params = track.codec_params.clone();
        sanitize_codec_params(&mut codec_params);

        let sample_rate = codec_params.sample_rate.unwrap_or(44100);

        let mut duration_ms = if let Some(n_frames) = codec_params.n_frames {
            let d = (n_frames * 1000) / (sample_rate as u64);
            if d > 1000 { d } else { 0 }
        } else {
            0
        };

        if duration_ms == 0 {
            if let Ok(tagged) = lofty::read_from_path(path.as_ref()) {
                duration_ms = tagged.properties().duration().as_millis() as u64;
            }
        }

        let dec_opts: DecoderOptions = Default::default();
        let decoder = get_codec_registry()
            .make(&codec_params, &dec_opts)
            .map_err(|e| anyhow!("Failed to initialize audio decoder: {}", e))?;

        let target_sr = if target_sample_rate > 0 { target_sample_rate } else { sample_rate };
        let resample_ratio = (sample_rate as f64) / (target_sr as f64);

        let mut dec = Self {
            format,
            decoder,
            track_id,
            sample_rate,
            target_sample_rate: target_sr,
            resample_ratio,
            phase: 0.0,
            curr_sample: (0.0, 0.0),
            next_sample: (0.0, 0.0),
            duration_ms,
            channels: 2,
            sample_buf: None,
            sample_idx: 0,
            finished: false,
        };

        if dec.sample_rate != dec.target_sample_rate {
            dec.curr_sample = dec.raw_next_sample().unwrap_or((0.0, 0.0));
            dec.next_sample = dec.raw_next_sample().unwrap_or((0.0, 0.0));
        }

        Ok(dec)
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Update resampler target sample rate on the fly (e.g. after switching audio output device).
    pub fn set_target_sample_rate(&mut self, target_sample_rate: u32) {
        let new_target = if target_sample_rate > 0 {
            target_sample_rate
        } else {
            self.sample_rate
        };
        if self.target_sample_rate == new_target {
            return;
        }
        let was_direct = self.sample_rate == self.target_sample_rate;
        self.target_sample_rate = new_target;
        self.resample_ratio = (self.sample_rate as f64) / (new_target as f64);
        self.phase = 0.0;
        if was_direct && self.sample_rate != self.target_sample_rate && !self.finished {
            self.curr_sample = self.raw_next_sample().unwrap_or((0.0, 0.0));
            self.next_sample = self.raw_next_sample().unwrap_or((0.0, 0.0));
        }
    }

    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Read raw native stereo sample from decoders
    fn raw_next_sample(&mut self) -> Option<(f32, f32)> {
        loop {
            if let Some(ref buf) = self.sample_buf {
                let samples = buf.samples();
                if self.channels == 1 {
                    if self.sample_idx < samples.len() {
                        let mono = samples[self.sample_idx];
                        let clean = if mono.is_finite() { mono } else { 0.0 };
                        self.sample_idx += 1;
                        return Some((clean, clean));
                    }
                } else {
                    if self.sample_idx + 1 < samples.len() {
                        let left = samples[self.sample_idx];
                        let right = samples[self.sample_idx + 1];
                        let cl = if left.is_finite() { left } else { 0.0 };
                        let cr = if right.is_finite() { right } else { 0.0 };
                        self.sample_idx += self.channels.max(2);
                        return Some((cl, cr));
                    }
                }
            }

            self.sample_buf = None;

            // Need next packet
            if self.finished {
                return None;
            }

            match self.format.next_packet() {
                Ok(packet) => {
                    if packet.track_id() != self.track_id {
                        continue;
                    }

                    match self.decoder.decode(&packet) {
                        Ok(audio_buf) => {
                            let num_ch = audio_buf.spec().channels.count();
                            self.channels = num_ch;
                            let spec = *audio_buf.spec();
                            let mut sample_buf =
                                SampleBuffer::<f32>::new(audio_buf.capacity() as u64, spec);
                            sample_buf.copy_interleaved_ref(audio_buf);
                            self.sample_buf = Some(sample_buf);
                            self.sample_idx = 0;
                        }
                        Err(SymphoniaError::DecodeError(err)) => {
                            log::warn!("Audio decode error: {}", err);
                            continue;
                        }
                        Err(e) => {
                            log::error!("Unrecoverable audio decode error: {}", e);
                            self.finished = true;
                            return None;
                        }
                    }
                }
                Err(SymphoniaError::IoError(ref err))
                    if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    self.finished = true;
                    return None;
                }
                Err(e) => {
                    log::debug!("End of stream or read error: {}", e);
                    self.finished = true;
                    return None;
                }
            }
        }
    }

    /// Read next stereo sample: (left, right), automatically linearly resampled to target_sample_rate
    pub fn next_sample(&mut self) -> Option<(f32, f32)> {
        if self.sample_rate == self.target_sample_rate {
            return self.raw_next_sample();
        }

        if self.finished {
            return None;
        }

        let frac = self.phase as f32;
        let out_l = self.curr_sample.0 + (self.next_sample.0 - self.curr_sample.0) * frac;
        let out_r = self.curr_sample.1 + (self.next_sample.1 - self.curr_sample.1) * frac;

        self.phase += self.resample_ratio;
        while self.phase >= 1.0 {
            self.phase -= 1.0;
            self.curr_sample = self.next_sample;
            match self.raw_next_sample() {
                Some(s) => self.next_sample = s,
                None => {
                    self.finished = true;
                    break;
                }
            }
        }

        Some((out_l, out_r))
    }

    /// Seek to a specific timestamp in milliseconds
    pub fn seek(&mut self, time_ms: u64) -> Result<()> {
        let seconds = (time_ms / 1000) as u64;
        let frac = (time_ms % 1000) as f64 / 1000.0;
        let time = Time::new(seconds, frac);

        self.format.seek(
            SeekMode::Coarse,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        )?;

        self.decoder.reset();
        self.sample_buf = None;
        self.sample_idx = 0;
        self.finished = false;
        self.phase = 0.0;

        if self.sample_rate != self.target_sample_rate {
            self.curr_sample = self.raw_next_sample().unwrap_or((0.0, 0.0));
            self.next_sample = self.raw_next_sample().unwrap_or((0.0, 0.0));
        }

        Ok(())
    }
}

unsafe impl Send for AudioDecoder {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_codec_params_fixes_zero_sample_rate_for_opus() {
        let mut params = CodecParameters::new();
        params.for_codec(CODEC_TYPE_OPUS);
        params.with_sample_rate(0);
        sanitize_codec_params(&mut params);
        assert_eq!(params.sample_rate, Some(48000));
        assert!(params.channels.is_some());
    }
}
