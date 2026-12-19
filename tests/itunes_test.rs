//! Clean-room iTunes Store Package validator tests: documented rule/profile catalog,
//! package metadata checks, audio layout rules, profile-specific video/container rules,
//! JSON report, CLI `opensight itunes-validate` and HTTP `POST /api/itunes/validate`.
use std::process::Command;

use opensight_engine::analysis::Severity;
use opensight_engine::itunes::{
    profile_for, resolve_territory, rule, rules_for_profile, summary_line, validate_package,
    validation_report, AudioTrackSummary, ChapterSummary, MediaSummary, ScanOrder,
    SubtitleSummary, Violation, PROFILES, PROFILE_RULES, RULES, TERRITORIES,
    PACKAGE_NAME_CHARSET, PACKAGE_NAME_MESSAGE, PACKAGE_NAME_MIN_LEN,
};
use opensight_engine::ui::{Request, Response, UiState};
use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn pkg(profile: u8) -> Value {
    json!({
        "package_name": "My_Film_Package",
        "asset_type": "Feature",
        "provider_name": "Partner Label",
        "preview_territory": "Worldwide (WW)",
        "metadata_language": "en-US",
        "primary_asset_locale": "en-US",
        "primary_asset_name": "primary.mov",
        "profile": profile
    })
}

fn mv_media() -> MediaSummary {
    MediaSummary {
        container: Some("MPEG-2 Program Stream".into()),
        has_video: Some(true),
        has_audio: Some(true),
        video_codec: Some("MPEG-2".into()),
        width: Some(640),
        height: Some(480),
        crop_top: 0,
        crop_bottom: 0,
        display_aspect_ratio: Some("4:3".into()),
        pixel_aspect_ratio: Some("1:1".into()),
        chroma_subsampling: Some("4:2:0".into()),
        colorspace: Some("BT.601".into()),
        frame_rate: Some(29.97),
        scan_order: Some(ScanOrder::Progressive),
        audio_tracks: vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])],
        subtitles: vec![SubtitleSummary { format: "SCC".into(), title: None }],
        chapters: vec![ChapterSummary { title: "Start".into(), start_frame: Some(0), trimmed_off: false }],
    }
}

