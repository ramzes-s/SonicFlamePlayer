//! tags.rs — Audio Metadata Reading, Writing (lofty) & Online Cover Search

use std::fs;
use std::path::Path;
use anyhow::Result;
use base64::prelude::*;
use lofty::config::{ParseOptions, ParsingMode, WriteOptions};
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{Accessor, ItemKey, Tag, TagExt};
use serde::{Deserialize, Serialize};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey, Visual};
use symphonia::core::probe::Hint;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackTags {
    pub filepath: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub comment: Option<String>,
    pub format: String,
    pub is_lossless: bool,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub duration_seconds: f64,
    pub file_size_bytes: u64,
    pub cover_base64: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineCoverResult {
    pub artwork_url: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub release_year: Option<u32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineTrackMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub artwork_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OnlineTrackSearchResult {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub artwork_url: Option<String>,
    pub source: String,
    pub duration_formatted: String,
    pub score: u32,
    pub match_percentage: u32,
    pub match_details: Vec<String>,
}

pub fn resolve_track_metadata(
    path: &Path,
    raw_title: Option<String>,
    raw_artist: Option<String>,
    raw_album: Option<String>,
    raw_genre: Option<String>,
) -> (String, String, String, String) {
    let file_stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut artist = raw_artist
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "Unknown Artist" && s != "Unknown");

    let mut title = raw_title
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "Unknown Title" && s != "Unknown Track" && s != "Unknown");

    // If either artist or title is missing from tags, extract from filename by hyphen/dash
    if artist.is_none() || title.is_none() {
        let parsed_from_filename: Option<(String, String)> = {
            if let Some(pos) = file_stem.find(" - ") {
                let a = file_stem[..pos].trim();
                let t = file_stem[pos + 3..].trim();
                if !a.is_empty() && !t.is_empty() {
                    Some((a.to_string(), t.to_string()))
                } else {
                    None
                }
            } else if let Some(pos) = file_stem.find(" — ") {
                let a = file_stem[..pos].trim();
                let t = file_stem[pos + 5..].trim();
                if !a.is_empty() && !t.is_empty() {
                    Some((a.to_string(), t.to_string()))
                } else {
                    None
                }
            } else if let Some(pos) = file_stem.find(" – ") {
                let a = file_stem[..pos].trim();
                let t = file_stem[pos + 5..].trim();
                if !a.is_empty() && !t.is_empty() {
                    Some((a.to_string(), t.to_string()))
                } else {
                    None
                }
            } else if let Some(pos) = file_stem.find('-') {
                let a = file_stem[..pos].trim();
                let t = file_stem[pos + 1..].trim();
                if !a.is_empty() && !t.is_empty() {
                    Some((a.to_string(), t.to_string()))
                } else {
                    None
                }
            } else {
                None
            }
        };

        if let Some((fn_artist, fn_title)) = parsed_from_filename {
            if artist.is_none() {
                artist = Some(fn_artist);
            }
            if title.is_none() {
                title = Some(fn_title);
            }
        }
    }

    // If no separator exists, filename is used as title, and artist is written as Unknown
    let final_title = title.unwrap_or_else(|| {
        let trimmed = file_stem.trim();
        if trimmed.is_empty() {
            "Unknown".to_string()
        } else {
            trimmed.to_string()
        }
    });

    let final_artist = artist.unwrap_or_else(|| "Unknown".to_string());

    let final_album = raw_album
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown Album".to_string());

    // Split by ; : / , and standardize to "; " joined string (defaulting to "Other")
    let final_genre = format_genres_string(&raw_genre.unwrap_or_default());

    (final_title, final_artist, final_album, final_genre)
}

pub fn parse_and_normalize_genres(raw: &str) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    let mut seen_lower: std::collections::HashSet<String> = std::collections::HashSet::new();

    for token in raw.split(&[';', ':', '/', ',', '\0'][..]) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if lower == "unknown" || lower == "unknown genre" {
            continue;
        }
        if seen_lower.insert(lower) {
            result.push(trimmed.to_string());
        }
    }

    // Remove placeholder "Other" if real genres are present
    if result.len() > 1 {
        result.retain(|g| !g.eq_ignore_ascii_case("other"));
    }

    if result.is_empty() {
        result.push("Other".to_string());
    }

    result
}

pub fn format_genres_string(raw: &str) -> String {
    parse_and_normalize_genres(raw).join("; ")
}

pub fn extract_raw_genres(tag: &Tag) -> Option<String> {
    let all: Vec<&str> = tag.get_strings(&ItemKey::Genre).collect();
    if !all.is_empty() {
        Some(all.join(";"))
    } else {
        tag.genre().map(|s| s.to_string())
    }
}

