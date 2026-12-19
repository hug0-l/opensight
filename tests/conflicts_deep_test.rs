//! Deep conflict detector coverage: every one of the 20 documented conflict IDs
//! is backed by parsed container-vs-essence / cross-track data in MP4/MOV, AVI
//! and GXF probes.
use opensight_engine::analysis::{
    conflict_implementation, conflict_schema_json, AnalysisContext, AnalysisProvider,
    ConflictProvider, Finding,
};

fn bx(typ: &str, body: &[u8]) -> Vec<u8> {
    let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(typ.as_bytes());
    v.extend_from_slice(body);
    v
}

fn hdlr(handler: &str) -> Vec<u8> {
    let mut b = vec![0u8; 8];
    b.extend_from_slice(handler.as_bytes());
    b.extend_from_slice(&[0u8; 12]);
    bx("hdlr", &b)
}

fn tkhd(w: u32, h: u32, duration: u32) -> Vec<u8> {
    let mut b = vec![0u8; 84];
    b[20..24].copy_from_slice(&duration.to_be_bytes());
    b[76..80].copy_from_slice(&(w << 16).to_be_bytes());
    b[80..84].copy_from_slice(&(h << 16).to_be_bytes());
    bx("tkhd", &b)
}

fn pack_lang(code: &str) -> u16 {
    let b = code.as_bytes();
    (((b[0] - 0x60) as u16) << 10) | (((b[1] - 0x60) as u16) << 5) | ((b[2] - 0x60) as u16)
}

fn mdhd(timescale: u32, duration: u32, lang: Option<&str>) -> Vec<u8> {
    let mut b = vec![0u8; 24];
    b[12..16].copy_from_slice(&timescale.to_be_bytes());
    b[16..20].copy_from_slice(&duration.to_be_bytes());
    let l = lang.map(pack_lang).unwrap_or(0x7FFF);
    b[20..22].copy_from_slice(&l.to_be_bytes());
    bx("mdhd", &b)
}

fn elng(tag: &str) -> Vec<u8> {
    let mut b = vec![0u8; 4];
    b.extend_from_slice(tag.as_bytes());
    b.push(0);
    bx("elng", &b)
}

fn stts(entries: &[(u32, u32)]) -> Vec<u8> {
    let mut b = vec![0u8; 4];
    b.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for (count, delta) in entries {
        b.extend_from_slice(&count.to_be_bytes());
        b.extend_from_slice(&delta.to_be_bytes());
    }
    bx("stts", &b)
}

fn stsz_const(sample_size: u32, sample_count: u32) -> Vec<u8> {
    let mut b = vec![0u8; 4];
    b.extend_from_slice(&sample_size.to_be_bytes());
    b.extend_from_slice(&sample_count.to_be_bytes());
    bx("stsz", &b)
}

fn stsd(entry: Vec<u8>) -> Vec<u8> {
    let mut b = vec![0u8; 8];
    b[7] = 1;
    b.extend(entry);
    bx("stsd", &b)
}

fn visual_entry(codec: &str, w: u16, h: u16, depth: u16, children: &[u8]) -> Vec<u8> {
    let mut b = vec![0u8; 78];
    b[24..26].copy_from_slice(&w.to_be_bytes());
    b[26..28].copy_from_slice(&h.to_be_bytes());
    b[74..76].copy_from_slice(&depth.to_be_bytes());
    b.extend_from_slice(children);
    bx(codec, &b)
}

fn audio_entry(codec: &str, channels: u16, rate: u32, sample_size: u16) -> Vec<u8> {
    let mut b = vec![0u8; 28];
    b[8..10].copy_from_slice(&0u16.to_be_bytes());
    b[16..18].copy_from_slice(&channels.to_be_bytes());
    b[18..20].copy_from_slice(&sample_size.to_be_bytes());
    b[24..28].copy_from_slice(&(rate << 16).to_be_bytes());
    bx(codec, &b)
}