fn mv_hd_media() -> MediaSummary {
    MediaSummary {
        width: Some(1920),
        height: Some(1080),
        frame_rate: Some(25.0),
        scan_order: Some(ScanOrder::Progressive),
        audio_tracks: vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn tv_ntsc_media() -> MediaSummary {
    MediaSummary {
        container: Some("QuickTime MOV".into()),
        width: Some(720),
        height: Some(486),
        crop_top: 0,
        crop_bottom: 6,
        display_aspect_ratio: Some("16:9".into()),
        audio_tracks: vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn tv_pal_media() -> MediaSummary {
    MediaSummary {
        container: Some("QuickTime MOV".into()),
        width: Some(720),
        height: Some(576),
        display_aspect_ratio: Some("16:9".into()),
        frame_rate: Some(25.0),
        scan_order: Some(ScanOrder::Interlaced),
        audio_tracks: vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn tv_hd_media() -> MediaSummary {
    MediaSummary {
        container: Some("MOV".into()),
        width: Some(1920),
        height: Some(1080),
        colorspace: Some("BT.709".into()),
        frame_rate: Some(29.97),
        scan_order: Some(ScanOrder::Progressive),
        audio_tracks: vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn film_ntsc_media() -> MediaSummary {
    MediaSummary {
        container: Some("MPEG-2 Program Stream".into()),
        width: Some(720),
        height: Some(480),
        display_aspect_ratio: Some("4:3".into()),
        audio_tracks: vec![AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn film_pal_media() -> MediaSummary {
    MediaSummary {
        container: Some("MOV".into()),
        width: Some(720),
        height: Some(576),
        display_aspect_ratio: Some("16:9".into()),
        frame_rate: Some(25.0),
        scan_order: Some(ScanOrder::Progressive),
        audio_tracks: vec![AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn film_hd_media() -> MediaSummary {
    MediaSummary {
        container: Some("MOV".into()),
        video_codec: Some("ProRes 422 HQ".into()),
        width: Some(1920),
        height: Some(1080),
        colorspace: Some("BT.709".into()),
        frame_rate: Some(23.976),
        scan_order: Some(ScanOrder::Progressive),
        audio_tracks: vec![AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"])],
        ..MediaSummary::default()
    }
}

fn valid_media_for(profile: u8) -> MediaSummary {
    match profile {
        0 => mv_media(),
        1 => {
            // PAL music-video profile checks 25 fps.
            let mut m = mv_media();
            m.frame_rate = Some(25.0);
            m.scan_order = Some(ScanOrder::Progressive);
            m
        }
        2 => mv_hd_media(),
        3 => tv_ntsc_media(),
        4 => tv_pal_media(),
        5 => tv_hd_media(),
        6 => film_ntsc_media(),
        7 => film_pal_media(),
        8 => film_hd_media(),
        other => panic!("no fixture for profile {other}"),
    }
}

fn ids(violations: &[Violation]) -> Vec<&str> {
    violations.iter().map(|v| v.id).collect()
}

fn message(violations: &[Violation], id: &str) -> String {
    violations
        .iter()
        .find(|v| v.id == id)
        .unwrap_or_else(|| panic!("expected violation {id}, got {:?}", ids(violations)))
        .message
        .clone()
}

fn check(profile: u8, media: &MediaSummary) -> Vec<Violation> {
    validate_package(&pkg(profile), Some(media))
}

fn post(path: &str, body: Value) -> Request {
    Request { method: "POST".into(), path: path.into(), body: serde_json::to_vec(&body).unwrap(), headers: Vec::new() }
}

fn body_json(resp: &Response) -> Value {
    serde_json::from_slice(&resp.body).expect("response body is JSON")
}

fn media_json_mv() -> Value {
    json!({
        "container": "MPEG-2 Program Stream",
        "has_video": true,
        "has_audio": true,
        "video_codec": "MPEG-2",
        "width": 640,
        "height": 480,
        "crop_top": 0,
        "crop_bottom": 0,
        "display_aspect_ratio": "4:3",
        "pixel_aspect_ratio": "1:1",
        "chroma_subsampling": "4:2:0",
        "colorspace": "BT.601",
        "frame_rate": 29.97,
        "scan_order": "progressive",
        "audio": [{
            "label": "1", "channels": 2, "sample_rate": 48000, "bit_depth": 16,
            "codec": "MPEG-1 Layer II", "speaker_labels": ["L", "R"], "in_primary_file": true
        }],
        "subtitles": [{ "format": "SCC" }],
        "chapters": [{ "title": "Start", "start_frame": 0, "trimmed_off": false }]
    })
}

// ---------------------------------------------------------------------------
// documented catalog
// ---------------------------------------------------------------------------

#[test]
fn catalog_contains_nine_profiles_and_all_69_documented_rules() {
    // Nine iTunes profiles, tags 0..8, names as in itunesvalidation.xml.
    let expected = [
        (0u8, "Music Video (NTSC)"),
        (1, "Music Video (PAL)"),
        (2, "Music Video (HD)"),
        (3, "Television (NTSC)"),
        (4, "Television (PAL)"),
        (5, "Television (HD)"),
        (6, "Film (NTSC)"),
        (7, "Film (PAL)"),
        (8, "Film (HD)"),
    ];
    assert_eq!(PROFILES.len(), 9);
    for (i, (tag, name)) in expected.iter().enumerate() {
        assert_eq!(PROFILES[i].tag, *tag);
        assert_eq!(PROFILES[i].name, *name);
    }

    // 69 documented validation strings (2 summary + 67 messages).
    assert_eq!(RULES.len(), 69);
    let mut keys: Vec<&str> = RULES.iter().map(|r| r.id).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), 69, "rule ids must be unique");

    // A few verbatim documented strings.
    assert_eq!(rule("must-have-video").unwrap().message, "There must be video.");
    assert_eq!(rule("audio-min-48khz").unwrap().message, "The audio in track %1$s must be at least 48kHz.");
    assert_eq!(
        rule("audio-track-count-options").unwrap().message,
        "The number of audio tracks does not match one of the six supported options (1, 2, 3, 7, 8)."
    );
    assert_eq!(rule("audio-track-count-options").unwrap().offset, 7729952);
    assert_eq!(
        rule("pal-width-740").unwrap().message,
        "The encoded video width must be 740."
    );
    assert_eq!(rule("pal-width-740").unwrap().offset, 7731840);
    assert_eq!(
        rule("mv-no-prores").unwrap().message,
        "Switch does not currently support ProRes in an MPEG-2 Program Stream, which is required for this profile."
    );
    assert_eq!(
        rule("video-codec-must-be").unwrap().message,
        "The video codec must be %1$s."
    );

    // The four "…:"-abbreviated evidence literals are expanded in `message` while
    // `evidence_text` keeps the payload form verbatim.
    for (id, evidence, expanded) in [
        ("speaker-label-right", "…: Right.", "The speaker label for the audio channel in track '%1$s' should be: Right."),
        ("speaker-labels-lt-rt", "…: Lt, Rt.", "The speaker labels for the audio channels in track '%1$s' should be: Lt, Rt."),
        ("speaker-label-left-total", "…: Left Total.", "The speaker label for the audio channel in track '%1$s' should be: Left Total."),
        ("speaker-label-right-total", "…: Right Total.", "The speaker label for the audio channel in track '%1$s' should be: Right Total."),
    ] {
        let r = rule(id).unwrap();
        assert_eq!(r.evidence_text, evidence, "{id} evidence_text");
        assert_eq!(r.message, expanded, "{id} message");
        assert!(r.expanded, "{id} expanded flag");
    }
    assert_eq!(RULES.iter().filter(|r| r.expanded).count(), 4);

    // Two distinct HD frame-rate list literals: 29.97 interlaced (7731264) and
    // 29.97 interlaced or progressive (7732368).
    let hd_fps = rule("hd-fps-options").unwrap();
    assert_eq!(hd_fps.offset, 7731264);
    assert_eq!(
        hd_fps.message,
        "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced)."
    );
    let hd_fps_2 = rule("hd-fps-options-2").unwrap();
    assert_eq!(hd_fps_2.offset, 7732368);
    assert_eq!(
        hd_fps_2.message,
        "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced or progressive)."
    );
    // RULES is ordered by the original executable offset.
    let offsets: Vec<u32> = RULES.iter().map(|r| r.offset).collect();
    let mut sorted = offsets.clone();
    sorted.sort_unstable();
    assert_eq!(offsets, sorted, "RULES must be ordered by Switch.exe offset");
    assert_eq!(offsets.first(), Some(&7727392));
    assert_eq!(offsets.last(), Some(&7732736));

    // Summary strings use documented wording.
    assert_eq!(summary_line(0), "0 problems found.");
    assert_eq!(summary_line(1), "1 problem found.");
    assert_eq!(summary_line(7), "7 problems found.");
    assert_eq!(rule("summary-one-problem").unwrap().message, "1 problem found.");
    assert_eq!(rule("summary-n-problems").unwrap().message, "%1$d problems found.");

    // Every profile has an explicit inferred rule binding (nine rows, all rule ids valid).
    assert_eq!(PROFILE_RULES.len(), 9);
    let mut total_bound = 0usize;
    for (tag, rules) in PROFILE_RULES.iter().enumerate() {
        assert_eq!(rules_for_profile(tag as u8), Some(*rules));
        for id in *rules {
            assert!(rule(id).is_some(), "profile {tag} binds unknown rule {id}");
            total_bound += 1;
        }
    }
    assert!(total_bound > 50);
    assert_eq!(rules_for_profile(9), None);
}

#[test]
fn territory_catalog_matches_documented_shape() {
    assert_eq!(TERRITORIES.len(), 250);
    assert_eq!(TERRITORIES[0].code, "WW");
    assert_eq!(TERRITORIES[0].label(), "Worldwide (WW)");
    assert_eq!(TERRITORIES[1].code, "AD");
    assert_eq!(TERRITORIES[1].label(), "Andorra (AD)");
    assert_eq!(TERRITORIES[249].code, "ZW");
    assert_eq!(TERRITORIES[249].label(), "Zimbabwe (ZW)");
    // alpha-2 codes strictly ascending after WW, all unique.
    let mut codes: Vec<&str> = TERRITORIES[1..].iter().map(|t| t.code).collect();
    let sorted = {
        let mut c = codes.clone();
        c.sort_unstable();
        c
    };
    assert_eq!(codes, sorted);
    codes.dedup();
    assert_eq!(codes.len(), 249);
    assert!(TERRITORIES.iter().all(|t| (t.code == "WW" && t.name == "Worldwide") || (t.code.len() == 2 && t.name.len() > 1)));

    assert_eq!(resolve_territory("Worldwide (WW)").unwrap().code, "WW");
    assert_eq!(resolve_territory("United States (US)").unwrap().code, "US");
    assert_eq!(resolve_territory("us").unwrap().code, "US");
    assert_eq!(resolve_territory("Japan").unwrap().code, "JP");
    assert_eq!(resolve_territory("Andorra (AD)").unwrap().code, "AD");
    assert_eq!(resolve_territory("Zimbabwe (ZW)").unwrap().code, "ZW");
    for bad in ["", "   ", "Atlantis (XX)", "XX", "Not A Territory", "United States (ZZ)"] {
        assert!(resolve_territory(bad).is_none(), "territory {bad:?} should be rejected");
    }
}

#[test]
fn profile_lookup_accepts_tags_names_and_numeric_strings() {
    assert_eq!(profile_for(&pkg(0)).unwrap().tag, 0);
    assert_eq!(profile_for(&pkg(8)).unwrap().name, "Film (HD)");
    for (tag, spec) in PROFILES.iter().enumerate() {
        assert_eq!(profile_for(&json!({ "profile": spec.name })).unwrap().tag, tag as u8);
        assert_eq!(profile_for(&json!({ "profile": spec.name.to_uppercase() })).unwrap().tag, tag as u8);
        assert_eq!(profile_for(&json!({ "profile": tag.to_string() })).unwrap().tag, tag as u8);
    }
    assert_eq!(profile_for(&json!({ "profile": "music-video_ntsc" })).unwrap().tag, 0);
    for bad in [json!({}), json!({ "profile": 9 }), json!({ "profile": -1 }), json!({ "profile": "Music Video" }), json!({ "profile": true })] {
        assert!(profile_for(&bad).is_none(), "profile {bad:?} should be rejected");
    }
}

// ---------------------------------------------------------------------------
// valid fixtures for all nine profiles
// ---------------------------------------------------------------------------

#[test]
fn valid_packages_pass_for_all_nine_profiles() {
    for profile in 0..=8u8 {
        let media = valid_media_for(profile);
        let violations = check(profile, &media);
        if profile == 2 {
            // Recovered quirk: Music Video (HD) unconditionally adds mv-no-prores
            // once a primary video exists, so this profile can never validate cleanly.
            assert!(ids(&violations).contains(&"mv-no-prores"), "{violations:#?}");
            continue;
        }
        assert!(
            violations.is_empty(),
            "profile {profile} ({}) should validate cleanly, got: {:#?}",
            PROFILES[profile as usize].name,
            violations
        );
    }
}

#[test]
fn package_metadata_alone_validates_without_media() {
    assert!(validate_package(&pkg(0), None).is_empty());
    assert!(validate_package(&pkg(8), None).is_empty());
    // Media checks are skipped, so bad media does not matter when media is None.
    let mut broken = mv_media();
    broken.width = Some(1);
    broken.audio_tracks.clear();
    assert!(validate_package(&pkg(0), None).is_empty());
    assert!(!validate_package(&pkg(0), Some(&broken)).is_empty());
}

// ---------------------------------------------------------------------------
// package field rules (§2.1, §2.2)
// ---------------------------------------------------------------------------

#[test]
fn package_field_errors_are_reported_with_specific_ids() {
    let media = mv_media();

    // Missing / blank provider name.
    let mut p = pkg(0);
    p.as_object_mut().unwrap().remove("provider_name");
    let v = validate_package(&p, Some(&media));
    assert_eq!(ids(&v), vec!["package-provider-name"]);
    assert_eq!(v[0].severity, Severity::Error);
    assert_eq!(v[0].message, "Provider Name is required.");

    // Asset Type must be Feature or Preview.
    for ok in ["Feature", "Preview", "preview"] {
        let mut p = pkg(0);
        p["asset_type"] = json!(ok);
        assert!(validate_package(&p, Some(&media)).is_empty(), "asset type {ok}");
    }
    let mut p = pkg(0);
    p["asset_type"] = json!("Clip");
    let v = validate_package(&p, Some(&media));
    assert_eq!(ids(&v), vec!["package-asset-type"]);
    assert_eq!(v[0].message, "Asset Type must be Feature or Preview.");

    // Preview Territory must be a known territory.
    for ok in ["Worldwide (WW)", "US", "United States (US)", "Japan", "Andorra (AD)"] {
        let mut p = pkg(0);
        p["preview_territory"] = json!(ok);
        assert!(validate_package(&p, Some(&media)).is_empty(), "territory {ok}");
    }
    let mut p = pkg(0);
    p["preview_territory"] = json!("Atlantis (XX)");
    let v = validate_package(&p, Some(&media));
    assert_eq!(ids(&v), vec!["package-preview-territory"]);
    assert!(v[0].message.contains("Preview Territory must be one of the available territories"));

    // Language tags for Metadata Language / Primary Asset Locale.
    for (field, id) in [("metadata_language", "package-metadata-language"), ("primary_asset_locale", "package-primary-asset-locale")] {
        let mut p = pkg(0);
        p[field] = json!("english");
        let v = validate_package(&p, Some(&media));
        assert_eq!(ids(&v), vec![id], "{field}");
        assert!(v[0].message.contains("language tag such as en-US"), "{}", v[0].message);
        for ok in ["en", "en-US", "en-GB", "zh-Hant-TW", "pt-BR"] {
            let mut p = pkg(0);
            p[field] = json!(ok);
            assert!(validate_package(&p, Some(&media)).is_empty(), "{field}={ok}");
        }
    }

    // Primary Asset Name is a plain file name.
    for bad in ["dir/clip.mov", "dir\\clip.mov", "C:clip.mov", "clip?.mov", ".", ""] {
        let mut p = pkg(0);
        p["primary_asset_name"] = json!(bad);
        let v = validate_package(&p, Some(&media));
        assert_eq!(ids(&v), vec!["package-primary-asset-name"], "name {bad:?}");
    }

    // Profile must be one of the nine documented profiles.
    let mut p = pkg(0);
    p["profile"] = json!(9);
    let v = validate_package(&p, Some(&media));
    assert_eq!(ids(&v), vec!["package-profile"]);
    assert!(v[0].message.contains("nine iTunes Store Package profiles"));
    // With an invalid profile only metadata checks run (generic media checks still run,
    // but this media is clean), so there is no profile-specific noise.
    let mut p = pkg(0);
    p.as_object_mut().unwrap().remove("profile");
    assert_eq!(ids(&validate_package(&p, Some(&media))), vec!["package-profile"]);

    // All six fields missing on an empty package + profile.
    let v = validate_package(&json!({}), None);
    assert_eq!(
        ids(&v),
        vec![
            "package-asset-type",
            "package-provider-name",
            "package-preview-territory",
            "package-metadata-language",
            "package-primary-asset-locale",
            "package-primary-asset-name",
            "package-profile"
        ]
    );
    assert!(v.iter().all(|x| x.severity == Severity::Error));
}

#[test]
fn package_name_rule_uses_documented_charset_and_message() {
    assert_eq!(PACKAGE_NAME_MIN_LEN, 6);
    assert_eq!(PACKAGE_NAME_CHARSET.len(), 63);
    assert!(PACKAGE_NAME_CHARSET.contains('_'));
    assert_eq!(
        PACKAGE_NAME_MESSAGE,
        "Please choose a name that is at least six characters long and only contains alphanumeric characters."
    );

    for ok in ["abcdef", "Film_1", "ABC_xyz_09", "000000"] {
        let mut p = pkg(0);
        p["package_name"] = json!(ok);
        assert!(validate_package(&p, None).is_empty(), "name {ok}");
    }
    for bad in ["short", "abcde", "has-dash", "has space", "dot.name", "slash/name", "", "éééééé"] {
        let mut p = pkg(0);
        p["package_name"] = json!(bad);
        let v = validate_package(&p, None);
        assert_eq!(ids(&v), vec!["package-name-invalid"], "name {bad:?}");
        assert_eq!(v[0].message, PACKAGE_NAME_MESSAGE);
        assert_eq!(v[0].severity, Severity::Error);
    }
    // Package name is optional in the metadata-only JSON.
    let mut p = pkg(0);
    p.as_object_mut().unwrap().remove("package_name");
    assert!(validate_package(&p, None).is_empty());
}

// ---------------------------------------------------------------------------
// basic media rules
// ---------------------------------------------------------------------------

#[test]
fn presence_rules_report_missing_video_audio_and_primary_audio() {
    let mut m = mv_media();
    m.has_video = Some(false);
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["must-have-video"]);
    assert_eq!(v[0].message, "There must be video.");

    let mut m = mv_media();
    m.has_audio = Some(false);
    m.audio_tracks.clear();
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["must-have-audio"]);
    assert_eq!(v[0].message, "There must be audio.");

    // No audio reported: `has_audio: false` or an empty audio list.
    let mut m = mv_media();
    m.has_audio = Some(false);
    m.audio_tracks.clear();
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["must-have-audio"]);
    let json_report = validation_report(&json!({ "package": pkg(0), "media": { "audio": [] } })).unwrap();
    assert_eq!(json_report["violations"][0]["id"], "must-have-audio");
    // Audio not reported at all (`has_audio: None`, no tracks): audio rules are skipped.
    let mut m = mv_media();
    m.has_audio = None;
    m.audio_tracks.clear();
    assert!(check(0, &m).is_empty(), "unknown audio must not guess: {:#?}", check(0, &m));

    let mut m = mv_media();
    m.audio_tracks = vec![AudioTrackSummary::mp2_48k("1", 2, 16).secondary().with_labels(&["L", "R"])];
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["primary-must-contain-audio", "secondary-audio-not-processed"]);
    assert_eq!(message(&v, "primary-must-contain-audio"), "The primary media file must contain audio.");
    assert_eq!(
        message(&v, "secondary-audio-not-processed"),
        "Secondary audio files are copied, not processed. Track 1 will not be changed."
    );
    // `has_audio: true` with no track table aborts the channel tests.
    let mut m = mv_media();
    m.has_audio = Some(true);
    m.audio_tracks.clear();
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["no-first-audio-track", "no-audio-tracks"]);
}

#[test]
fn audio_sample_rate_minimum_is_48khz() {
    let mut m = mv_media();
    m.audio_tracks = vec![AudioTrackSummary::mp2_48k("1", 2, 16)
        .with_sample_rate(44_100)
        .with_labels(&["L", "R"])];
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["audio-min-48khz"]);
    assert_eq!(v[0].message, "The audio in track 1 must be at least 48kHz.");
    assert_eq!(v[0].severity, Severity::Error);

    // 48 kHz and 96 kHz are fine.
    for rate in [48_000, 96_000] {
        let mut m = mv_media();
        m.audio_tracks[0].sample_rate = Some(rate);
        assert!(check(0, &m).is_empty(), "rate {rate}");
    }
}

#[test]
fn audio_track_and_channel_limits_and_supported_track_counts() {
    // 9 mono tracks in the primary file -> more than 8 tracks and more than 8 channels.
    let mut m = film_hd_media();
    m.audio_tracks = (1..=9).map(|i| AudioTrackSummary::lpcm_48k(&i.to_string(), 1, 16)).collect();
    let v = check(8, &m);
    assert!(ids(&v).contains(&"max-8-audio-tracks"));
    assert!(ids(&v).contains(&"max-8-audio-channels"));
    assert!(!ids(&v).contains(&"audio-track-count-options"), ">8 tracks is covered by the max rule");
    assert_eq!(
        message(&v, "max-8-audio-tracks"),
        "There are 9 audio tracks in the primary file. The maximum allowed per file is 8."
    );
    assert_eq!(
        message(&v, "max-8-audio-channels"),
        "There are 9 audio channels in the primary file. The maximum allowed per file is 8."
    );

    // 4 stereo tracks (4 tracks, 8 channels): count not in {1,2,3,7,8}, channels within limit.
    let mut m = film_hd_media();
    m.audio_tracks = (1..=4).map(|i| AudioTrackSummary::lpcm_48k(&i.to_string(), 2, 16)).collect();
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["audio-track-count-options"]);
    assert_eq!(
        v[0].message,
        "The number of audio tracks does not match one of the six supported options (1, 2, 3, 7, 8)."
    );

    // 5 mono tracks -> options error only (5 channels <= 8).
    let mut m = film_hd_media();
    m.audio_tracks = (1..=5).map(|i| AudioTrackSummary::lpcm_48k(&i.to_string(), 1, 16)).collect();
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["audio-track-count-options"]);
}

#[test]
fn skip_messages_for_secondary_and_multi_file_tracks() {
    // Primary track that partly comes from a secondary file is skipped.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 2, 16).with_source_secondary().with_labels(&["L", "R"]),
        AudioTrackSummary::lpcm_48k("2", 2, 16).with_labels(&["L", "R"]),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["secondary-audio-skipped"]);
    assert_eq!(
        v[0].message,
        "Some of the audio in track 1 comes from a secondary file. The track will be skipped."
    );
    assert_eq!(v[0].severity, Severity::Warning);

    // Track assembled from multiple files is skipped.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 2, 16).with_multiple_files().with_labels(&["L", "R"]),
        AudioTrackSummary::lpcm_48k("2", 2, 16).with_labels(&["L", "R"]),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["multiple-files-audio-skipped"]);
    assert_eq!(
        v[0].message,
        "The audio in track 1 comes from multiple files. The track will be skipped."
    );

    // Skipped tracks are not checked for 48 kHz or codec.
    let mut m = film_hd_media();
    m.audio_tracks[0].source_secondary = true;
    m.audio_tracks[0].sample_rate = Some(32_000);
    m.audio_tracks[0].codec = Some("AAC".into());
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["secondary-audio-skipped"]);
}

#[test]
fn missing_channel_information_aborts_layout_tests() {
    let mut m = film_hd_media();
    m.audio_tracks = vec![AudioTrackSummary::lpcm_48k("1", 2, 16).without_channel_info()];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["no-first-audio-track"]);
    assert_eq!(
        v[0].message,
        "Unable to get first audio track for iTunes Store Package validation. Audio track, channel, and speaker arrangement test aborted."
    );

    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"]),
        AudioTrackSummary::lpcm_48k("2", 2, 16).without_channel_info(),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["no-audio-tracks"]);
    assert_eq!(
        v[0].message,
        "Unable to get audio tracks for iTunes Store Package validation. Audio track, channel, and speaker arrangement test aborted."
    );
}

