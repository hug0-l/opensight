use opensight_engine::{Engine, Track};
use serde_json::Value;

fn r(e: &mut Engine, t: &str) -> Vec<Value> {
    e.handle_text(t)
        .into_iter()
        .map(|s| serde_json::from_str(&s).expect("reply must be JSON"))
        .collect()
}

#[test]
fn version_is_case_insensitive() {
    let mut e = Engine::new();
    let v = r(&mut e, "VeRsIoN");
    assert_eq!(v.len(), 1);
    assert_eq!(v[0]["kind"], "version");
    for k in ["version", "display version", "major", "minor", "bugfix", "revision"] {
        assert!(v[0].get(k).is_some(), "missing {k}");
    }
}

#[test]
fn inspect_without_document() {
    let mut e = Engine::new();
    assert!(r(&mut e, "inspect container").is_empty());
    assert!(r(&mut e, "inspect video").is_empty());
    let v = r(&mut e, "inspect audio 0");
    assert_eq!(v[0]["kind"], "error");
    assert_eq!(v[0]["command"], "inspect audio 0");
    assert_eq!(v[0]["message"], "No document is open.");
    // OSS build: licence commands are unknown and produce no replies.
    assert!(r(&mut e, "license level").is_empty());
    assert!(r(&mut e, "license set 5").is_empty());
}

#[test]
fn start_server_port_and_duplicate_quirks() {
    let mut e = Engine::new();
    let v = r(&mut e, "start server 1023 C:/media/A.mp4");
    assert_eq!(v[0]["kind"], "error");
    assert_eq!(v[0]["command"], "start server");
    assert_eq!(v[0]["message"], "Port 1023 is already in use by a Switch Engine server.");
    let v = r(&mut e, "start server 2048");
    assert_eq!(v[0]["message"], "Invalid parameters. Expected: start server <port> <filepath>");
    assert!(r(&mut e, "start server 2048 C:/media/A.MP4").is_empty());
    assert_eq!(e.server_port(), Some(2048));
    // second document on same port -> in use error
    let v = r(&mut e, "start server 2048 C:/media/B.mp4");
    assert_eq!(v[0]["message"], "Port 2048 is already in use by a Switch Engine server.");
    // cleanup
    assert!(r(&mut e, "stop server").is_empty());
    assert_eq!(e.server_port(), None);
}

#[test]
fn inspect_container_video_and_tracks() {
    let mut e = Engine::new();
    let _ = r(&mut e, "start server 3000 C:/m/x.mp4");
    let c = &r(&mut e, "inspect container")[0];
    assert_eq!(c["kind"], "container properties");
    for k in ["path", "file name", "size", "estimated duration", "video track count",
              "audio track count", "subtitle track count", "license required"] {
        assert!(c.get(k).is_some(), "missing {k}");
    }
    let v = &r(&mut e, "inspect video")[0];
    assert_eq!(v["kind"], "video properties");
    assert!(v.get("encoded width").is_some());
    assert!(v.get("metadata").is_some());

    let doc = e.document_mut().unwrap();
    doc.audio = vec![Track { kind: "audio", label: "A1".into() }, Track { kind: "audio", label: "A2".into() }];
    doc.subtitles = vec![Track { kind: "subtitle", label: "S1".into() }];

    let a = &r(&mut e, "inspect audio 1")[0];
    assert_eq!(a["kind"], "audio properties");
    assert_eq!(a["label"], "A2");
    let s = &r(&mut e, "inspect subtitle 0")[0];
    assert_eq!(s["kind"], "subtitle properties");
    let s = &r(&mut e, "inspect subtitle 1")[0];
    assert_eq!(s["message"], "Track index 1 is out of range. 1 subtitle track(s) available.");
    let a = &r(&mut e, "inspect audio 9")[0];
    assert_eq!(a["message"], "Track index 9 is out of range. 2 audio track(s) available.");
}

