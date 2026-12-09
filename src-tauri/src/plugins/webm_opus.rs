//! webm_opus.rs — Pure-Rust WebM (EBML/Matroska) Opus to Ogg Opus (.opus) remuxer
//!
//! Converts YouTube `itag 251` (WebM container with Opus audio) into standard Ogg Opus
//! without invoking external binaries (`ffmpeg` / `yt-dlp`), so `lofty` can write tags/covers
//! and `symphonia` can play and seek cleanly.

const EBML_MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

pub fn is_webm_bytes(data: &[u8]) -> bool {
    data.len() >= 4 && data[0..4] == EBML_MAGIC
}

/// Read an EBML Element ID (keeps the VINT marker bit).
fn read_ebml_id(data: &[u8], pos: usize) -> Option<(u32, usize)> {
    let first = *data.get(pos)?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if len > 4 || pos + len > data.len() {
        return None;
    }
    let mut id: u32 = 0;
    for i in 0..len {
        id = (id << 8) | data[pos + i] as u32;
    }
    Some((id, len))
}

/// Read an EBML VINT data size (masks out the VINT marker bit).
/// Returns `(size, bytes_consumed, is_unknown_size)`.
fn read_ebml_size(data: &[u8], pos: usize) -> Option<(u64, usize, bool)> {
    let first = *data.get(pos)?;
    if first == 0 {
        return None;
    }
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || pos + len > data.len() {
        return None;
    }
    let mask = if len == 8 { 0 } else { (1u8 << (8 - len)) - 1 };
    let mut val: u64 = (first & mask) as u64;
    let mut all_ones = (first & mask) == mask;
    for i in 1..len {
        let b = data[pos + i];
        if b != 0xFF {
            all_ones = false;
        }
        val = (val << 8) | b as u64;
    }
    Some((val, len, all_ones))
}

/// Read an unsigned Matroska VINT (used for TrackNumber inside SimpleBlock/Block).
fn read_mkv_vint(data: &[u8], pos: usize) -> Option<(u64, usize)> {
    let (val, len, _) = read_ebml_size(data, pos)?;
    Some((val, len))
}

/// Extract Opus packets and optional `OpusHead` (`CodecPrivate`) from a WebM byte buffer.
fn parse_webm_opus_packets(data: &[u8]) -> Result<(Option<Vec<u8>>, Vec<Vec<u8>>), String> {
    if !is_webm_bytes(data) {
        return Err("Not a WebM/EBML stream".into());
    }

    let mut codec_private: Option<Vec<u8>> = None;
    let mut opus_track_num: Option<u64> = None;
    let mut packets: Vec<Vec<u8>> = Vec::new();

    parse_container(data, 0, data.len(), &mut codec_private, &mut opus_track_num, &mut packets);

    if packets.is_empty() {
        return Err("No Opus audio packets found in WebM stream".into());
    }
    Ok((codec_private, packets))
}

fn parse_container(
    data: &[u8],
    mut pos: usize,
    end: usize,
    codec_private: &mut Option<Vec<u8>>,
    opus_track_num: &mut Option<u64>,
    packets: &mut Vec<Vec<u8>>,
) {
    while pos < end {
        let Some((id, id_len)) = read_ebml_id(data, pos) else {
            break;
        };
        pos += id_len;
        let Some((size, size_len, is_unknown)) = read_ebml_size(data, pos) else {
            break;
        };
        pos += size_len;

        let payload_end = if is_unknown {
            end
        } else {
            pos.saturating_add(size as usize).min(end)
        };

        match id {
            // Segment (0x18538067), Tracks (0x1654AE6B), TrackEntry (0xAE),
            // Cluster (0x1F43B675), BlockGroup (0xA0)
            0x18538067 | 0x1654AE6B | 0xAE | 0x1F43B675 | 0xA0 => {
                parse_container(
                    data,
                    pos,
                    payload_end,
                    codec_private,
                    opus_track_num,
                    packets,
                );
            }
            // TrackNumber (0xD7) inside TrackEntry
            0xD7 => {
                let mut num = 0u64;
                for &b in &data[pos..payload_end] {
                    num = (num << 8) | b as u64;
                }
                if opus_track_num.is_none() && num > 0 {
                    *opus_track_num = Some(num);
                }
            }
            // CodecPrivate (0x63A2)
            0x63A2 => {
                let slice = &data[pos..payload_end];
                if slice.starts_with(b"OpusHead") {
                    *codec_private = Some(slice.to_vec());
                }
            }
            // SimpleBlock (0xA3) or Block (0xA1)
            0xA3 | 0xA1 => {
                extract_block_packets(
                    &data[pos..payload_end],
                    *opus_track_num,
                    packets,
                );
            }
            _ => {}
        }

        if payload_end <= pos && !is_unknown {
            // Empty element; advance normally
        }
        pos = payload_end;
    }
}