// ---------------------------------------------------------------------------
// speaker / channel layout rules
// ---------------------------------------------------------------------------

#[test]
fn one_track_layout_requires_stereo_left_right() {
    let mut m = film_hd_media();
    m.audio_tracks = vec![AudioTrackSummary::lpcm_48k("1", 1, 16)];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["one-track-two-channels"]);
    assert_eq!(v[0].message, "For a file with one audio track, that track must contain exactly 2 channels (L, R).");

    let mut m = film_hd_media();
    m.audio_tracks[0].speaker_labels = Some(vec!["R".into(), "L".into()]);
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["stereo-arrangement-lr"]);
    assert_eq!(v[0].message, "In track 1, the audio channel arrangement for stereo should be L, R.");

    // Full speaker names are accepted as well as abbreviations.
    let mut m = film_hd_media();
    m.audio_tracks[0].speaker_labels = Some(vec!["Left".into(), "Right".into()]);
    assert!(check(8, &m).is_empty());
}

#[test]
fn two_track_layouts_accept_mono_pair_or_5_1_plus_lt_rt() {
    // Valid: 1 channel per track, Left / Right.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 1, 16).with_labels(&["Left"]),
        AudioTrackSummary::lpcm_48k("2", 1, 16).with_labels(&["Right"]),
    ];
    assert!(check(8, &m).is_empty(), "{:#?}", check(8, &m));

    // Wrong labels on the mono pair.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 1, 16).with_labels(&["Right"]),
        AudioTrackSummary::lpcm_48k("2", 1, 16).with_labels(&["Left"]),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["speaker-label-left", "speaker-label-right"]);
    assert_eq!(message(&v, "speaker-label-left"), "The speaker label for the audio channel in track '1' should be: Left.");
    assert_eq!(message(&v, "speaker-label-right"), "The speaker label for the audio channel in track '2' should be: Right.");

    // Valid: 6 channels in the first track (L, R, C, LFE, Lb, Rb) + 2 channels (Lt, Rt).
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 6, 16).with_labels(&["L", "R", "C", "LFE", "Lb", "Rb"]),
        AudioTrackSummary::lpcm_48k("2", 2, 16).with_labels(&["Lt", "Rt"]),
    ];
    assert!(check(8, &m).is_empty(), "{:#?}", check(8, &m));

    // Wrong labels on the 5.1 track and the Lt/Rt pair.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 6, 16).with_labels(&["L", "R", "C", "Lb", "Rb", "LFE"]),
        AudioTrackSummary::lpcm_48k("2", 2, 16).with_labels(&["L", "R"]),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["speaker-labels-51", "speaker-labels-lt-rt"]);
    assert_eq!(
        message(&v, "speaker-labels-51"),
        "The speaker labels for the audio channels in track '1' should be: L, R, C, LFE, Lb, Rb."
    );
    assert_eq!(
        message(&v, "speaker-labels-lt-rt"),
        "The speaker labels for the audio channels in track '2' should be: Lt, Rt."
    );

    // Invalid two-track channel layout (2 + 2).
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"]),
        AudioTrackSummary::lpcm_48k("2", 2, 16).with_labels(&["L", "R"]),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["two-track-config"]);
    assert_eq!(
        v[0].message,
        "For a two-track audio configuration, there should be either 1 channel per track, or 6 channels in the first track and 2 channels in the second."
    );
}