#[derive(Clone, Debug, Default)]
pub struct SymphoniaFallbackTags {
    pub raw_title: Option<String>,
    pub raw_artist: Option<String>,
    pub raw_album: Option<String>,
    pub raw_genre: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub comment: Option<String>,
    pub cover_bytes: Option<(Vec<u8>, &'static str)>,
}

fn symphonia_cover_mime(bytes: &[u8], media_type: &str) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        return "image/jpeg";
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    match media_type.to_ascii_lowercase().as_str() {
        "image/png" => "image/png",
        "image/webp" => "image/webp",
        "image/gif" => "image/gif",
        _ => "image/jpeg",
    }
}

fn parse_year_prefix(raw: &str) -> Option<u32> {
    let digits: String = raw
        .trim()
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take(4)
        .collect();
    if digits.len() == 4 {
        digits
            .parse::<u32>()
            .ok()
            .filter(|&y| (1900..=2100).contains(&y))
    } else {
        None
    }
}

fn parse_track_number_prefix(raw: &str) -> Option<u32> {
    raw.split('/')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&n| n > 0)
}

fn collect_symphonia_revision(rev: &MetadataRevision, out: &mut SymphoniaFallbackTags, genres: &mut Vec<String>) {
    let mut album_artist: Option<String> = None;
    for tag in rev.tags() {
        let val = tag.value.to_string();
        let trimmed = val.trim();
        if trimmed.is_empty() {
            continue;
        }
        match tag.std_key {
            Some(StandardTagKey::TrackTitle) if out.raw_title.is_none() => {
                out.raw_title = Some(trimmed.to_string());
            }
            Some(StandardTagKey::Artist) if out.raw_artist.is_none() => {
                out.raw_artist = Some(trimmed.to_string());
            }
            Some(StandardTagKey::AlbumArtist) if album_artist.is_none() => {
                album_artist = Some(trimmed.to_string());
            }
            Some(StandardTagKey::Album) if out.raw_album.is_none() => {
                out.raw_album = Some(trimmed.to_string());
            }
            Some(StandardTagKey::Genre) => {
                genres.push(trimmed.to_string());
            }
            Some(StandardTagKey::Date) | Some(StandardTagKey::OriginalDate) if out.year.is_none() => {
                out.year = parse_year_prefix(trimmed);
            }
            Some(StandardTagKey::TrackNumber) if out.track_number.is_none() => {
                out.track_number = parse_track_number_prefix(trimmed);
            }
            Some(StandardTagKey::Comment) if out.comment.is_none() => {
                out.comment = Some(trimmed.to_string());
            }
            _ => {}
        }
    }
    if out.raw_artist.is_none() {
        out.raw_artist = album_artist;
    }

    if out.cover_bytes.is_none() {
        let pick_visual = |v: &Visual| v.data.len() > 32;
        let front = rev.visuals().iter().find(|v| {
            pick_visual(v)
                && matches!(v.usage, Some(symphonia::core::meta::StandardVisualKey::FrontCover))
        });
        let any = front.or_else(|| rev.visuals().iter().find(|v| pick_visual(v)));
        if let Some(vis) = any {
            let bytes = vis.data.to_vec();
            let mime = symphonia_cover_mime(&bytes, &vis.media_type);
            out.cover_bytes = Some((bytes, mime));
        }
    }
}