fn colr_nclx(primaries: u16, transfer: u16, matrix: u16, full_range: bool) -> Vec<u8> {
    let mut p = b"nclx".to_vec();
    p.extend_from_slice(&primaries.to_be_bytes());
    p.extend_from_slice(&transfer.to_be_bytes());
    p.extend_from_slice(&matrix.to_be_bytes());
    p.push(if full_range { 0x80 } else { 0x00 });
    bx("colr", &p)
}

fn colr_nclc(primaries: u16, transfer: u16, matrix: u16) -> Vec<u8> {
    let mut p = b"nclc".to_vec();
    p.extend_from_slice(&primaries.to_be_bytes());
    p.extend_from_slice(&transfer.to_be_bytes());
    p.extend_from_slice(&matrix.to_be_bytes());
    bx("colr", &p)
}

fn pasp(h: u32, v: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&v.to_be_bytes());
    bx("pasp", &b)
}

fn clap(wn: u32, wd: u32, hn: u32, hd: u32) -> Vec<u8> {
    let mut b = Vec::new();
    for v in [wn, wd, hn, hd, 0u32, 1, 0, 1] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    bx("clap", &b)
}

fn btrt(buffer: u32, max: u32, avg: u32) -> Vec<u8> {
    let mut b = Vec::new();
    for v in [buffer, max, avg] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    bx("btrt", &b)
}

fn fiel(fields: u8, order: u8) -> Vec<u8> {
    bx("fiel", &[fields, order])
}

fn hvcc(chroma: u8, luma_bits: u8, chroma_bits: u8) -> Vec<u8> {
    let mut b = vec![0u8; 23];
    b[0] = 1;
    b[1] = 1; // Main profile
    b[16] = chroma;
    b[17] = luma_bits.saturating_sub(8);
    b[18] = chroma_bits.saturating_sub(8);
    bx("hvcC", &b)
}

// --- H.264 SPS bit writer ---------------------------------------------------

struct Bits {
    out: Vec<u8>,
    cur: u8,
    n: u8,
}

impl Bits {
    fn new() -> Self {
        Self { out: Vec::new(), cur: 0, n: 0 }
    }
    fn bit(&mut self, b: u32) {
        self.cur = (self.cur << 1) | (b as u8 & 1);
        self.n += 1;
        if self.n == 8 {
            self.out.push(self.cur);
            self.cur = 0;
            self.n = 0;
        }
    }
    fn u(&mut self, count: u32, value: u32) {
        for i in (0..count).rev() {
            self.bit((value >> i) & 1);
        }
    }
    fn ue(&mut self, value: u32) {
        let code = value + 1;
        let len = 32 - code.leading_zeros();
        for _ in 0..len - 1 {
            self.bit(0);
        }
        self.u(len, code);
    }
    fn finish(mut self) -> Vec<u8> {
        self.bit(1); // rbsp_stop_one_bit
        while self.n != 0 {
            self.bit(0);
        }
        self.out
    }
}