#[test]
fn three_track_layout_is_5_1_plus_left_total_right_total() {
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 6, 16).with_labels(&["L", "C", "R", "Lb", "Rb", "LFE"]),
        AudioTrackSummary::lpcm_48k("2", 1, 16).with_labels(&["Left Total"]),
        AudioTrackSummary::lpcm_48k("3", 1, 16).with_labels(&["Right Total"]),
    ];
    assert!(check(8, &m).is_empty(), "{:#?}", check(8, &m));

    // Wrong channel counts.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 2, 16),
        AudioTrackSummary::lpcm_48k("2", 1, 16),
        AudioTrackSummary::lpcm_48k("3", 1, 16),
    ];
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["three-track-config"]);
    assert_eq!(
        v[0].message,
        "For a three-track audio configuration, there should be 6 channels in the first track, and 1 channel in each of the second and third tracks."
    );

    // Wrong labels: 6-channel order outside the four documented orders, and swapped Lt/Rt.
    let mut m = film_hd_media();
    m.audio_tracks = vec![
        AudioTrackSummary::lpcm_48k("1", 6, 16).with_labels(&["R", "L", "C", "LFE", "Lb", "Rb"]),
        AudioTrackSummary::lpcm_48k("2", 1, 16).with_labels(&["Right Total"]),
        AudioTrackSummary::lpcm_48k("3", 1, 16).with_labels(&["Left Total"]),
    ];
    let v = check(8, &m);
    assert_eq!(
        ids(&v),
        vec!["speaker-labels-51-orders", "speaker-label-left-total", "speaker-label-right-total"]
    );
    assert_eq!(
        message(&v, "speaker-labels-51-orders"),
        "The speaker labels for the audio channels in track '1' should be one of the following: L, R, C, LFE, Lb, Rb; L, R, Lb, Rb, C, LFE; L, C, R, Lb, Rb, LFE; C, L, R, Lb, Rb, LFE."
    );
    assert_eq!(
        message(&v, "speaker-label-left-total"),
        "The speaker label for the audio channel in track '2' should be: Left Total."
    );
    assert_eq!(
        message(&v, "speaker-label-right-total"),
        "The speaker label for the audio channel in track '3' should be: Right Total."
    );
}