/// Read metadata & cover artwork via Symphonia when `lofty` fails on malformed container/ID3 frames.
pub fn read_symphonia_fallback_tags(path: &Path) -> Option<SymphoniaFallbackTags> {
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let mut probed = match symphonia::default::get_probe().format(
        &hint,
        MediaSourceStream::new(Box::new(fs::File::open(path).ok()?), Default::default()),
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) {
        Ok(p) => p,
        Err(_) => symphonia::default::get_probe()
            .format(
                &Hint::new(),
                MediaSourceStream::new(Box::new(fs::File::open(path).ok()?), Default::default()),
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .ok()?,
    };

    let mut out = SymphoniaFallbackTags::default();
    let mut genres = Vec::new();

    if let Some(meta_log) = probed.metadata.get() {
        if let Some(rev) = meta_log.current() {
            collect_symphonia_revision(rev, &mut out, &mut genres);
        }
    }
    if let Some(rev) = probed.format.metadata().current() {
        collect_symphonia_revision(rev, &mut out, &mut genres);
    }

    if !genres.is_empty() {
        out.raw_genre = Some(genres.join(";"));
    }
    Some(out)
}

pub fn is_lossless_file_type(ft: FileType) -> bool {
    matches!(
        ft,
        FileType::Flac | FileType::Wav | FileType::Aiff | FileType::WavPack | FileType::Ape
    )
}

pub fn probe_lofty_lenient_with_options(path: &Path, opts: ParseOptions) -> Result<TaggedFile> {
    match Probe::open(path)?.options(opts).read() {
        Ok(tf) => Ok(tf),
        Err(orig_err) => Probe::open(path)?
            .guess_file_type()
            .map_err(|_| orig_err)?
            .options(opts)
            .read()
            .map_err(Into::into),
    }
}

pub fn probe_lofty_lenient(path: &Path) -> Result<TaggedFile> {
    probe_lofty_lenient_with_options(path, ParseOptions::new().parsing_mode(ParsingMode::Relaxed))
}

fn resolve_format_label(ft: FileType, ext_upper: &str) -> String {
    match ft {
        FileType::Flac => "FLAC".to_string(),
        FileType::Mpeg => "MP3".to_string(),
        FileType::Wav => "WAV".to_string(),
        FileType::Vorbis => "OGG".to_string(),
        FileType::Opus => "OPUS".to_string(),
        _ => ext_upper.to_string(),
    }
}

pub fn read_tags(filepath: &str) -> Result<TrackTags> {
    let path = Path::new(filepath);
    let meta = fs::metadata(path)?;
    let file_size_bytes = meta.len();

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_uppercase();

    if let Ok(tagged_file) = probe_lofty_lenient(path) {
        let tag = tagged_file.primary_tag().or_else(|| tagged_file.first_tag());
        let properties = tagged_file.properties();

        let raw_title = tag.and_then(|t| t.title().map(|s| s.to_string()));
        let raw_artist = tag.and_then(|t| t.artist().map(|s| s.to_string()));
        let raw_album = tag.and_then(|t| t.album().map(|s| s.to_string()));
        let raw_genre = tag.and_then(extract_raw_genres);

        let (title, artist, album, genre) =
            resolve_track_metadata(path, raw_title, raw_artist, raw_album, raw_genre);

        let year = tag.and_then(|t| t.year());
        let track_number = tag.and_then(|t| t.track());
        let comment = tag.and_then(|t| t.comment().map(|c| c.to_string()));

        let mut duration_seconds = properties.duration().as_secs_f64();
        let mut bitrate = properties.audio_bitrate().filter(|&b| b > 0);
        let mut sample_rate = properties.sample_rate().filter(|&r| r > 0);
        let mut is_lossless = is_lossless_file_type(tagged_file.file_type())
            || properties.bit_depth().map(|d| d >= 24).unwrap_or(false);
        let actual_format = resolve_format_label(tagged_file.file_type(), &ext);

        if sample_rate.is_none() || bitrate.is_none() || duration_seconds <= 0.1 {
            if let Some(stream_props) =
                crate::audio::decoder::probe_audio_properties(path, file_size_bytes)
            {
                if sample_rate.is_none() {
                    sample_rate = stream_props.sample_rate;
                }
                if bitrate.is_none() {
                    bitrate = stream_props.bitrate_kbps;
                }
                if duration_seconds <= 0.1 && stream_props.duration_secs > 0.0 {
                    duration_seconds = stream_props.duration_secs;
                }
                if !is_lossless && stream_props.is_lossless {
                    is_lossless = true;
                }
            }
        }

        // Extract cover art if present
        let cover_base64 = tag.and_then(|t| {
            t.pictures().first().map(|pic| {
                let b64 = BASE64_STANDARD.encode(pic.data());
                let mime = pic.mime_type().map(|m| m.as_str()).unwrap_or("image/jpeg");
                format!("data:{};base64,{}", mime, b64)
            })
        });

        return Ok(TrackTags {
            filepath: filepath.to_string(),
            title,
            artist,
            album,
            genre,
            year,
            track_number,
            comment,
            format: actual_format,
            is_lossless,
            bitrate,
            sample_rate,
            duration_seconds,
            file_size_bytes,
            cover_base64,
        });
    }

    // Fallback: lofty failed to parse a malformed frame (e.g. non-standard ID3 timestamp like `2026\02024\0`).
    // Read audio properties with read_tags(false) / Symphonia and tags + cover via Symphonia.
    let props_only = probe_lofty_lenient_with_options(path, ParseOptions::new().read_tags(false)).ok();
    let stream_props = crate::audio::decoder::probe_audio_properties(path, file_size_bytes);
    let sym_tags = read_symphonia_fallback_tags(path);

    if props_only.is_none() && stream_props.is_none() && sym_tags.is_none() {
        return Err(anyhow::anyhow!("Не удалось прочитать аудиометаданные файла"));
    }

    let fb = sym_tags.unwrap_or_default();
    let (title, artist, album, genre) =
        resolve_track_metadata(path, fb.raw_title, fb.raw_artist, fb.raw_album, fb.raw_genre);

    let (mut duration_seconds, mut bitrate, mut sample_rate, mut is_lossless, mut format_label) = match props_only {
        Some(ref tf) => {
            let p = tf.properties();
            (
                p.duration().as_secs_f64(),
                p.audio_bitrate().filter(|&b| b > 0),
                p.sample_rate().filter(|&r| r > 0),
                is_lossless_file_type(tf.file_type()) || p.bit_depth().map(|d| d >= 24).unwrap_or(false),
                resolve_format_label(tf.file_type(), &ext),
            )
        }
        None => (0.0, None, None, false, ext.clone()),
    };

    if let Some(sp) = stream_props {
        if sample_rate.is_none() {
            sample_rate = sp.sample_rate;
        }
        if bitrate.is_none() {
            bitrate = sp.bitrate_kbps;
        }
        if duration_seconds <= 0.1 && sp.duration_secs > 0.0 {
            duration_seconds = sp.duration_secs;
        }
        if !is_lossless && sp.is_lossless {
            is_lossless = true;
        }
        if props_only.is_none() && sp.codec != "audio" {
            format_label = sp.codec.to_uppercase();
        }
    }

    let cover_base64 = fb.cover_bytes.map(|(bytes, mime)| {
        format!("data:{};base64,{}", mime, BASE64_STANDARD.encode(&bytes))
    });

    Ok(TrackTags {
        filepath: filepath.to_string(),
        title,
        artist,
        album,
        genre,
        year: fb.year,
        track_number: fb.track_number,
        comment: fb.comment,
        format: format_label,
        is_lossless,
        bitrate,
        sample_rate,
        duration_seconds,
        file_size_bytes,
        cover_base64,
    })
}

pub fn save_tags(filepath: &str, new_tags: &TrackTags) -> Result<()> {
    let path = Path::new(filepath);
    let mut repaired_corrupt_tag = false;
    let mut tagged_file = match probe_lofty_lenient(path) {
        Ok(tf) => tf,
        Err(_) => {
            // If existing container/ID3 tag contains corrupt frames (e.g. invalid timestamp),
            // strip the unreadable primary tag so we can write clean tags cleanly.
            let meta_only = probe_lofty_lenient_with_options(path, ParseOptions::new().read_tags(false))?;
            let primary_type = meta_only.primary_tag_type();
            let _ = primary_type.remove_from_path(path);
            repaired_corrupt_tag = true;
            meta_only
        }
    };

    let tag = match tagged_file.primary_tag_mut() {
        Some(t) => t,
        None => {
            if let Some(first) = tagged_file.first_tag_mut() {
                first
            } else {
                let tag_type = tagged_file.primary_tag_type();
                tagged_file.insert_tag(Tag::new(tag_type));
                tagged_file.primary_tag_mut().unwrap()
            }
        }
    };

    tag.set_title(new_tags.title.clone());
    tag.set_artist(new_tags.artist.clone());
    tag.set_album(new_tags.album.clone());
    tag.set_genre(format_genres_string(&new_tags.genre));

    if let Some(y) = new_tags.year {
        tag.set_year(y);
    } else if repaired_corrupt_tag {
        tag.remove_year();
    }

    if let Some(tr) = new_tags.track_number {
        tag.set_track(tr);
    } else if repaired_corrupt_tag {
        tag.remove_track();
    }

    match &new_tags.comment {
        Some(c) if !c.trim().is_empty() => {
            tag.set_comment(c.clone());
        }
        _ => {
            tag.remove_comment();
        }
    }

    // Embed front cover artwork if updated
    if let Some(cover_str) = &new_tags.cover_base64 {
        let bytes_opt = if cover_str.starts_with("data:") {
            if let Some(idx) = cover_str.find(";base64,") {
                BASE64_STANDARD.decode(&cover_str[idx + 8..]).ok()
            } else {
                None
            }
        } else if !cover_str.starts_with("http") {
            BASE64_STANDARD.decode(cover_str).ok()
        } else {
            None
        };

        if let Some(bytes) = bytes_opt {
            let picture = Picture::new_unchecked(
                PictureType::CoverFront,
                Some(MimeType::Jpeg),
                None,
                bytes,
            );
            tag.remove_picture_type(PictureType::CoverFront);
            tag.push_picture(picture);
        }
    }

    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

/// Search covers online via iTunes API (and Deezer fallback), returning up to 6 distinct high-res covers
pub async fn search_itunes_covers(query: &str) -> Result<Vec<OnlineCoverResult>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("Mozilla/5.0")
        .build()?;

    let mut results = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();

    // 1. iTunes cover search
    let itunes_url = format!(
        "https://itunes.apple.com/search?term={}&entity=song,album&limit=12",
        urlencoding::encode(query)
    );

    if let Ok(res) = client.get(&itunes_url).send().await {
        if let Ok(json) = res.json::<serde_json::Value>().await {
            if let Some(items) = json.get("results").and_then(|r| r.as_array()) {
                for item in items {
                    if let Some(art100) = item.get("artworkUrl100").and_then(|a| a.as_str()) {
                        let hi_res = art100.replace("100x100bb.jpg", "600x600bb.jpg");
                        if seen_urls.insert(hi_res.clone()) {
                            let title = item.get("trackName").or_else(|| item.get("collectionName")).and_then(|t| t.as_str()).unwrap_or("").to_string();
                            let artist = item.get("artistName").and_then(|a| a.as_str()).unwrap_or("").to_string();
                            let album = item.get("collectionName").and_then(|c| c.as_str()).unwrap_or("").to_string();
                            let year = item
                                .get("releaseDate")
                                .and_then(|d| d.as_str())
                                .and_then(|d| d.get(0..4))
                                .and_then(|y| y.parse::<u32>().ok());

                            results.push(OnlineCoverResult {
                                artwork_url: hi_res,
                                title,
                                artist,
                                album,
                                release_year: year,
                            });
                            if results.len() >= 6 {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Deezer fallback if fewer than 6 covers found
    if results.len() < 6 {
        let deezer_url = format!(
            "https://api.deezer.com/search/album?q={}&limit=10",
            urlencoding::encode(query)
        );
        if let Ok(res) = client.get(&deezer_url).send().await {
            if let Ok(json) = res.json::<serde_json::Value>().await {
                if let Some(items) = json.get("data").and_then(|d| d.as_array()) {
                    for item in items {
                        let art = item
                            .get("cover_xl")
                            .or_else(|| item.get("cover_big"))
                            .and_then(|c| c.as_str());
                        if let Some(art_url) = art {
                            let hi_res = art_url.to_string();
                            if seen_urls.insert(hi_res.clone()) {
                                let title = item.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
                                let artist = item
                                    .get("artist")
                                    .and_then(|a| a.get("name"))
                                    .and_then(|n| n.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                results.push(OnlineCoverResult {
                                    artwork_url: hi_res,
                                    title,
                                    artist,
                                    album: String::new(),
                                    release_year: None,
                                });
                                if results.len() >= 6 {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    results.truncate(6);
    Ok(results)
}

fn normalize_str(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
        .trim()
        .to_string()
}

fn split_artist_tokens(artist: &str) -> Vec<String> {
    let lower = artist.to_lowercase();
    let replaced = lower
        .replace(" feat. ", " | ")
        .replace(" feat ", " | ")
        .replace(" ft. ", " | ")
        .replace(" ft ", " | ")
        .replace(" vs. ", " | ")
        .replace(" vs ", " | ")
        .replace(" with ", " | ")
        .replace(" and ", " | ")
        .replace('&', "|")
        .replace('/', "|")
        .replace(';', "|")
        .replace(',', "|");
    replaced
        .split('|')
        .map(normalize_str)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Search track metadata online via iTunes & Deezer APIs with matching scores
pub async fn search_itunes_track_metadata(query: &str) -> Result<Vec<OnlineTrackMetadata>> {
    let results = search_online_track_results("", query, "", "").await?;
    Ok(results
        .into_iter()
        .map(|r| OnlineTrackMetadata {
            title: r.title,
            artist: r.artist,
            album: r.album,
            genre: r.genre,
            year: r.year,
            track_number: r.track_number,
            artwork_url: r.artwork_url,
        })
        .collect())
}

pub async fn search_online_track_results(
    artist: &str,
    title: &str,
    album: &str,
    duration_str: &str,
) -> Result<Vec<OnlineTrackSearchResult>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("Mozilla/5.0")
        .build()?;

    let norm_target_artist = normalize_str(artist);
    let norm_target_title = normalize_str(title);
    let norm_target_album = normalize_str(album);
    let target_artist_tokens = split_artist_tokens(artist);

    let target_duration_ms: Option<u64> = if !duration_str.is_empty() && duration_str.contains(':') {
        let parts: Vec<&str> = duration_str.split(':').collect();
        if parts.len() == 2 {
            let m: u64 = parts[0].parse().unwrap_or(0);
            let s: u64 = parts[1].parse().unwrap_or(0);
            Some((m * 60 + s) * 1000)
        } else {
            None
        }
    } else {
        None
    };

    let search_query = if !artist.is_empty() && !title.is_empty() {
        if title.to_lowercase().contains(&artist.to_lowercase()) {
            title.to_string()
        } else {
            format!("{} {}", artist, title)
        }
    } else if !title.is_empty() {
        title.to_string()
    } else {
        artist.to_string()
    };

    let mut combined: Vec<OnlineTrackSearchResult> = Vec::new();

    // 1. Deezer Search
    let deezer_url = format!(
        "https://api.deezer.com/search?q={}&limit=12",
        urlencoding::encode(&search_query)
    );
    if let Ok(res) = client.get(&deezer_url).send().await {
        if let Ok(json) = res.json::<serde_json::Value>().await {
            if let Some(items) = json.get("data").and_then(|d| d.as_array()) {
                for item in items {
                    let t_title = item.get("title").and_then(|t| t.as_str()).unwrap_or("").to_string();
                    let t_artist = item
                        .get("artist")
                        .and_then(|a| a.get("name"))
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_string();
                    let t_album = item
                        .get("album")
                        .and_then(|a| a.get("title"))
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .to_string();
                    let art = item
                        .get("album")
                        .and_then(|a| a.get("cover_xl").or_else(|| a.get("cover_big")))
                        .and_then(|c| c.as_str())
                        .map(|s| s.to_string());
                    let dur_sec = item.get("duration").and_then(|d| d.as_u64()).unwrap_or(0);
                    let track_time_ms = dur_sec * 1000;
                    let dur_fmt = format!("{}:{:02}", dur_sec / 60, dur_sec % 60);

                    // Compute score and matching breakdown
                    let mut score: u32 = 0;
                    let mut match_details: Vec<String> = Vec::new();

                    let r_norm_art = normalize_str(&t_artist);
                    let r_norm_tit = normalize_str(&t_title);
                    let r_norm_alb = normalize_str(&t_album);

                    // Artist matching
                    if !norm_target_artist.is_empty() && !r_norm_art.is_empty() {
                        if norm_target_artist == r_norm_art {
                            score += 100;
                            match_details.push("Исполнитель".to_string());
                        } else {
                            let cand_tokens = split_artist_tokens(&t_artist);
                            let mut has_part = false;
                            for t in &target_artist_tokens {
                                for c in &cand_tokens {
                                    if t == c || t.contains(c) || c.contains(t) {
                                        has_part = true;
                                        break;
                                    }
                                }
                                if has_part { break; }
                            }
                            if has_part {
                                score += 80;
                                match_details.push("Часть артиста".to_string());
                            } else if norm_target_artist.contains(&r_norm_art) || r_norm_art.contains(&norm_target_artist) {
                                score += 60;
                                match_details.push("Частичный артист".to_string());
                            }
                        }
                    }

                    // Title matching
                    if !norm_target_title.is_empty() && !r_norm_tit.is_empty() {
                        if norm_target_title == r_norm_tit {
                            score += 100;
                            match_details.push("Название".to_string());
                        } else if norm_target_title.contains(&r_norm_tit) || r_norm_tit.contains(&norm_target_title) {
                            score += 60;
                            match_details.push("Частичное название".to_string());
                        }
                    }

                    // Album matching
                    if !norm_target_album.is_empty() && norm_target_album != "unknown album" && !r_norm_alb.is_empty() {
                        if norm_target_album == r_norm_alb {
                            score += 50;
                            match_details.push("Альбом".to_string());
                        } else if norm_target_album.contains(&r_norm_alb) || r_norm_alb.contains(&norm_target_album) {
                            score += 25;
                            match_details.push("Частичный альбом".to_string());
                        }
                    }

                    // Duration matching
                    if let Some(tgt_ms) = target_duration_ms {
                        let delta = (tgt_ms as i64 - track_time_ms as i64).abs();
                        if delta <= 3000 {
                            score += 40;
                            match_details.push("Длительность (±3с)".to_string());
                        } else if delta <= 8000 {
                            score += 25;
                            match_details.push("Длительность (±8с)".to_string());
                        } else if delta <= 15000 {
                            score += 10;
                        }
                    }

                    let match_percentage = std::cmp::min((score * 100) / 250, 100);

                    combined.push(OnlineTrackSearchResult {
                        title: t_title,
                        artist: t_artist,
                        album: t_album,
                        genre: String::new(),
                        year: None,
                        track_number: None,
                        artwork_url: art,
                        source: "Deezer".to_string(),
                        duration_formatted: dur_fmt,
                        score,
                        match_percentage,
                        match_details,
                    });
                }
            }
        }
    }

    // 2. iTunes Search
    let itunes_url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit=12",
        urlencoding::encode(&search_query)
    );
    if let Ok(res) = client.get(&itunes_url).send().await {
        if let Ok(json) = res.json::<serde_json::Value>().await {
            if let Some(items) = json.get("results").and_then(|r| r.as_array()) {
                for item in items {
                    let t_title = item.get("trackName").and_then(|t| t.as_str()).unwrap_or("").to_string();
                    let t_artist = item.get("artistName").and_then(|a| a.as_str()).unwrap_or("").to_string();
                    let t_album = item.get("collectionName").and_then(|c| c.as_str()).unwrap_or("").to_string();
                    let t_genre = item.get("primaryGenreName").and_then(|g| g.as_str()).unwrap_or("").to_string();
                    let track_num = item.get("trackNumber").and_then(|n| n.as_u64()).map(|n| n as u32);
                    let year = item
                        .get("releaseDate")
                        .and_then(|d| d.as_str())
                        .and_then(|d| d.get(0..4))
                        .and_then(|y| y.parse::<u32>().ok());
                    let art = item
                        .get("artworkUrl100")
                        .and_then(|a| a.as_str())
                        .map(|a| a.replace("100x100bb.jpg", "600x600bb.jpg"));
                    let track_time_ms = item.get("trackTimeMillis").and_then(|m| m.as_u64()).unwrap_or(0);
                    let dur_sec = track_time_ms / 1000;
                    let dur_fmt = format!("{}:{:02}", dur_sec / 60, dur_sec % 60);

                    let mut score: u32 = 0;
                    let mut match_details: Vec<String> = Vec::new();

                    let r_norm_art = normalize_str(&t_artist);
                    let r_norm_tit = normalize_str(&t_title);
                    let r_norm_alb = normalize_str(&t_album);

                    // Artist matching
                    if !norm_target_artist.is_empty() && !r_norm_art.is_empty() {
                        if norm_target_artist == r_norm_art {
                            score += 100;
                            match_details.push("Исполнитель".to_string());
                        } else {
                            let cand_tokens = split_artist_tokens(&t_artist);
                            let mut has_part = false;
                            for t in &target_artist_tokens {
                                for c in &cand_tokens {
                                    if t == c || t.contains(c) || c.contains(t) {
                                        has_part = true;
                                        break;
                                    }
                                }
                                if has_part { break; }
                            }
                            if has_part {
                                score += 80;
                                match_details.push("Часть артиста".to_string());
                            } else if norm_target_artist.contains(&r_norm_art) || r_norm_art.contains(&norm_target_artist) {
                                score += 60;
                                match_details.push("Частичный артист".to_string());
                            }
                        }
                    }

                    // Title matching
                    if !norm_target_title.is_empty() && !r_norm_tit.is_empty() {
                        if norm_target_title == r_norm_tit {
                            score += 100;
                            match_details.push("Название".to_string());
                        } else if norm_target_title.contains(&r_norm_tit) || r_norm_tit.contains(&norm_target_title) {
                            score += 60;
                            match_details.push("Частичное название".to_string());
                        }
                    }

                    // Album matching
                    if !norm_target_album.is_empty() && norm_target_album != "unknown album" && !r_norm_alb.is_empty() {
                        if norm_target_album == r_norm_alb {
                            score += 50;
                            match_details.push("Альбом".to_string());
                        } else if norm_target_album.contains(&r_norm_alb) || r_norm_alb.contains(&norm_target_album) {
                            score += 25;
                            match_details.push("Частичный альбом".to_string());
                        }
                    }

                    // Duration matching
                    if let Some(tgt_ms) = target_duration_ms {
                        let delta = (tgt_ms as i64 - track_time_ms as i64).abs();
                        if delta <= 3000 {
                            score += 40;
                            match_details.push("Длительность (±3с)".to_string());
                        } else if delta <= 8000 {
                            score += 25;
                            match_details.push("Длительность (±8с)".to_string());
                        } else if delta <= 15000 {
                            score += 10;
                        }
                    }

                    let match_percentage = std::cmp::min((score * 100) / 250, 100);

                    // Check if duplicate of already found candidate (e.g. from Deezer)
                    if let Some(existing) = combined.iter_mut().find(|c| {
                        normalize_str(&c.title) == r_norm_tit && normalize_str(&c.artist) == r_norm_art
                    }) {
                        existing.source = format!("{}/iTunes", existing.source);
                        if existing.year.is_none() { existing.year = year; }
                        if existing.genre.is_empty() { existing.genre = t_genre; }
                        if existing.track_number.is_none() { existing.track_number = track_num; }
                        if existing.artwork_url.is_none() { existing.artwork_url = art; }
                    } else {
                        combined.push(OnlineTrackSearchResult {
                            title: t_title,
                            artist: t_artist,
                            album: t_album,
                            genre: t_genre,
                            year,
                            track_number: track_num,
                            artwork_url: art,
                            source: "iTunes".to_string(),
                            duration_formatted: dur_fmt,
                            score,
                            match_percentage,
                            match_details,
                        });
                    }
                }
            }
        }
    }

    // Deduct 10% if final candidate has no genre specified
    for item in &mut combined {
        if item.genre.trim().is_empty() {
            item.match_percentage = item.match_percentage.saturating_sub(10);
        }
    }

    // Sort descending by match_percentage then score
    combined.sort_by(|a, b| {
        b.match_percentage
            .cmp(&a.match_percentage)
            .then_with(|| b.score.cmp(&a.score))
    });

    // Limit to up to 6 best distinct candidates
    combined.truncate(6);

    Ok(combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_year_and_track_number_prefixes() {
        assert_eq!(parse_year_prefix("2026\02024"), Some(2026));
        assert_eq!(parse_year_prefix(" 2021-05-12 "), Some(2021));
        assert_eq!(parse_year_prefix("invalid"), None);
        assert_eq!(parse_track_number_prefix("085/120"), Some(85));
        assert_eq!(parse_track_number_prefix(" 7 "), Some(7));
        assert_eq!(parse_track_number_prefix("0"), None);
    }

    #[test]
    fn read_tags_falls_back_on_malformed_id3_timestamp() {
        let mut dir = std::env::temp_dir();
        dir.push("sf_test_malformed_tyer");
        let _ = fs::create_dir_all(&dir);
        let mp3_path = dir.join("test_bad_tyer.mp3");

        // Build minimal ID3v2.3 header with TIT2, TPE1 and malformed TYER ("2026\02024\0") + 1 MP3 frame
        let mut id3_body = Vec::new();
        let add_frame = |buf: &mut Vec<u8>, id: &[u8; 4], text: &[u8]| {
            buf.extend_from_slice(id);
            let size = (1 + text.len()) as u32;
            buf.extend_from_slice(&size.to_be_bytes());
            buf.extend_from_slice(&[0, 0]);
            buf.push(0); // ISO-8859-1
            buf.extend_from_slice(text);
        };
        add_frame(&mut id3_body, b"TIT2", b"Song Title");
        add_frame(&mut id3_body, b"TPE1", b"Song Artist");
        add_frame(&mut id3_body, b"TYER", b"2026\x002024\x00");

        let mut file_bytes = Vec::new();
        file_bytes.extend_from_slice(b"ID3\x03\x00\x00");
        let sz = id3_body.len() as u32;
        file_bytes.push(((sz >> 21) & 0x7f) as u8);
        file_bytes.push(((sz >> 14) & 0x7f) as u8);
        file_bytes.push(((sz >> 7) & 0x7f) as u8);
        file_bytes.push((sz & 0x7f) as u8);
        file_bytes.extend_from_slice(&id3_body);
        // Append valid MPEG1 Layer3 128kbps 44.1kHz frames (417 bytes each)
        for _ in 0..8 {
            let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
            frame.resize(417, 0);
            file_bytes.extend_from_slice(&frame);
        }

        fs::write(&mp3_path, &file_bytes).unwrap();
        let tags = read_tags(mp3_path.to_str().unwrap()).expect("read_tags must succeed via fallback");
        assert_eq!(tags.title, "Song Title");
        assert_eq!(tags.artist, "Song Artist");
        assert_eq!(tags.year, Some(2026));
        assert_eq!(tags.sample_rate, Some(44100));

        // Ensure save_tags repairs the corrupted ID3 tag cleanly without failing
        save_tags(mp3_path.to_str().unwrap(), &tags).expect("save_tags must repair malformed TYER");
        let reloaded = read_tags(mp3_path.to_str().unwrap()).expect("reloaded tags must parse via lofty");
        assert_eq!(reloaded.title, "Song Title");
        assert_eq!(reloaded.year, Some(2026));

        let _ = fs::remove_dir_all(&dir);
    }
}