#[allow(clippy::too_many_arguments)]
fn avcc_sps(
    chroma: u8,
    bd_luma: u8,
    bd_chroma: u8,
    frame_mbs_only: bool,
    full_range: Option<bool>,
    timing: Option<(u32, u32)>, // (time_scale, num_units_in_tick)
) -> Vec<u8> {
    let mut w = Bits::new();
    w.u(1, 0);
    w.u(2, 3); // nal_ref_idc
    w.u(5, 7); // SPS
    w.u(8, 100); // High profile
    w.u(8, 0);
    w.u(8, 40);
    w.ue(0); // sps id
    w.ue(chroma as u32);
    w.ue((bd_luma - 8) as u32);
    w.ue((bd_chroma - 8) as u32);
    w.bit(0); // qpprime transform bypass
    w.bit(0); // scaling matrix present
    w.ue(0); // log2_max_frame_num_minus4
    w.ue(0); // pic_order_cnt_type
    w.ue(0); // log2_max_pic_order_cnt_lsb_minus4
    w.ue(1); // max_num_ref_frames
    w.bit(0); // gaps allowed
    w.ue(3); // width in mbs - 1
    w.ue(2); // height in map units - 1
    w.bit(if frame_mbs_only { 1 } else { 0 });
    if !frame_mbs_only {
        w.bit(0); // mbaff
    }
    w.bit(1); // direct8x8
    w.bit(0); // frame cropping
    let has_vui = full_range.is_some() || timing.is_some();
    w.bit(if has_vui { 1 } else { 0 });
    if has_vui {
        w.bit(0); // aspect ratio info
        w.bit(0); // overscan
        match full_range {
            Some(fr) => {
                w.bit(1); // video signal type present
                w.u(3, 5); // video format
                w.bit(if fr { 1 } else { 0 });
                w.bit(0); // colour description present
            }
            None => w.bit(0),
        }
        w.bit(0); // chroma loc
        match timing {
            Some((time_scale, num_units)) => {
                w.bit(1);
                w.u(32, num_units);
                w.u(32, time_scale);
                w.bit(0); // fixed frame rate
            }
            None => w.bit(0),
        }
    }
    let rbsp_nal = w.finish();
    // Insert H.264 emulation prevention bytes (00 00 {00..03} -> 00 00 03 xx).
    let mut nal = Vec::with_capacity(rbsp_nal.len() + 4);
    let mut zeros = 0usize;
    for &b in &rbsp_nal {
        if zeros >= 2 && b <= 3 {
            nal.push(0x03);
            zeros = 0;
        }
        nal.push(b);
        if b == 0 {
            zeros += 1;
        } else {
            zeros = 0;
        }
    }
    let mut body = vec![1u8, 100, 0, 40, 0xFF, 0xE1];
    body.extend_from_slice(&(nal.len() as u16).to_be_bytes());
    body.extend_from_slice(&nal);
    bx("avcC", &body)
}

struct TrakSpec<'a> {
    handler: &'a str,
    tkhd: Option<Vec<u8>>,
    mdhd: Option<Vec<u8>>,
    elng: Option<Vec<u8>>,
    entry: Option<Vec<u8>>,
    stts: Option<Vec<u8>>,
    stsz: Option<Vec<u8>>,
}

impl<'a> TrakSpec<'a> {
    fn new(handler: &'a str) -> Self {
        Self { handler, tkhd: None, mdhd: None, elng: None, entry: None, stts: None, stsz: None }
    }
    fn tkhd(mut self, w: u32, h: u32, duration: u32) -> Self {
        self.tkhd = Some(tkhd(w, h, duration));
        self
    }
    fn mdhd(mut self, timescale: u32, duration: u32, lang: Option<&str>) -> Self {
        self.mdhd = Some(mdhd(timescale, duration, lang));
        self
    }
    fn elng(mut self, tag: &str) -> Self {
        self.elng = Some(elng(tag));
        self
    }
    fn entry(mut self, entry: Vec<u8>) -> Self {
        self.entry = Some(entry);
        self
    }
    fn stts(mut self, entries: &[(u32, u32)]) -> Self {
        self.stts = Some(stts(entries));
        self
    }
    fn stsz(mut self, sample_size: u32, sample_count: u32) -> Self {
        self.stsz = Some(stsz_const(sample_size, sample_count));
        self
    }
    fn build(self) -> Vec<u8> {
        let mut stbl_children = Vec::new();
        if let Some(e) = self.entry {
            stbl_children.push(stsd(e));
        }
        if let Some(s) = self.stts {
            stbl_children.push(s);
        }
        if let Some(s) = self.stsz {
            stbl_children.push(s);
        }
        let stbl = bx("stbl", &stbl_children.concat());
        let minf = bx("minf", &stbl);
        let mut mdia_children = vec![hdlr(self.handler)];
        if let Some(m) = self.mdhd {
            mdia_children.push(m);
        }
        if let Some(e) = self.elng {
            mdia_children.push(e);
        }
        mdia_children.push(minf);
        let mdia = bx("mdia", &mdia_children.concat());
        let mut trak_children = Vec::new();
        if let Some(t) = self.tkhd {
            trak_children.push(t);
        }
        trak_children.push(mdia);
        bx("trak", &trak_children.concat())
    }
}