fn mono_tracks(count: usize, prefix: &[&str]) -> Vec<AudioTrackSummary> {
    (0..count)
        .map(|i| {
            let mut t = AudioTrackSummary::lpcm_48k(&(i + 1).to_string(), 1, 16);
            if let Some(label) = prefix.get(i) {
                t = t.with_labels(&[*label]);
            }
            t
        })
        .collect()
}

#[test]
fn seven_track_layout_requires_six_mono_then_stereo() {
    let labels = ["L", "R", "C", "LFE", "Lb", "Rb"];
    // Valid: first 6 mono tracks (L, R, C, LFE, Lb, Rb) + stereo last track = 8 channels.
    let mut tracks = mono_tracks(6, &labels);
    tracks.push(AudioTrackSummary::lpcm_48k("7", 2, 16).with_labels(&["L", "R"]));
    let mut m = film_hd_media();
    m.audio_tracks = tracks;
    assert!(check(8, &m).is_empty(), "{:#?}", check(8, &m));

    // Last track must have 2 channels.
    let mut m = film_hd_media();
    m.audio_tracks = mono_tracks(7, &labels);
    let v = check(8, &m);
    assert!(ids(&v).contains(&"seven-track-last-two-channels"));
    assert_eq!(
        message(&v, "seven-track-last-two-channels"),
        "The last track of a seven-track audio configuration should have 2 channels."
    );
    assert!(!ids(&v).contains(&"seven-track-config"));

    // Last track 2 channels but one of the first 6 has 2 channels -> whole-config rule.
    let mut tracks = mono_tracks(6, &labels);
    tracks[2] = AudioTrackSummary::lpcm_48k("3", 2, 16);
    tracks.push(AudioTrackSummary::lpcm_48k("7", 2, 16).with_labels(&["L", "R"]));
    let mut m = film_hd_media();
    m.audio_tracks = tracks;
    let v = check(8, &m);
    assert!(ids(&v).contains(&"seven-track-config"));
    assert_eq!(
        message(&v, "seven-track-config"),
        "For a seven-track audio configuration, the first 6 tracks should have 1 channel, and the last track should have 2 channels."
    );

    // Generic speaker label check on the first six mono tracks.
    let mut tracks = mono_tracks(6, &["R", "L", "C", "LFE", "Lb", "Rb"]);
    tracks.push(AudioTrackSummary::lpcm_48k("7", 2, 16).with_labels(&["L", "R"]));
    let mut m = film_hd_media();
    m.audio_tracks = tracks;
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["speaker-label-generic", "speaker-label-generic"]);
    assert_eq!(v[0].message, "The speaker label for the audio channel in track '1' should be: L.");
    assert_eq!(v[1].message, "The speaker label for the audio channel in track '2' should be: R.");
}

#[test]
fn eight_track_layout_is_eight_mono_tracks() {
    let labels = ["L", "R", "C", "LFE", "Lb", "Rb"];
    let mut tracks = mono_tracks(6, &labels);
    tracks.push(AudioTrackSummary::lpcm_48k("7", 1, 16));
    tracks.push(AudioTrackSummary::lpcm_48k("8", 1, 16));
    let mut m = film_hd_media();
    m.audio_tracks = tracks;
    assert!(check(8, &m).is_empty(), "{:#?}", check(8, &m));

    // First track has 2 channels.
    let mut tracks = mono_tracks(6, &labels);
    tracks[0] = AudioTrackSummary::lpcm_48k("1", 2, 16);
    tracks.push(AudioTrackSummary::lpcm_48k("7", 1, 16));
    tracks.push(AudioTrackSummary::lpcm_48k("8", 1, 16));
    let mut m = film_hd_media();
    m.audio_tracks = tracks;
    let v = check(8, &m);
    assert!(ids(&v).contains(&"eight-track-first-six"));
    assert!(!ids(&v).contains(&"eight-track-last-two"));
    assert_eq!(
        message(&v, "eight-track-first-six"),
        "For an eight-track audio configuration, the first 6 tracks should have 1 channel."
    );

    // Last two tracks are stereo.
    let mut tracks = mono_tracks(6, &labels);
    tracks.push(AudioTrackSummary::lpcm_48k("7", 2, 16));
    tracks.push(AudioTrackSummary::lpcm_48k("8", 2, 16));
    let mut m = film_hd_media();
    m.audio_tracks = tracks;
    let v = check(8, &m);
    assert!(ids(&v).contains(&"eight-track-last-two"));
    assert_eq!(
        message(&v, "eight-track-last-two"),
        "The last 2 tracks of an eight-track audio configuration should have 1 channel each."
    );
}

// ---------------------------------------------------------------------------
// subtitle and chapter rules
// ---------------------------------------------------------------------------

#[test]
fn subtitles_must_be_scc_or_itt_and_trimmed_chapters_are_reported() {
    for ok in ["SCC", "scc", "ITT", "itt"] {
        let mut m = mv_media();
        m.subtitles = vec![SubtitleSummary { format: ok.into(), title: None }];
        assert!(check(0, &m).is_empty(), "subtitle format {ok}");
    }
    let mut m = mv_media();
    m.subtitles = vec![
        SubtitleSummary { format: "SRT".into(), title: None },
        SubtitleSummary { format: "iTT".into(), title: None },
        SubtitleSummary { format: "WebVTT".into(), title: None },
    ];
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["subtitle-format-scc-itt", "subtitle-format-scc-itt"]);
    assert_eq!(message(&v, "subtitle-format-scc-itt"), "The SRT subtitle format is not supported. Use SCC or ITT instead.");
    assert_eq!(v[1].message, "The WebVTT subtitle format is not supported. Use SCC or ITT instead.");

    let mut m = mv_media();
    m.chapters = vec![
        ChapterSummary { title: "Start".into(), start_frame: Some(0), trimmed_off: false },
        ChapterSummary { title: "Intro".into(), start_frame: Some(24), trimmed_off: true },
    ];
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["trimmed-chapter"]);
    assert_eq!(v[0].message, "The chapter titled 'Intro' starts at a frame (24) that has been trimmed off.");
    assert_eq!(v[0].severity, Severity::Warning);
}

// ---------------------------------------------------------------------------
// profile-specific rules
// ---------------------------------------------------------------------------