fn extract_block_packets(block: &[u8], expected_track: Option<u64>, out: &mut Vec<Vec<u8>>) {
    let Some((track_num, vlen)) = read_mkv_vint(block, 0) else {
        return;
    };
    if let Some(exp) = expected_track {
        if track_num != exp {
            return;
        }
    }
    // 2 bytes relative timecode + 1 byte flags
    let hdr_end = vlen + 3;
    if hdr_end >= block.len() {
        return;
    }
    let flags = block[vlen + 2];
    let lacing = (flags >> 1) & 0x03;
    let payload = &block[hdr_end..];

    match lacing {
        // No lacing: single packet
        0 => {
            if !payload.is_empty() {
                out.push(payload.to_vec());
            }
        }
        // Xiph lacing (1)
        1 => {
            if payload.is_empty() {
                return;
            }
            let frame_count = payload[0] as usize + 1;
            let mut idx = 1usize;
            let mut sizes = Vec::with_capacity(frame_count);
            let mut sum = 0usize;
            for _ in 0..(frame_count.saturating_sub(1)) {
                let mut sz = 0usize;
                while idx < payload.len() {
                    let b = payload[idx];
                    idx += 1;
                    sz += b as usize;
                    if b != 0xFF {
                        break;
                    }
                }
                sum += sz;
                sizes.push(sz);
            }
            if idx + sum <= payload.len() {
                let mut offset = idx;
                for sz in sizes {
                    out.push(payload[offset..offset + sz].to_vec());
                    offset += sz;
                }
                if offset < payload.len() {
                    out.push(payload[offset..].to_vec());
                }
            }
        }
        // Fixed-size lacing (2)
        2 => {
            if payload.is_empty() {
                return;
            }
            let frame_count = payload[0] as usize + 1;
            let data = &payload[1..];
            if frame_count > 0 && data.len() % frame_count == 0 {
                let fsz = data.len() / frame_count;
                for chunk in data.chunks_exact(fsz) {
                    out.push(chunk.to_vec());
                }
            }
        }
        // EBML lacing (3)
        3 => {
            if payload.is_empty() {
                return;
            }
            let frame_count = payload[0] as usize + 1;
            let mut idx = 1usize;
            let Some((first_sz, flen)) = read_mkv_vint(payload, idx) else {
                return;
            };
            idx += flen;
            let mut sizes = Vec::with_capacity(frame_count);
            let mut prev_sz = first_sz as i64;
            sizes.push(first_sz as usize);
            let mut sum = first_sz as usize;
            for _ in 1..(frame_count.saturating_sub(1)) {
                let Some((raw, rlen, _)) = read_ebml_size(payload, idx) else {
                    return;
                };
                idx += rlen;
                let bias = ((1i64 << (7 * rlen - 1)) - 1) as i64;
                let delta = raw as i64 - bias;
                prev_sz += delta;
                if prev_sz < 0 {
                    return;
                }
                let sz = prev_sz as usize;
                sum += sz;
                sizes.push(sz);
            }
            if idx + sum <= payload.len() {
                let mut offset = idx;
                for sz in sizes {
                    out.push(payload[offset..offset + sz].to_vec());
                    offset += sz;
                }
                if offset < payload.len() {
                    out.push(payload[offset..].to_vec());
                }
            }
        }
        _ => {}
    }
}

