//! Shared JSON report builders used by the CLI and the embedded Web GUI.
//!
//! * [`inspect_json`] — the single implementation of the container/image property probe
//!   report (`opensight inspect`, the GUI inspector).
//! * [`analysis_report`] — runs the v1 [`AnalysisEngine`] providers over a buffer.
//! * [`hdr_report`] — the PQ/HLG → SDR tone-map report (`opensight hdr`, HDR calculator).
use serde_json::{json, Value};

use crate::analysis::{AnalysisContext, AnalysisEngine};
use crate::hdr::{self, ToneMapConfig};
use crate::{asf, avi, ebml, gxf, image, mpegps, mpegts, mp4, mxf, wav};

fn file_name(path: &str) -> &str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
}

/// Probe a media buffer and describe it as the CLI's `container properties` /
/// `image properties` JSON, or `Err("unrecognised or malformed media")`.
pub fn inspect_json(path: &str, bytes: &[u8]) -> Result<Value, String> {
    if let Ok(info) = mp4::probe_mp4(bytes) {
        let video_colour: Vec<Value> = info
            .video_colour
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let colour_type = if c.colour_type.is_empty() { Value::Null } else { json!(c.colour_type) };
                json!({
                    "track": i + 1,
                    "colourType": colour_type,
                    "primaries": c.primaries,
                    "primariesName": c.primaries.map(mp4::colour_primaries_name),
                    "transfer": c.transfer,
                    "transferName": c.transfer.map(mp4::transfer_characteristics_name),
                    "matrix": c.matrix,
                    "matrixName": c.matrix.map(mp4::matrix_coefficients_name),
                    "fullRange": c.full_range,
                    "hdr": c.is_hdr(),
                })
            })
            .collect();
        let audio_tracks: Vec<Value> = info
            .audio_track_info
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "track": i + 1,
                    "codec": t.codec,
                    "channels": t.channels,
                    "sampleRate": t.sample_rate,
                    "sampleSize": t.sample_size,
                    "mediaTimescale": t.media_timescale,
                    "language": t.language,
                    "extendedLanguage": t.extended_language,
                })
            })
            .collect();
        let video_tracks: Vec<Value> = info
            .video_track_info
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let colour = info.video_colour.get(i);
                json!({
                    "track": i + 1,
                    "codec": t.codec,
                    "width": t.width,
                    "height": t.height,
                    "displayWidth": t.tkhd_width,
                    "displayHeight": t.tkhd_height,
                    "depth": t.depth,
                    "compressorName": t.compressor_name,
                    "mediaTimescale": t.media_timescale,
                    "mediaDuration": t.media_duration,
                    "tkhdDuration": t.tkhd_duration,
                    "language": t.language,
                    "extendedLanguage": t.extended_language,
                    "pixelAspect": t.pixel_aspect.map(|(h, v)| json!({"hSpacing": h, "vSpacing": v})),
                    "cleanAperture": t.clean_aperture.as_ref().map(|c| json!({
                        "widthN": c.width_n, "widthD": c.width_d,
                        "heightN": c.height_n, "heightD": c.height_d,
                        "horizOffN": c.horiz_off_n, "horizOffD": c.horiz_off_d,
                        "vertOffN": c.vert_off_n, "vertOffD": c.vert_off_d,
                        "rect": c.rect(t.width.unwrap_or(0) as i64, t.height.unwrap_or(0) as i64),
                    })),
                    "bitRate": t.bitrate.as_ref().map(|b| json!({
                        "bufferSizeDb": b.buffer_size_db, "maxBitrate": b.max_bitrate, "avgBitrate": b.avg_bitrate,
                    })),
                    "field": t.field.map(|(count, order)| json!({"fieldCount": count, "fieldOrder": order})),
                    "bitDepth": t.codec_config.as_ref().and_then(|c| c.bit_depth_luma),
                    "chromaSubsampling": t.codec_config.as_ref().and_then(|c| c.chroma_name()),
                    "chromaFormat": t.codec_config.as_ref().and_then(|c| c.chroma_format),
                    "videoFullRange": t.codec_config.as_ref().and_then(|c| c.video_full_range),
                    "frameMbsOnly": t.codec_config.as_ref().and_then(|c| c.frame_mbs_only),
                    "timingFps": t.timing_fps(),
                    "sttsFps": t.stts_fps(),
                    "sampleTableBitrate": t.sample_table_bitrate(),
                    "alphaCapable": t.alpha_capable,
                    "fullRange": colour.and_then(|c| c.full_range),
                })
            })
            .collect();
        return Ok(json!({
            "kind": "container properties", "format": "ISO-BMFF",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "major brand": info.major_brand,
            "compatible brands": info.compatible_brands,
            "timescale": info.timescale,
            "duration": info.duration,
            "estimated duration": info.duration_millis,
            "video track count": info.video_tracks,
            "audio track count": info.audio_tracks,
            "subtitle track count": info.subtitle_tracks,
            "video codecs": info.video_codecs,
            "audio codecs": info.audio_codecs,
            "subtitleCodecs": info.subtitle_codecs,
            "videoColour": video_colour,
            "audioTracks": audio_tracks,
            "videoTracks": video_tracks,
        }));
    }
    if let Ok(info) = wav::probe_wav(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "WAV",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "format tag": info.format_tag, "channels": info.channels,
            "sample rate": info.sample_rate, "bits per sample": info.bits_per_sample,
            "data bytes": info.data_bytes, "estimated duration": info.duration_millis,
            "video track count": 0, "audio track count": 1, "subtitle track count": 0,
        }));
    }
    if let Ok(info) = mpegts::probe_ts(bytes) {
        let streams: Vec<Value> = info
            .streams
            .iter()
            .map(|s| {
                let descriptors: Vec<Value> = s
                    .descriptors
                    .iter()
                    .map(|d| {
                        json!({
                            "tag": d.tag,
                            "length": d.length,
                            "name": d.name,
                            "languages": d.languages,
                            "registration": d.registration,
                            "raw": d.raw_hex,
                        })
                    })
                    .collect();
                json!({
                    "program": s.program,
                    "pid": s.pid,
                    "streamType": s.stream_type,
                    "codec": s.codec,
                    "kind": s.kind,
                    "languages": s.languages,
                    "registration": s.registration,
                    "pesPackets": s.pes_packets,
                    "descriptors": descriptors,
                })
            })
            .collect();
        let pes_counts: Vec<Value> = info
            .pes_counts
            .iter()
            .map(|c| json!({"pid": c.pid, "packets": c.packets}))
            .collect();
        return Ok(json!({
            "kind": "container properties", "format": "MPEG-TS",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "packets": info.packets, "programs": info.programs,
            "video track count": info.video_streams,
            "audio track count": info.audio_streams,
            "subtitle track count": info.subtitle_streams,
            "pmtPids": info.pmt_pids,
            "pcrPid": info.pcr_pid,
            "pcrSamples": info.pcr_samples,
            "pcrMin90k": info.pcr_min_90k,
            "pcrMax90k": info.pcr_max_90k,
            "pesPackets": info.pes_packets,
            "pesCounts": pes_counts,
            "streams": streams,
            "scte35": {
                "present": info.scte35_packets > 0 || info.streams.iter().any(|s| s.kind == "scte35"),
                "packets": info.scte35_packets,
                "events": info.scte35_events,
            },
        }));
    }
    if let Ok(info) = avi::probe_avi(bytes) {
        let audio_tracks: Vec<Value> = info
            .audio_track_info
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "track": i + 1,
                    "formatTag": t.format_tag,
                    "channels": t.channels,
                    "sampleRate": t.sample_rate,
                    "bitsPerSample": t.bits_per_sample,
                })
            })
            .collect();
        return Ok(json!({
            "kind": "container properties", "format": "AVI",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "width": info.width, "height": info.height,
            "microseconds per frame": info.microseconds_per_frame,
            "total frames": info.total_frames,
            "estimated duration": info.duration_millis,
            "video track count": info.video_streams,
            "audio track count": info.audio_streams,
            "subtitle track count": info.text_streams,
            "videoCodec": info.video_codec,
            "audioTracks": audio_tracks,
        }));
    }
    if let Ok(info) = ebml::probe_ebml(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "Matroska",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "doc type": info.doc_type, "timecode scale": info.timecode_scale,
            "duration": info.duration_units, "estimated duration": info.duration_millis,
            "video track count": info.video_tracks,
            "audio track count": info.audio_tracks,
            "subtitle track count": info.subtitle_tracks,
        }));
    }
    if let Ok(info) = mpegps::probe_mpegps(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "MPEG-PS",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "pack headers": info.pack_headers,
            "system headers": info.system_headers,
            "program stream maps": info.program_stream_maps,
            "PES packets": info.pes_packets,
            "padding packets": info.padding_packets,
            "mux rate": info.mux_rate,
            "stream payload bytes": info.stream_payload_bytes,
            "video payload bytes": info.video_payload_bytes,
            "audio payload bytes": info.audio_payload_bytes,
            "video track count": info.video_streams,
            "audio track count": info.audio_streams,
            "subtitle track count": 0,
            "stream counts": info.stream_counts.iter().map(|(id, n)| json!({"streamId": format!("0x{id:02X}"), "packets": n})).collect::<Vec<_>>(),
        }));
    }
    if let Ok(info) = asf::probe_asf(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "ASF",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "header size": info.header_size,
            "header objects": info.header_objects,
            "file size": info.file_size,
            "creation date": info.creation_date,
            "data packets": info.data_packets_count,
            "play duration (100ns)": info.play_duration_100ns,
            "send duration (100ns)": info.send_duration_100ns,
            "preroll (ms)": info.preroll_ms,
            "estimated duration": info.duration_millis,
            "flags": info.flags,
            "min packet size": info.min_packet_size,
            "max packet size": info.max_packet_size,
            "max bitrate": info.max_bitrate,
            "video track count": info.video_streams,
            "audio track count": info.audio_streams,
            "subtitle track count": 0,
            "other streams": info.other_streams,
            "header extension": info.has_header_extension,
            "data object offset": info.data_object_offset,
            "video": { "width": info.video_width, "height": info.video_height },
            "audio": {
                "channels": info.audio_channels,
                "sampleRate": info.audio_sample_rate,
                "bitsPerSample": info.audio_bits_per_sample,
            },
        }));
    }
    if let Ok(info) = mxf::probe_mxf(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "MXF",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "mxf version": format!("{}.{}", info.major_version, info.minor_version),
            "kag size": info.kag_size,
            "operational pattern": info.operational_pattern_name,
            "operational pattern ul": info.operational_pattern,
            "essence containers": info.essence_containers,
            "klv packets": info.klv_packets,
            "partition packs": info.partition_packs,
            "body partitions": info.body_partitions,
            "footer partitions": info.footer_partitions,
            "footer partition offset": info.footer_partition,
            "video track count": info.video_track_count(),
            "audio track count": info.audio_track_count(),
            "subtitle track count": 0,
            "descriptors": {
                "cdci": info.cdci_descriptors,
                "rgba": info.rgba_descriptors,
                "pcm": info.pcm_descriptors,
                "wave": info.wave_descriptors,
                "mpeg2": info.mpeg2_descriptors,
                "avc": info.avc_descriptors,
                "multiple": info.multiple_descriptors,
                "file": info.file_descriptors,
            },
            "primer pack": info.has_primer_pack,
            "sequences": info.sequences,
            "source clips": info.source_clips,
        }));
    }
    if let Ok(info) = gxf::probe_gxf(bytes) {
        let tracks: Vec<Value> = info
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                json!({
                    "index": i,
                    "type": t.track_type,
                    "id": t.track_id,
                    "media": t.media,
                    "fps": if t.fps_den > 0 { format!("{}/{}", t.fps_num, t.fps_den) } else { String::new() },
                    "lines": t.lines,
                    "name": t.name,
                })
            })
            .collect();
        return Ok(json!({
            "kind": "container properties", "format": "GXF",
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(),
            "material name": info.material_name,
            "first field": info.first_field,
            "last field": info.last_field,
            "material size": info.material_size,
            "fps": format!("{}/{}", info.fps_num, info.fps_den),
            "video track count": info.video_tracks,
            "audio track count": info.audio_tracks,
            "subtitle track count": 0,
            "media packets": info.media_packets,
            "has eos": info.has_eos,
            "tracks": tracks,
        }));
    }
    if let Ok(img) = image::probe_image(bytes) {
        return Ok(json!({
            "kind": "image properties", "format": img.format,
            "path": path,
            "file name": file_name(path),
            "size": bytes.len(), "width": img.width, "height": img.height,
        }));
    }
    Err("unrecognised or malformed media".into())
}