#[test]
fn music_video_ntsc_and_pal_rules_match_documented_messages() {
    // Music Video (PAL) shares the documented music-video rule group but tests 25 fps
    // while reusing the 29.97 wording (recovered quirk).
    for profile in [0u8, 1] {
        let mut m = mv_media();
        m.container = Some("QuickTime MOV".into());
        m.chroma_subsampling = Some("4:2:2".into());
        m.colorspace = Some("BT.709".into());
        m.width = Some(720);
        m.height = Some(576);
        m.pixel_aspect_ratio = Some("4:3".into());
        m.frame_rate = Some(if profile == 1 { 25.0 } else { 23.976 });
        m.scan_order = Some(ScanOrder::Interlaced);
        m.audio_tracks = vec![AudioTrackSummary::new("1", 2)
            .with_sample_rate(48_000)
            .with_codec("AAC")
            .with_bit_depth(20)
            .with_labels(&["L", "R"])];
        m.video_codec = Some("ProRes 422 HQ".into());
        let v = check(profile, &m);
        let got = ids(&v);
        let mut want = vec![
            "mv-container-mpeg2-ps",
            "mv-chroma-420",
            "mv-colorspace-bt601",
            "mv-width-640",
            "mv-height-max-480",
            "mv-par-1-1",
            "audio-bit-depth-16-24",
            "mv-mp2-stereo-primary",
            "mv-audio-codec-lpcm-or-mp2",
            "mv-no-prores",
        ];
        if profile == 0 {
            want.push("fps-23976-progressive");
        }
        for want in want {
            assert!(got.contains(&want), "profile {profile}: missing {want} in {got:?}");
        }
        assert!(!got.contains(&"mv-fps-options"), "allowed frame rate must not emit the fps list rule");
        assert!(!got.contains(&"mv-fps-options"), "23.976 is an allowed frame rate");
        assert_eq!(message(&v, "mv-container-mpeg2-ps"), "The container type must be MPEG-2 Program Stream.");
        assert_eq!(message(&v, "mv-chroma-420"), "The chroma subsampling must be 4:2:0.");
        assert_eq!(message(&v, "mv-colorspace-bt601"), "The colorspace must be BT.601.");
        assert_eq!(message(&v, "mv-width-640"), "The encoded video width must be 640.");
        assert_eq!(message(&v, "mv-height-max-480"), "The encoded video height must not exceed 480.");
        assert_eq!(message(&v, "mv-par-1-1"), "The pixel aspect ratio (PAR) must be 1:1 (square pixels).");
        if profile == 0 {
            assert_eq!(message(&v, "fps-23976-progressive"), "Video with a frame rate of 23.976 fps must be progressive.");
        }
        assert_eq!(message(&v, "audio-bit-depth-16-24"), "The audio in track 1 must be either 16-bit or 24-bit.");
        assert_eq!(message(&v, "mv-mp2-stereo-primary"), "MPEG-1 Layer II stereo audio must be in the primary media file.");
        assert_eq!(
            message(&v, "mv-audio-codec-lpcm-or-mp2"),
            "The audio codec for track 1 must be either Linear PCM or MPEG-1 Layer II."
        );
        assert_eq!(
            message(&v, "mv-no-prores"),
            "Switch does not currently support ProRes in an MPEG-2 Program Stream, which is required for this profile."
        );
    }

    // Frame-rate list + 24 fps progressive rule.
    let mut m = mv_media();
    m.frame_rate = Some(25.0);
    m.scan_order = Some(ScanOrder::Progressive);
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["mv-fps-options"]);
    assert_eq!(
        message(&v, "mv-fps-options"),
        "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), or 29.97 fps (interlaced or progressive)."
    );
    let mut m = mv_media();
    m.frame_rate = Some(24.0);
    m.scan_order = Some(ScanOrder::Interlaced);
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["fps-24-progressive"]);
    assert_eq!(message(&v, "fps-24-progressive"), "Video with a frame rate of 24 fps must be progressive.");

    // 23.976 progressive and 24 progressive and 29.97 interlaced all validate.
    for (fps, scan) in [(23.976, ScanOrder::Progressive), (24.0, ScanOrder::Progressive), (29.97, ScanOrder::Interlaced)] {
        let mut m = mv_media();
        m.frame_rate = Some(fps);
        m.scan_order = Some(scan);
        assert!(check(0, &m).is_empty(), "fps {fps} scan {scan:?}");
    }

    // 24-bit LPCM only (no MPEG-1 Layer II stereo) -> MP2-primary rule still fires.
    let mut m = mv_media();
    m.audio_tracks = vec![AudioTrackSummary::lpcm_48k("1", 2, 24).with_labels(&["L", "R"])];
    let v = check(0, &m);
    assert_eq!(ids(&v), vec!["mv-mp2-stereo-primary"]);
}