#[test]
fn license_commands_and_state_are_removed() {
    let mut e = Engine::new();
    // Without a document, every licence-looking command is an unknown command (no reply).
    for cmd in ["license", "license level", "license set 5", "license status"] {
        assert!(r(&mut e, cmd).is_empty(), "without document: {cmd}");
    }
    let _ = r(&mut e, "start server 3001 C:/m/x.mp4");
    // With a document open the commands still receive no licence reply of any kind.
    for cmd in ["license level", "LICENSE LEVEL", "license set 5", "license set", "license"] {
        let replies = r(&mut e, cmd);
        assert!(replies.is_empty(), "with document, {cmd:?} returned {replies:?}");
    }
    // Inspect replies carry no licensing state. The protocol's constant
    // "license required": false schema key is retained and is never a licensing gate.
    let c = &r(&mut e, "inspect container")[0];
    assert_eq!(c["kind"], "container properties");
    assert_eq!(c["license required"], false);
    for k in [
        "level name", "level number", "effective level number", "restricted",
        "restriction reason", "restriction url", "support plan", "support expiration date",
        "support covers this release", "support renewal url",
    ] {
        assert!(c.get(k).is_none(), "unexpected licensing key {k} on container properties");
    }
    let v = &r(&mut e, "inspect video")[0];
    assert_eq!(v["kind"], "video properties");
    assert_eq!(v["license required"], false);
    for k in ["level name", "level number", "support plan", "support renewal url"] {
        assert!(v.get(k).is_none(), "unexpected licensing key {k} on video properties");
    }
}

#[test]
fn captions_normalisation() {
    let mut e = Engine::new();
    let _ = r(&mut e, "captions cea-608 cc 3");
    let c = &r(&mut e, "captions settings")[0];
    assert_eq!(c["enabled"], false);
    assert_eq!(c["type"], "CEA-608");
    assert_eq!(c["channel"], 2);
    let _ = r(&mut e, "captions cea-708 service 1");
    let c = &r(&mut e, "captions settings")[0];
    assert_eq!(c["type"], "CEA-708");
    assert_eq!(c["channel"], 10);
    let _ = r(&mut e, "captions teletext page 888");
    let _ = r(&mut e, "captions on");
    let c = &r(&mut e, "captions settings")[0];
    assert_eq!(c["enabled"], true);
    assert_eq!(c["type"], "Teletext");
    assert_eq!(c["channel"], 888);
}

#[test]
fn video_ops_size_crop_revert() {
    let mut e = Engine::new();
    let _ = r(&mut e, "start server 3002 C:/m/x.mp4");
    assert!(r(&mut e, "video crop 10 20 30 40").is_empty());
    let v = &r(&mut e, "inspect video")[0];
    assert_eq!((v["crop left"].as_u64(), v["crop top"].as_u64(), v["crop right"].as_u64(), v["crop bottom"].as_u64()),
               (Some(10), Some(20), Some(30), Some(40)));
    assert_eq!(v["crop width"].as_u64(), Some(1920 - 40));
    let _ = r(&mut e, "video size 1280 720");
    let v = &r(&mut e, "inspect video")[0];
    assert_eq!((v["display width"].as_u64(), v["display height"].as_u64()), (Some(1280), Some(720)));
    let _ = r(&mut e, "video revert");
    let v = &r(&mut e, "inspect video")[0];
    assert_eq!(v["crop left"].as_u64(), Some(0));
}

#[test]
fn image_playback_and_close() {
    let mut e = Engine::new();
    let _ = r(&mut e, "start server 3003 C:/m/x.mp4");
    assert!(r(&mut e, "image at timecode 01:00:00:00").is_empty());
    assert_eq!(e.image_requests, vec![("timecode".to_string(), "01:00:00:00".to_string())]);
    assert!(r(&mut e, "LOOP ON").is_empty());
    assert!(e.loop_on);
    assert!(r(&mut e, "PAUSE").is_empty());
    assert_eq!(e.last_action.as_deref(), Some("pause"));
    assert!(r(&mut e, "send meters").is_empty());
    assert!(e.streaming_meters);
    assert!(r(&mut e, "stop meters").is_empty());
    assert!(!e.streaming_meters);
    assert!(r(&mut e, "close window").is_empty());
    assert!(e.document().is_none());
    assert_eq!(e.server_port(), None);
}