/// Compute number of 48 kHz samples in a single Opus packet (RFC 6716).
fn opus_packet_samples_48k(pkt: &[u8]) -> u64 {
    if pkt.is_empty() {
        return 960;
    }
    let toc = pkt[0];
    let config = toc >> 3;
    let frame_samples: u64 = match config {
        0..=11 => match config % 4 {
            0 => 480,
            1 => 960,
            2 => 1920,
            _ => 2880,
        },
        12..=15 => {
            if (config & 1) == 0 {
                480
            } else {
                960
            }
        }
        _ => match config % 4 {
            0 => 120,
            1 => 240,
            2 => 480,
            _ => 960,
        },
    };
    let nframes: u64 = match toc & 0x03 {
        0 => 1,
        1 | 2 => 2,
        _ => {
            if pkt.len() >= 2 {
                (pkt[1] & 0x3F) as u64
            } else {
                1
            }
        }
    };
    frame_samples * nframes.max(1)
}

fn ogg_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0;
    for &b in data {
        crc ^= (b as u32) << 24;
        for _ in 0..8 {
            if (crc & 0x8000_0000) != 0 {
                crc = (crc << 1) ^ 0x04C1_1DB7;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

fn write_ogg_page(
    out: &mut Vec<u8>,
    header_type: u8,
    granule_pos: u64,
    serial: u32,
    seq: u32,
    packets: &[&[u8]],
) {
    let mut seg_table: Vec<u8> = Vec::new();
    let mut body_len = 0usize;
    for pkt in packets {
        let mut rem = pkt.len();
        body_len += rem;
        while rem >= 255 {
            seg_table.push(255);
            rem -= 255;
        }
        seg_table.push(rem as u8);
    }

    let start = out.len();
    out.extend_from_slice(b"OggS");
    out.push(0); // stream_structure_version
    out.push(header_type);
    out.extend_from_slice(&granule_pos.to_le_bytes());
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // CRC placeholder
    out.push(seg_table.len() as u8);
    out.extend_from_slice(&seg_table);
    out.reserve(body_len);
    for pkt in packets {
        out.extend_from_slice(pkt);
    }

    let crc = ogg_crc32(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
}

fn default_opus_head() -> Vec<u8> {
    let mut head = Vec::with_capacity(19);
    head.extend_from_slice(b"OpusHead");
    head.push(1); // version
    head.push(2); // channels
    head.extend_from_slice(&312u16.to_le_bytes()); // pre-skip
    head.extend_from_slice(&48000u32.to_le_bytes()); // input sample rate
    head.extend_from_slice(&0i16.to_le_bytes()); // output gain
    head.push(0); // channel mapping family
    head
}

fn build_opus_tags() -> Vec<u8> {
    let vendor = b"SonicFlame";
    let mut tags = Vec::with_capacity(16 + vendor.len());
    tags.extend_from_slice(b"OpusTags");
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor);
    tags.extend_from_slice(&0u32.to_le_bytes()); // user comment list length = 0
    tags
}

/// Remux a WebM/Opus byte stream into an Ogg Opus (`.opus`) byte stream.
pub fn remux_webm_to_ogg_opus(webm_data: &[u8]) -> Result<Vec<u8>, String> {
    let (codec_private, packets) = parse_webm_opus_packets(webm_data)?;
    let opus_head = codec_private.unwrap_or_else(default_opus_head);
    let opus_tags = build_opus_tags();

    let serial = 0x5346_4F50u32; // "SFOP"
    let mut seq = 0u32;
    let mut out = Vec::with_capacity(webm_data.len() + 4096);

    // Page 0: BOS + OpusHead
    write_ogg_page(&mut out, 0x02, 0, serial, seq, &[&opus_head]);
    seq += 1;

    // Page 1: OpusTags
    write_ogg_page(&mut out, 0x00, 0, serial, seq, &[&opus_tags]);
    seq += 1;

    // Audio pages: batch up to 40 packets (or <= 200 Ogg segments) per page
    let mut granule: u64 = 0;
    let mut batch: Vec<&[u8]> = Vec::with_capacity(40);
    let mut batch_segs = 0usize;

    for (idx, pkt) in packets.iter().enumerate() {
        let pkt_segs = pkt.len() / 255 + 1;
        if !batch.is_empty() && (batch.len() >= 40 || batch_segs + pkt_segs > 240) {
            write_ogg_page(&mut out, 0x00, granule, serial, seq, &batch);
            seq += 1;
            batch.clear();
            batch_segs = 0;
        }
        granule = granule.saturating_add(opus_packet_samples_48k(pkt));
        batch.push(pkt.as_slice());
        batch_segs += pkt_segs;

        if idx + 1 == packets.len() {
            // Final page with EOS flag (0x04)
            write_ogg_page(&mut out, 0x04, granule, serial, seq, &batch);
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::file::TaggedFileExt;

    fn push_ebml_elem(buf: &mut Vec<u8>, id: &[u8], body: &[u8]) {
        buf.extend_from_slice(id);
        let len = body.len() as u64;
        if len < 0x7F {
            buf.push(0x80 | (len as u8));
        } else {
            let v = len as u16;
            buf.push(0x40 | ((v >> 8) as u8));
            buf.push((v & 0xFF) as u8);
        }
        buf.extend_from_slice(body);
    }

    #[test]
    fn remuxes_minimal_webm_opus_to_ogg_opus() {
        // Build minimal WebM with OpusHead in CodecPrivate and 2 SimpleBlocks
        let opus_head = default_opus_head();
        let mut track_entry = Vec::new();
        push_ebml_elem(&mut track_entry, &[0xD7], &[1]); // TrackNumber = 1
        push_ebml_elem(&mut track_entry, &[0x63, 0xA2], &opus_head); // CodecPrivate

        let mut tracks = Vec::new();
        push_ebml_elem(&mut tracks, &[0xAE], &track_entry);

        // SimpleBlock: track=1 (0x81), timecode=0 (0x00,0x00), flags=0x80, opus TOC=0xFC (20ms) + dummy bytes
        let sb1 = vec![0x81, 0x00, 0x00, 0x80, 0xFC, 0x01, 0x02, 0x03];
        let sb2 = vec![0x81, 0x00, 0x14, 0x80, 0xFC, 0x04, 0x05, 0x06];
        let mut cluster = Vec::new();
        push_ebml_elem(&mut cluster, &[0xE7], &[0]);
        push_ebml_elem(&mut cluster, &[0xA3], &sb1);
        push_ebml_elem(&mut cluster, &[0xA3], &sb2);

        let mut segment_body = Vec::new();
        segment_body.extend_from_slice(&tracks);
        segment_body.extend_from_slice(&cluster);

        let mut webm = Vec::new();
        push_ebml_elem(&mut webm, &[0x1A, 0x45, 0xDF, 0xA3], &[0x42, 0x86, 0x81, 0x01]);
        push_ebml_elem(&mut webm, &[0x18, 0x53, 0x80, 0x67], &segment_body);

        let ogg = remux_webm_to_ogg_opus(&webm).expect("remux should succeed");
        assert!(ogg.starts_with(b"OggS"));
        assert!(ogg.windows(8).any(|w| w == b"OpusHead"));
        assert!(ogg.windows(8).any(|w| w == b"OpusTags"));

        // Verify lofty can read the resulting Ogg Opus file
        let tmp = std::env::temp_dir().join("sf_test_remux.opus");
        std::fs::write(&tmp, &ogg).unwrap();
        let tagged = crate::tags::probe_lofty_lenient(&tmp).expect("lofty must probe remuxed opus");
        assert_eq!(tagged.file_type(), lofty::file::FileType::Opus);
        let _ = std::fs::remove_file(&tmp);
        let _ = opus_head.len();
    }
}