#[test]
fn music_video_hd_and_television_hd_rules() {
    // Music Video (HD): 1920x1080, 25 progressive, 29.97 interlaced, HD fps list.
    let mut m = mv_hd_media();
    m.width = Some(1280);
    m.height = Some(720);
    m.frame_rate = Some(30.0);
    let v = check(2, &m);
    assert!(ids(&v).contains(&"width-1920"));
    assert!(ids(&v).contains(&"height-1080"));
    assert!(ids(&v).contains(&"hd-fps-options"));
    assert_eq!(message(&v, "width-1920"), "The encoded video width must be 1920.");
    assert_eq!(message(&v, "height-1080"), "The encoded video height must be 1080.");
    assert_eq!(
        message(&v, "hd-fps-options"),
        "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced)."
    );

    let mut m = mv_hd_media();
    m.frame_rate = Some(25.0);
    m.scan_order = Some(ScanOrder::Interlaced);
    let v = check(2, &m);
    assert!(ids(&v).contains(&"fps-25-progressive"));
    assert!(ids(&v).contains(&"mv-no-prores"));
    assert_eq!(message(&v, "fps-25-progressive"), "Video with a frame rate of 25 fps must be progressive.");
    assert_eq!(
        message(&v, "mv-no-prores"),
        "Switch does not currently support ProRes in an MPEG-2 Program Stream, which is required for this profile."
    );

    let mut m = mv_hd_media();
    m.frame_rate = Some(29.97);
    m.scan_order = Some(ScanOrder::Progressive);
    let v = check(2, &m);
    assert!(ids(&v).contains(&"fps-2997-interlaced"));
    assert!(ids(&v).contains(&"mv-no-prores"));
    assert_eq!(message(&v, "fps-2997-interlaced"), "Video with a frame rate of 29.97 fps must be interlaced.");

    // Music Video (HD) accepts LPCM too, but the unconditional mv-no-prores remains.
    let mut m = mv_hd_media();
    m.audio_tracks = vec![AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"])];
    assert_eq!(ids(&check(2, &m)), vec!["mv-no-prores"]);

    // Television (HD): 1920x1080 or 1280x720, BT.709, 4-option fps list (29.97 either scan), MOV, MP2.
    let mut m = tv_hd_media();
    m.width = Some(1280);
    m.height = Some(720);
    m.scan_order = Some(ScanOrder::Interlaced);
    assert!(check(5, &m).is_empty(), "{:#?}", check(5, &m));

    let mut m = tv_hd_media();
    m.width = Some(720);
    m.height = Some(480);
    m.colorspace = Some("BT.601".into());
    m.frame_rate = Some(30.0);
    m.container = Some("MPEG-2 Program Stream".into());
    m.audio_tracks = vec![AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"])];
    let v = check(5, &m);
    assert!(ids(&v).contains(&"dims-1920-720"));
    assert!(ids(&v).contains(&"colorspace-bt709"));
    assert!(ids(&v).contains(&"hd-fps-options-2"));
    assert!(ids(&v).contains(&"container-mov"));
    assert!(ids(&v).contains(&"audio-codec-mp2"));
    assert_eq!(
        message(&v, "dims-1920-720"),
        "The encoded video dimensions must be 1920 x 1080 or 1280 x 720."
    );
    assert_eq!(message(&v, "colorspace-bt709"), "The colorspace must be BT.709.");
    assert_eq!(
        message(&v, "hd-fps-options-2"),
        "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced or progressive)."
    );
    assert_eq!(message(&v, "container-mov"), "The container type must be MOV.");
    assert_eq!(message(&v, "audio-codec-mp2"), "The audio codec for track 1 must be MPEG-1 Layer II.");
}

#[test]
fn television_ntsc_and_pal_rules() {
    // Television (NTSC): 720, 480 or 486, crop sum >= 6 for 486, DAR 4:3 or 16:9, MOV/PS, MP2.
    let mut m = tv_ntsc_media();
    m.width = Some(704);
    m.height = Some(486);
    m.crop_bottom = 2;
    m.display_aspect_ratio = Some("2.35:1".into());
    m.container = Some("AVI".into());
    m.audio_tracks = vec![AudioTrackSummary::lpcm_48k("1", 2, 16).with_labels(&["L", "R"])];
    let v = check(3, &m);
    for want in ["width-720", "ntsc-486-crop", "dar-4-3-16-9", "container-mov-or-mpeg2ps", "audio-codec-mp2"] {
        assert!(ids(&v).contains(&want), "missing {want} in {:?}", ids(&v));
    }
    assert_eq!(message(&v, "width-720"), "The encoded video width must be 720.");
    assert_eq!(
        message(&v, "ntsc-486-crop"),
        "The sum of the crop top and bottom for a video with height 486 must be at least 6."
    );
    assert_eq!(message(&v, "dar-4-3-16-9"), "The display aspect ratio (DAR) must be either 4:3 or 16:9.");
    assert_eq!(
        message(&v, "container-mov-or-mpeg2ps"),
        "The container type must be either QuickTime MOV or MPEG-2 Program Stream."
    );

    let mut m = tv_ntsc_media();
    m.height = Some(576);
    let v = check(3, &m);
    assert_eq!(ids(&v), vec!["height-480-486"]);
    assert_eq!(message(&v, "height-480-486"), "The encoded video height must be 480 or 486.");

    // 720x486 with crop top+bottom == 6 validates.
    let mut m = tv_ntsc_media();
    m.crop_top = 2;
    m.crop_bottom = 4;
    assert!(check(3, &m).is_empty());

    // Television (PAL): 720 (literal message says 740), 576, MOV/PS frame-rate rules.
    let mut m = tv_pal_media();
    m.width = Some(721);
    m.height = Some(480);
    m.frame_rate = Some(29.97);
    m.container = Some("QuickTime MOV".into());
    let v = check(4, &m);
    for want in ["pal-width-740", "pal-height-576", "mov-fps-sd-options"] {
        assert!(ids(&v).contains(&want), "missing {want} in {:?}", ids(&v));
    }
    assert_eq!(message(&v, "pal-width-740"), "The encoded video width must be 740.");
    assert_eq!(message(&v, "pal-height-576"), "The encoded video height must be 576.");
    assert_eq!(
        message(&v, "mov-fps-sd-options"),
        "The video frame rate in MOV must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (interlaced or progressive)."
    );

    // MOV + 23.976 / 24 / 25 (interlaced or progressive) validate.
    for (fps, scan) in [(23.976, ScanOrder::Progressive), (24.0, ScanOrder::Progressive), (25.0, ScanOrder::Interlaced)] {
        let mut m = tv_pal_media();
        m.frame_rate = Some(fps);
        m.scan_order = Some(scan);
        assert!(check(4, &m).is_empty(), "MOV fps {fps} {scan:?}");
    }

    // MPEG-2 PS: 25 must be progressive; fps list is 23.976/24/25 only.
    let mut m = tv_pal_media();
    m.container = Some("MPEG-2 Program Stream".into());
    m.frame_rate = Some(25.0);
    m.scan_order = Some(ScanOrder::Interlaced);
    let v = check(4, &m);
    assert_eq!(ids(&v), vec!["ps-25-progressive"]);
    assert_eq!(message(&v, "ps-25-progressive"), "Video with a frame rate of 25 fps in MPEG-2 PS must be progressive.");

    let mut m = tv_pal_media();
    m.container = Some("MPEG-2 Program Stream".into());
    m.frame_rate = Some(29.97);
    m.scan_order = Some(ScanOrder::Progressive);
    let v = check(4, &m);
    assert!(ids(&v).contains(&"ps-fps-sd-options"));
    assert_eq!(
        message(&v, "ps-fps-sd-options"),
        "The video frame rate in MPEG-2 PS must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (progressive)."
    );

    // 720x576 PS 25 progressive validates (constraint uses standard PAL width 720).
    let mut m = tv_pal_media();
    m.container = Some("MPEG-2 Program Stream".into());
    m.frame_rate = Some(25.0);
    m.scan_order = Some(ScanOrder::Progressive);
    assert!(check(4, &m).is_empty(), "{:#?}", check(4, &m));
}

#[test]
fn film_profiles_require_linear_pcm_and_hd_requires_prores_codec() {
    // Film (NTSC): MP2 is rejected, Linear PCM accepted.
    let mut m = film_ntsc_media();
    m.audio_tracks = vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])];
    let v = check(6, &m);
    assert_eq!(ids(&v), vec!["audio-codec-lpcm"]);
    assert_eq!(message(&v, "audio-codec-lpcm"), "The audio codec for track 1 must be Linear PCM.");

    // Film (PAL) requires MOV.
    let mut m = film_pal_media();
    m.container = Some("MPEG-2 Program Stream".into());
    let v = check(7, &m);
    assert_eq!(ids(&v), vec!["container-mov"]);

    // Film (HD): 1920x1080, BT.709, MOV, MOV fps list (23.976/24/25 progressive), LPCM, video codec.
    let mut m = film_hd_media();
    m.width = Some(1280);
    m.height = Some(720);
    m.colorspace = Some("BT.601".into());
    m.container = Some("MPEG-2 Program Stream".into());
    m.frame_rate = Some(29.97);
    m.scan_order = Some(ScanOrder::Progressive);
    m.video_codec = Some("H.264".into());
    m.audio_tracks = vec![AudioTrackSummary::mp2_48k("1", 2, 16).with_labels(&["L", "R"])];
    let v = check(8, &m);
    for want in ["dims-1920-1080", "colorspace-bt709", "container-mov", "audio-codec-lpcm", "video-codec-must-be"] {
        assert!(ids(&v).contains(&want), "missing {want} in {:?}", ids(&v));
    }
    assert_eq!(message(&v, "dims-1920-1080"), "The encoded video dimensions must be 1920 x 1080.");
    assert_eq!(message(&v, "video-codec-must-be"), "The video codec must be ProRes 422 HQ.");
    assert!(!ids(&v).contains(&"mov-fps-hd-options"), "MOV-specific fps rule only applies to MOV containers");

    // MOV with 29.97 fps violates the MOV HD frame-rate list.
    let mut m = film_hd_media();
    m.frame_rate = Some(29.97);
    m.video_codec = Some("apch".into());
    let v = check(8, &m);
    assert_eq!(ids(&v), vec!["mov-fps-hd-options"]);
    assert_eq!(
        message(&v, "mov-fps-hd-options"),
        "The video frame rate in MOV must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (progressive)."
    );

    // The %1$s codec can be overridden from the package (required_video_codec).
    let mut m = film_hd_media();
    m.video_codec = Some("ProRes 422 LT".into());
    let mut p = pkg(8);
    p["required_video_codec"] = json!("ProRes 422");
    let v = validate_package(&p, Some(&m));
    assert!(v.is_empty(), "{v:#?}");
    let mut m = film_hd_media();
    m.video_codec = Some("H.264".into());
    let v = validate_package(&p, Some(&m));
    assert_eq!(message(&v, "video-codec-must-be"), "The video codec must be ProRes 422.");
}