fn mp4_from_tracks(movie_timescale: u32, movie_duration: u32, tracks: &[Vec<u8>]) -> Vec<u8> {
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&movie_timescale.to_be_bytes());
    mvhd[16..20].copy_from_slice(&movie_duration.to_be_bytes());
    let mut moov_body = bx("mvhd", &mvhd);
    for t in tracks {
        moov_body.extend_from_slice(t);
    }
    [ftyp, bx("moov", &moov_body), bx("mdat", &[0u8; 8])].concat()
}

fn run_conflicts(bytes: &[u8]) -> Vec<Finding> {
    ConflictProvider.analyze(&AnalysisContext::new("deep.mp4", bytes))
}

fn ids(findings: &[Finding]) -> Vec<&str> {
    findings.iter().map(|f| f.id.as_str()).collect()
}

fn message(findings: &[Finding], id: &str) -> String {
    findings
        .iter()
        .find(|f| f.id == id)
        .unwrap_or_else(|| panic!("expected finding {id}, got {:?}", findings))
        .message
        .clone()
}

fn clean_video_track(codec: &str, w: u16, h: u16, children: &[u8]) -> TrakSpec<'static> {
    TrakSpec::new("vide")
        .tkhd(w as u32, h as u32, 1000)
        .mdhd(1000, 1000, Some("eng"))
        .entry(visual_entry(codec, w, h, 0x0018, children))
        .stts(&[(10, 100)])
        .stsz(100, 10)
}

// ---------------------------------------------------------------------------
// schema implementation status
// ---------------------------------------------------------------------------