/// Run the v1 analysis providers over `bytes` and return the `kind: analysis` report.
pub fn analysis_report(path: &str, bytes: &[u8]) -> Value {
    let engine = AnalysisEngine::v1();
    let ctx = AnalysisContext::new(path, bytes);
    let findings = engine.run(&ctx);
    json!({
        "kind": "analysis",
        "path": path,
        "providers": engine.provider_names(),
        "finding count": findings.len(),
        "findings": findings.iter().map(|f| f.to_json()).collect::<Vec<_>>(),
    })
}

/// Tone-map encoded RGB (`0..1`) for `"pq"` or `"hlg"` (case-insensitive) with the
/// default [`ToneMapConfig`] and return the `kind: hdr tone map` report.
pub fn hdr_report(transfer: &str, rgb: [f32; 3]) -> Result<Value, String> {
    let cfg = ToneMapConfig::default();
    let (transfer, output) = match transfer.to_ascii_lowercase().as_str() {
        "pq" => ("pq", hdr::tone_map_pq_to_sdr(rgb, &cfg)),
        "hlg" => ("hlg", hdr::tone_map_hlg_to_sdr(rgb, &cfg)),
        _ => return Err("transfer must be pq or hlg".into()),
    };
    Ok(json!({
        "kind": "hdr tone map",
        "transfer": transfer,
        "input": rgb,
        "output": output,
        "config": {
            "max_display_luminance": cfg.max_display_luminance,
            "hlg_gamma": cfg.hlg_gamma,
            "view_exposure_gain": cfg.view_exposure_gain,
        },
    }))
}