#[test]
fn unspecified_media_fields_skip_their_rules() {
    // A summary with no video/audio/container facts triggers no media-rule guesses.
    let empty = MediaSummary::default();
    assert!(check(0, &empty).is_empty());
    // Partial summary: only the one known fact is judged.
    let mut m = mv_media();
    m.width = None;
    m.height = None;
    m.container = None;
    m.colorspace = None;
    m.chroma_subsampling = None;
    m.pixel_aspect_ratio = None;
    m.frame_rate = None;
    m.scan_order = None;
    m.video_codec = None;
    m.subtitles.clear();
    m.chapters.clear();
    assert!(check(0, &m).is_empty());
}

// ---------------------------------------------------------------------------
// JSON report, parsing, HTTP and CLI
// ---------------------------------------------------------------------------

#[test]
fn validation_report_and_media_json_parsing() {
    let doc = json!({ "package": pkg(0), "media": media_json_mv() });
    let report = validation_report(&doc).unwrap();
    assert_eq!(report["kind"], "itunes validation");
    assert_eq!(report["ok"], true);
    assert_eq!(report["media_checked"], true);
    assert_eq!(report["violation count"], 0);
    assert_eq!(report["summary"], "0 problems found.");
    assert_eq!(report["profile"]["tag"], 0);
    assert_eq!(report["profile"]["name"], "Music Video (NTSC)");
    assert!(report["evidence_source"].as_str().unwrap().contains("switch-export-analysis-gaps.md"));

    // Flat shape: package fields at top level with an embedded "media" object.
    let mut flat = pkg(0);
    flat["media"] = media_json_mv();
    let report = validation_report(&flat).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["violation count"], 0);

    // Invalid media: package-only report.
    let report = validation_report(&json!({ "package": pkg(0) })).unwrap();
    assert_eq!(report["media_checked"], false);
    assert_eq!(report["ok"], true);

    // A single violation uses the "1 problem found." summary.
    let mut bad_media = media_json_mv();
    bad_media["frame_rate"] = json!(25.0);
    let report = validation_report(&json!({ "package": pkg(0), "media": bad_media })).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["violation count"], 1);
    assert_eq!(report["summary"], "1 problem found.");
    assert_eq!(report["violations"][0]["id"], "mv-fps-options");
    assert_eq!(report["violations"][0]["severity"], "error");
    assert_eq!(
        report["violations"][0]["message"],
        "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), or 29.97 fps (interlaced or progressive)."
    );

    // Multiple violations use "%1$d problems found.".
    let mut bad_pkg = pkg(0);
    bad_pkg["asset_type"] = json!("Clip");
    bad_pkg["provider_name"] = json!("");
    let bad_media = json!({ "has_video": false });
    let report = validation_report(&json!({ "package": bad_pkg, "media": bad_media })).unwrap();
    // asset_type, provider_name, and "There must be video." (audio is unreported here).
    assert_eq!(report["violation count"], 3);
    assert_eq!(report["summary"], "3 problems found.");
    let got: Vec<&str> = report["violations"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert_eq!(got, vec!["package-asset-type", "package-provider-name", "must-have-video"]);

    // MediaSummary::from_json conveniences and errors.
    let parsed = MediaSummary::from_json(&json!({
        "width": 640,
        "channels_note": "ignored",
        "audio": [
            { "channels": ["L", "R"], "sample_rate": 48000, "codec": "MPEG-1 Layer II" },
            { "label": "2", "channels": 1, "in_primary_file": false, "secondary_file": true }
        ],
        "subtitles": ["SCC", { "format": "ITT", "title": "English" }],
        "chapters": [{ "title": "One", "frame": 12, "trimmed": true }]
    }))
    .unwrap();
    assert_eq!(parsed.width, Some(640));
    assert_eq!(parsed.audio_tracks.len(), 2);
    assert_eq!(parsed.audio_tracks[0].label, "1");
    assert_eq!(parsed.audio_tracks[0].channels, Some(2));
    assert_eq!(parsed.audio_tracks[0].speaker_labels, Some(vec!["L".to_string(), "R".to_string()]));
    assert!(parsed.audio_tracks[0].in_primary_file);
    assert!(!parsed.audio_tracks[1].in_primary_file);
    assert!(parsed.audio_tracks[1].source_secondary);
    assert_eq!(parsed.subtitles.len(), 2);
    assert_eq!(parsed.chapters[0].start_frame, Some(12));
    assert!(parsed.chapters[0].trimmed_off);

    for bad in [
        json!([]),
        json!({ "width": "wide" }),
        json!({ "frame_rate": "fast" }),
        json!({ "scan_order": "weird" }),
        json!({ "audio": "none" }),
        json!({ "audio": [{ "channels": "two" }] }),
        json!({ "has_video": "yes" }),
    ] {
        assert!(MediaSummary::from_json(&bad).is_err(), "media {bad}");
    }
    assert!(validation_report(&json!([])).is_err());
    assert!(validation_report(&json!({ "package": 5 })).is_err());
    assert!(validation_report(&json!({ "package": pkg(0), "media": 5 })).is_err());
}

#[test]
fn http_itunes_validate_route() {
    let mut state = UiState::new();
    let resp = state.handle(&post("/api/itunes/validate", json!({ "package": pkg(0), "media": media_json_mv() })));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    assert!(resp.content_type.starts_with("application/json"));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "itunes validation");
    assert_eq!(v["ok"], true);
    assert_eq!(v["violation count"], 0);

    // Invalid package + media report violations with HTTP 200 (validation result, not a request error).
    let mut bad = pkg(0);
    bad["package_name"] = json!("bad-name");
    let mut bad_media = media_json_mv();
    bad_media["height"] = json!(576);
    let resp = state.handle(&post("/api/itunes/validate", json!({ "package": bad, "media": bad_media })));
    assert_eq!(resp.status, 200);
    let v = body_json(&resp);
    assert_eq!(v["ok"], false);
    let ids: Vec<&str> = v["violations"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"package-name-invalid"));
    assert!(ids.contains(&"mv-height-max-480"));

    // Malformed requests -> 400 JSON errors.
    for req in [
        Request { method: "POST".into(), path: "/api/itunes/validate".into(), body: b"{oops".to_vec(), headers: Vec::new() },
        Request { method: "POST".into(), path: "/api/itunes/validate".into(), body: b"[]".to_vec(), headers: Vec::new() },
        post("/api/itunes/validate", json!({ "package": pkg(0), "media": "nope" })),
    ] {
        let resp = state.handle(&req);
        assert_eq!(resp.status, 400);
        assert!(body_json(&resp)["error"].is_string());
    }
    // Method guard -> 405.
    let resp = state.handle(&Request::new("GET", "/api/itunes/validate"));
    assert_eq!(resp.status, 405);
}

#[test]
fn cli_itunes_validate_prints_report_and_exit_codes() {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let mut path = std::env::temp_dir();
    path.push(format!("opensight_itunes_{}.json", std::process::id()));
    std::fs::write(&path, serde_json::to_vec(&json!({ "package": pkg(0), "media": media_json_mv() })).unwrap()).unwrap();

    let out = Command::new(exe).arg("itunes-validate").arg(&path).output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["kind"], "itunes validation");
    assert_eq!(v["ok"], true);
    assert_eq!(v["profile"]["tag"], 0);
    assert_eq!(v["violation count"], 0);

    // Invalid JSON -> exit 3.
    let bad = path.with_extension("bad.json");
    std::fs::write(&bad, b"{not json").unwrap();
    let out = Command::new(exe).arg("itunes-validate").arg(&bad).output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    // Unreadable file -> exit 2.
    let out = Command::new(exe).arg("itunes-validate").arg("C:/definitely/not/here.json").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    // Missing argument -> exit 64.
    let out = Command::new(exe).arg("itunes-validate").output().unwrap();
    assert_eq!(out.status.code(), Some(64));

    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&bad);
}