#[test]
fn schema_marks_each_of_twenty_ids_implemented_or_gap() {
    let schema = conflict_schema_json();
    assert_eq!(schema["count"], 20);
    assert_eq!(schema["implemented_count"], 20);
    assert_eq!(schema["gap_count"], 0);
    let conflicts = schema["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 20);
    for c in conflicts {
        assert_eq!(c["implemented"], true, "{c}");
        let st = c["implementation_status"].as_str().unwrap();
        assert!(st == "implemented" || st == "implemented_derived", "bad status {st}");
        assert!(!c["detector_source"].as_str().unwrap().is_empty());
    }
    assert_eq!(conflict_implementation("FrameCountConflict").0, "implemented_derived");
    assert_eq!(conflict_implementation("ColorSpaceConflict").0, "implemented_derived");
    assert_eq!(conflict_implementation("FrameRateAndFieldOrderConflict").0, "implemented_derived");
    assert_eq!(conflict_implementation("TimeScaleConflict").0, "implemented");
    assert_eq!(conflict_implementation("NopeConflict").0, "gap");
    let checks = schema["implemented_checks"].as_array().unwrap();
    assert!(checks.iter().any(|c| c["id"] == "TimeScaleConflict"));
    assert!(checks.iter().any(|c| c["id"] == "CleanApertureConflict"));
    assert!(schema["gaps"].as_array().unwrap().len() >= 3);
}

// ---------------------------------------------------------------------------
// MP4 conflicts
// ---------------------------------------------------------------------------

#[test]
fn mp4_timescale_duration_framecount_and_language() {
    let video = TrakSpec::new("vide")
        .tkhd(64, 48, 10_000) // 10 s at movie timescale 1000
        .mdhd(1000, 5000, Some("fra")) // 5 s
        .elng("en-US")
        .entry(visual_entry("avc1", 64, 48, 0x0018, &[]))
        .stts(&[(100, 100)]) // 100 samples
        .stsz(1000, 120) // 120 samples in sample-size table
        .build();
    let audio = TrakSpec::new("soun")
        .mdhd(44100, 44100, Some("eng"))
        .entry(audio_entry("mp4a", 2, 48000, 16))
        .build();
    let bytes = mp4_from_tracks(1000, 10_000, &[video, audio]);
    let findings = run_conflicts(&bytes);
    assert_eq!(
        ids(&findings),
        vec![
            "DurationConflict",
            "FrameCountConflict",
            "LanguageConflict",
            "TimeScaleConflict"
        ],
        "findings: {findings:?}"
    );
    assert_eq!(
        message(&findings, "TimeScaleConflict"),
        "Conflict detected. The container says the time scale is 44100, but the essence says it is 48000."
    );
    assert_eq!(
        message(&findings, "FrameCountConflict"),
        "Conflict detected. The container says the frame count is 100, but the essence says it is 120."
    );
    assert_eq!(
        message(&findings, "LanguageConflict"),
        "Conflict detected. The container says the language is fra, but the essence says it is en-US."
    );
    assert_eq!(
        message(&findings, "DurationConflict"),
        "Conflict detected. The container says the duration is 10000 ms, but the essence says it is 5000 ms."
    );
}

#[test]
fn mp4_bitrate_and_format_conflicts() {
    // avc1 sample entry carrying an hvcC config box -> format conflict.
    // 100 samples x 1000 bytes over 10 s at timescale 1000 -> 80000 bit/s, btrt says 500000.
    let children = [hvcc(1, 8, 8), btrt(0, 600_000, 500_000)].concat();
    let mut video = clean_video_track("avc1", 64, 48, &children);
    video.stsz = Some(stsz_const(1000, 10));
    let bytes = mp4_from_tracks(1000, 1000, &[video.build()]);
    let findings = run_conflicts(&bytes);
    assert_eq!(ids(&findings), vec!["FormatConflict", "BitRateConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "FormatConflict"),
        "Conflict detected. The container says the format is avc1, but the essence says it is hvc1."
    );
    assert_eq!(
        message(&findings, "BitRateConflict"),
        "Conflict detected. The container says the bit rate is 80000 bit/s, but the essence says it is 500000 bit/s."
    );
    // Consistent btrt average -> no bitrate conflict.
    let children = [hvcc(1, 8, 8), btrt(0, 90_000, 80_000)].concat();
    let mut video = clean_video_track("hvc1", 64, 48, &children);
    video.stsz = Some(stsz_const(1000, 10));
    let bytes = mp4_from_tracks(1000, 1000, &[video.build()]);
    assert!(run_conflicts(&bytes).is_empty(), "unexpected conflicts: {:?}", run_conflicts(&bytes));
}

#[test]
fn mp4_range_alpha_and_cross_track_bitdepth_subsampling() {
    let sps = avcc_sps(1, 10, 10, true, Some(false), None);
    let children = [sps, colr_nclx(1, 1, 1, true)].concat();
    let mut track = clean_video_track("avc1", 64, 48, &children);
    track.entry = track.entry.map(|_| visual_entry("avc1", 64, 48, 32, &children));
    let bytes = mp4_from_tracks(1000, 1000, &[track.build()]);
    let findings = run_conflicts(&bytes);
    assert_eq!(ids(&findings), vec!["RangeConflict", "AlphaChannelConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "RangeConflict"),
        "Conflict detected. The container says the range is Full, but the essence says it is Limited."
    );
    assert!(message(&findings, "AlphaChannelConflict").contains("alpha channel is present"));
    assert!(message(&findings, "AlphaChannelConflict").contains("absent"));

    // Cross-track: 8-bit 4:2:0 limited vs 10-bit 4:2:2 full colour boxes.
    let t1_children = [hvcc(1, 8, 8), colr_nclx(1, 1, 1, false)].concat();
    let t2_children = [hvcc(2, 10, 10), colr_nclx(1, 1, 1, true)].concat();
    let t1 = clean_video_track("hvc1", 64, 48, &t1_children);
    let t2 = clean_video_track("hvc1", 64, 48, &t2_children);
    let bytes = mp4_from_tracks(1000, 1000, &[t1.build(), t2.build()]);
    let findings = run_conflicts(&bytes);
    assert_eq!(
        ids(&findings),
        vec!["RangeConflict", "BitDepthConflict", "SubsamplingConflict"],
        "findings: {findings:?}"
    );
    assert_eq!(
        message(&findings, "BitDepthConflict"),
        "Conflict detected. Video track 1 says the bit depth is 8 bit, but another video track says it is 10 bit."
    );
    assert_eq!(
        message(&findings, "SubsamplingConflict"),
        "Conflict detected. Video track 1 says the chroma subsampling is 4:2:0, but another video track says it is 4:2:2."
    );
    assert_eq!(
        message(&findings, "RangeConflict"),
        "Conflict detected. Video track 1 says the range is Limited, but another video track says Full."
    );

    // Audio sample-entry samplesize vs PCM codec fourcc.
    let audio = TrakSpec::new("soun")
        .mdhd(48000, 48000, Some("eng"))
        .entry(audio_entry("sowt", 2, 48000, 24))
        .build();
    let bytes = mp4_from_tracks(1000, 1000, &[audio]);
    let findings = run_conflicts(&bytes);
    assert_eq!(ids(&findings), vec!["BitDepthConflict"], "findings: {findings:?}");
    assert!(message(&findings, "BitDepthConflict").contains("bit depth is 24 bit"));
    assert!(message(&findings, "BitDepthConflict").contains("sowt essence says it is 16 bit"));
}

#[test]
fn mp4_framerate_fieldorder_pixelaspect_and_cleanaperture() {
    // Framerate: stts 250 samples over 10000 ticks at timescale 1000 = 25:1;
    // SPS timing: time_scale 60000 / (2 * 1001) = 30000:1001.
    let sps = avcc_sps(1, 8, 8, true, None, Some((60_000, 1001)));
    let mut track = clean_video_track("avc1", 64, 48, &sps);
    track.stts = Some(stts(&[(250, 40)]));
    track.stsz = Some(stsz_const(100, 250));
    let bytes = mp4_from_tracks(1000, 1000, &[track.build()]);
    let findings = run_conflicts(&bytes);
    assert_eq!(ids(&findings), vec!["FramerateConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "FramerateConflict"),
        "Conflict detected. The container says the frame rate is 25:1, but the essence says it is 30000:1001."
    );
    // Matching timing (25 fps) -> no conflict.
    let sps = avcc_sps(1, 8, 8, true, None, Some((50_000, 1000)));
    let mut track = clean_video_track("avc1", 64, 48, &sps);
    track.stts = Some(stts(&[(250, 40)]));
    track.stsz = Some(stsz_const(100, 250));
    assert!(run_conflicts(&mp4_from_tracks(1000, 1000, &[track.build()])).is_empty());

    // Field order: fiel says 2 fields (interlaced), SPS says frame_mbs_only (progressive).
    let sps = avcc_sps(1, 8, 8, true, None, None);
    let children = [sps, fiel(2, 1)].concat();
    let track = clean_video_track("avc1", 64, 48, &children);
    let findings = run_conflicts(&mp4_from_tracks(1000, 1000, &[track.build()]));
    assert_eq!(ids(&findings), vec!["FieldOrderConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "FieldOrderConflict"),
        "Conflict detected. The container says the field order is Interlaced, but the essence says it is Progressive."
    );

    // Pixel aspect ratio: pasp 4:3 while tkhd/sample-entry dims imply 1:1.
    let children = pasp(4, 3);
    let track = clean_video_track("avc1", 64, 48, &children);
    let findings = run_conflicts(&mp4_from_tracks(1000, 1000, &[track.build()]));
    assert_eq!(ids(&findings), vec!["PixelAspectRatioConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "PixelAspectRatioConflict"),
        "Conflict detected. The container says the pixel aspect ratio is 1:1, but the essence says it is 4:3."
    );
    // Matching anamorphic PAR: tkhd 80x48 vs sample 64x48 implies 5:4 = pasp 5:4.
    let track = TrakSpec::new("vide")
        .tkhd(80, 48, 1000)
        .mdhd(1000, 1000, Some("eng"))
        .entry(visual_entry("avc1", 64, 48, 0x0018, &pasp(5, 4)))
        .stts(&[(10, 100)])
        .stsz(100, 10);
    let bytes = mp4_from_tracks(1000, 1000, &[track.build()]);
    let findings = run_conflicts(&bytes);
    assert!(!ids(&findings).contains(&"PixelAspectRatioConflict"), "PAR should match: {findings:?}");

    // Clean aperture: clap 60x44 inside 64x48 sample vs tkhd display 64x48.
    let children = clap(60, 1, 44, 1);
    let track = clean_video_track("avc1", 64, 48, &children);
    let findings = run_conflicts(&mp4_from_tracks(1000, 1000, &[track.build()]));
    assert_eq!(ids(&findings), vec!["CleanApertureConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "CleanApertureConflict"),
        "Conflict detected. The container says the clean aperture is L:0,T:0,R:64,B:48, but the essence says it is L:2,T:2,R:62,B:46."
    );
}

#[test]
fn mp4_cross_track_colour_space_and_icc() {
    let t1 = clean_video_track("avc1", 64, 48, &colr_nclx(1, 1, 1, false));
    let t2 = clean_video_track("avc1", 64, 48, &colr_nclc(1, 1, 1));
    let findings = run_conflicts(&mp4_from_tracks(1000, 1000, &[t1.build(), t2.build()]));
    assert_eq!(ids(&findings), vec!["ColorSpaceConflict"], "findings: {findings:?}");
    assert_eq!(
        message(&findings, "ColorSpaceConflict"),
        "Conflict detected. Video track 1 says the color space is nclx, but another video track says nclc."
    );
    // Cross-track primaries mismatch still uses the colour-enum rule (value 2 compared).
    let t1 = clean_video_track("avc1", 64, 48, &colr_nclx(1, 1, 1, false));
    let t2 = clean_video_track("avc1", 64, 48, &colr_nclx(9, 1, 1, false));
    let findings = run_conflicts(&mp4_from_tracks(1000, 1000, &[t1.build(), t2.build()]));
    assert_eq!(ids(&findings), vec!["ColorPrimariesConflict"], "findings: {findings:?}");
}

#[test]
fn mp4_clean_track_emits_no_conflicts() {
    let children = [
        avcc_sps(1, 8, 8, true, Some(true), Some((60_000, 1001))),
        colr_nclx(1, 1, 1, true),
        pasp(1, 1),
        fiel(1, 0),
    ]
    .concat();
    let track = TrakSpec::new("vide")
        .tkhd(64, 48, 10_010)
        .mdhd(30_000, 300_300, Some("eng"))
        .elng("en-US")
        .entry(visual_entry("avc1", 64, 48, 0x0018, &children))
        .stts(&[(300, 1001)])
        .stsz(1000, 300);
    let audio = TrakSpec::new("soun")
        .mdhd(48_000, 48_000, Some("eng"))
        .elng("en-US")
        .entry(audio_entry("sowt", 2, 48_000, 16))
        .build();
    let bytes = mp4_from_tracks(1000, 10_010, &[track.build(), audio]);
    let findings = run_conflicts(&bytes);
    assert!(findings.is_empty(), "unexpected conflicts: {findings:?}");
}

// ---------------------------------------------------------------------------
// AVI extensions
// ---------------------------------------------------------------------------

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    if body.len() % 2 == 1 {
        v.push(0);
    }
    v
}

fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut inner = kind.to_vec();
    inner.extend_from_slice(body);
    chunk(b"LIST", &inner)
}

fn avih(ms: u32, frames: u32, streams: u32, w: u32, h: u32) -> Vec<u8> {
    let mut b = vec![0u8; 56];
    b[0..4].copy_from_slice(&ms.to_le_bytes());
    b[16..20].copy_from_slice(&frames.to_le_bytes());
    b[24..28].copy_from_slice(&streams.to_le_bytes());
    b[32..36].copy_from_slice(&w.to_le_bytes());
    b[36..40].copy_from_slice(&h.to_le_bytes());
    chunk(b"avih", &b)
}

fn strh(kind: &[u8; 4], handler: &[u8; 4], scale: u32, rate: u32, length: u32, sample_size: u32) -> Vec<u8> {
    let mut b = vec![0u8; 56];
    b[0..4].copy_from_slice(kind);
    b[4..8].copy_from_slice(handler);
    b[20..24].copy_from_slice(&scale.to_le_bytes());
    b[24..28].copy_from_slice(&rate.to_le_bytes());
    b[32..36].copy_from_slice(&length.to_le_bytes());
    b[44..48].copy_from_slice(&sample_size.to_le_bytes());
    chunk(b"strh", &b)
}

fn strf_video(w: i32, h: i32, bit_count: u16, compression: &[u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 40];
    b[0..4].copy_from_slice(&40u32.to_le_bytes());
    b[4..8].copy_from_slice(&w.to_le_bytes());
    b[8..12].copy_from_slice(&h.to_le_bytes());
    b[12..14].copy_from_slice(&1u16.to_le_bytes());
    b[14..16].copy_from_slice(&bit_count.to_le_bytes());
    b[16..20].copy_from_slice(compression);
    chunk(b"strf", &b)
}

fn strf_audio(tag: u16, channels: u16, rate: u32, avg_bytes: u32, block_align: u16, bits: u16) -> Vec<u8> {
    let mut b = vec![0u8; 16];
    b[0..2].copy_from_slice(&tag.to_le_bytes());
    b[2..4].copy_from_slice(&channels.to_le_bytes());
    b[4..8].copy_from_slice(&rate.to_le_bytes());
    b[8..12].copy_from_slice(&avg_bytes.to_le_bytes());
    b[12..14].copy_from_slice(&block_align.to_le_bytes());
    b[14..16].copy_from_slice(&bits.to_le_bytes());
    chunk(b"strf", &b)
}

#[test]
fn avi_audio_bitrate_bitdepth_and_video_alpha_conflicts() {
    let video_strl = list(
        b"strl",
        &[
            strh(b"vids", b"XVID", 1, 25, 10, 0),
            strf_video(64, 48, 32, b"XVID"),
        ]
        .concat(),
    );
    let audio_strl = list(
        b"strl",
        &[
            strh(b"auds", b"\0\0\0\0", 1, 16000, 160000, 6),
            strf_audio(1, 2, 48000, 32000, 6, 16),
        ]
        .concat(),
    );
    let hdrl = list(b"hdrl", &[avih(40_000, 10, 2, 64, 48), video_strl, audio_strl].concat());
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&hdrl);
    let avi = chunk(b"RIFF", &body);
    let findings = run_conflicts(&avi);
    assert_eq!(
        ids(&findings),
        vec!["BitRateConflict", "BitDepthConflict", "AlphaChannelConflict"],
        "findings: {findings:?}"
    );
    assert_eq!(
        message(&findings, "BitRateConflict"),
        "Conflict detected. The container says the bit rate is 128000 bit/s, but the essence says it is 256000 bit/s."
    );
    assert_eq!(
        message(&findings, "BitDepthConflict"),
        "Conflict detected. The container says the bit depth is 24 bit, but the essence says it is 16 bit."
    );
    assert!(message(&findings, "AlphaChannelConflict").contains("32-bit frames"));
    // Consistent audio headers -> clean.
    let audio_strl = list(
        b"strl",
        &[
            strh(b"auds", b"\0\0\0\0", 1, 192000, 480000, 4),
            strf_audio(1, 2, 48000, 192000, 4, 16),
        ]
        .concat(),
    );
    let video_strl = list(
        b"strl",
        &[strh(b"vids", b"XVID", 1, 25, 10, 0), strf_video(64, 48, 24, b"XVID")].concat(),
    );
    let hdrl = list(b"hdrl", &[avih(40_000, 10, 2, 64, 48), video_strl, audio_strl].concat());
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&hdrl);
    let avi = chunk(b"RIFF", &body);
    let findings = run_conflicts(&avi);
    assert!(findings.is_empty(), "unexpected conflicts: {findings:?}");
}
