//! SW-03 URI handling: library + CLI integration tests.
use std::process::Command;

use opensight_engine::uri::{
    dispatch, dispatch_task, parse_uri, percent_decode, to_xml_task, UriAction,
};
use opensight_engine::Engine;
use serde_json::Value;

#[test]
fn parse_open_uri_variants() {
    assert_eq!(
        parse_uri("switch://open?file=C%3A%5CUsers%5Cme%5CMy%20Video.mov"),
        UriAction::Open { file: "C:\\Users\\me\\My Video.mov".into() }
    );
    assert_eq!(
        dispatch("switch://open?file=%2Fhome%2Fuser%2Fclip%20%231.mp4"),
        UriAction::Open { file: "/home/user/clip #1.mp4".into() }
    );
    assert_eq!(
        parse_uri("switch://open?extra=ignored&file=relative%5Cpath.mkv&tail=1"),
        UriAction::Open { file: "relative\\path.mkv".into() }
    );
    assert_eq!(
        parse_uri("  switch://open?file=trimmed.mp4  "),
        UriAction::Open { file: "trimmed.mp4".into() }
    );
}

#[test]
fn retired_license_uris_are_unknown() {
    // OSS build: product licensing is removed, so licence URIs parse as unknown.
    for uri in [
        "switch-license://activate",
        "switch-license://",
        "switch-license://help?topic=activation",
        "SWITCH-LICENSE://anything",
        "switch://license?serialNumber=ABC-123",
        "switch://license",
    ] {
        assert_eq!(parse_uri(uri), UriAction::Unknown, "input: {uri:?}");
        assert_eq!(dispatch(uri), UriAction::Unknown, "input: {uri:?}");
        assert_eq!(to_xml_task(uri), None, "input: {uri:?}");
    }
}

#[test]
fn parse_unknown_uris_fail_harmlessly() {
    for bad in [
        "",
        "https://example.com/?file=x.mp4",
        "file:///C:/clip.mp4",
        "switch://unknown?file=C%3A%5Cclip.mp4",
        "switch://open",
        "switch://open?file=",
        "switch://open?other=1",
        "switch://opencount?file=x",
        "switch-license:activate",
        "switch-license://activate",
        "switch://license?serialNumber=ABC",
        "not a uri",
    ] {
        assert_eq!(parse_uri(bad), UriAction::Unknown, "input: {bad:?}");
        assert_eq!(dispatch(bad), UriAction::Unknown, "input: {bad:?}");
    }
}

#[test]
fn percent_decode_round_trips_paths() {
    assert_eq!(percent_decode("C%3A%5Cdir%5Ca%20b%20c.mp4"), "C:\\dir\\a b c.mp4");
    assert_eq!(percent_decode("none"), "none");
    assert_eq!(percent_decode("bad%2Gescape"), "bad%2Gescape");
    assert_eq!(percent_decode("%e4%b8%ad.mov"), "中.mov");
    assert_eq!(percent_decode("a+b"), "a+b");
}

fn run_uri(arg: &str) -> Value {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("uri").arg(arg).output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn cli_uri_prints_action_json() {
    let open = run_uri("switch://open?file=C%3A%5CMedia%5Cclip%201.mp4");
    assert_eq!(open["action"], "open");
    assert_eq!(open["file"], "C:\\Media\\clip 1.mp4");

    let license = run_uri("switch-license://activate");
    assert_eq!(license["action"], "unknown");
    assert!(license.get("file").is_none());
    assert!(license.get("xml").is_none());

    let unknown = run_uri("https://example.com/whatever");
    assert_eq!(unknown["action"], "unknown");
}

#[test]
fn cli_uri_without_argument_prints_usage_and_exits_64() {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("uri").output().unwrap();
    assert_eq!(out.status.code(), Some(64));
    assert!(String::from_utf8_lossy(&out.stderr).contains("opensight uri <uri>"));
}

#[test]
fn xml_task_schema_round_trip() {
    assert_eq!(
        to_xml_task("switch://open?file=C%3A%5CMedia%5Cclip%201.mp4").as_deref(),
        Some(r#"<open file="C:\Media\clip 1.mp4"/>"#)
    );
    assert_eq!(
        to_xml_task("switch://open?file=a.mp4&jumpToFrame=300&JUMPTOTIME=2.25").as_deref(),
        Some(r#"<open file="a.mp4" jumptotime="2.25" jumptoframe="300"/>"#)
    );
    assert_eq!(
        to_xml_task("switch://close?file=%2Ftmp%2Fa.mov").as_deref(),
        Some(r#"<close file="/tmp/a.mov"/>"#)
    );
    assert_eq!(
        to_xml_task("switch://server?port=8765&file=C%3A%5Cx.mp4").as_deref(),
        Some(r#"<server port="8765" file="C:\x.mp4"/>"#)
    );
    assert_eq!(to_xml_task("switch-license://serial-42"), None);
    assert_eq!(to_xml_task("switch://license?serialNumber=serial-42"), None);
    assert_eq!(
        to_xml_task("switch://open?file=a%26b%3Cc%3Ed%22e.mp4").as_deref(),
        Some(r#"<open file="a&amp;b&lt;c&gt;d&quot;e.mp4"/>"#)
    );
    for bad in [
        "https://example.com/open?file=x",
        "switch://bogus?file=x",
        "switch://open",
        "switch://close?file=",
        "switch://server?port=x&file=y",
        "switch://server?port=8765",
        "switch-license://",
        "switch-license://serial-42",
        "switch://license",
        "switch://license?serialNumber=ABC",
    ] {
        assert_eq!(to_xml_task(bad), None, "input: {bad:?}");
    }
}

#[test]
fn dispatch_task_maps_tasks_onto_engine_commands() {
    let mut eng = Engine::new();
    assert_eq!(
        dispatch_task(&mut eng, "switch://open?file=C%3A%5CMedia%5Cclip.mp4"),
        Ok(vec![])
    );
    assert_eq!(eng.document().unwrap().path, "C:\\Media\\clip.mp4");

    assert_eq!(
        dispatch_task(&mut eng, "switch://server?port=8765&file=C%3A%5CMedia%5Cclip.mp4"),
        Ok(vec![])
    );
    assert_eq!(eng.server_port(), Some(8765));

    // With a document open, licence URIs are still rejected as invalid tasks.
    assert!(dispatch_task(&mut eng, "switch-license://serial-42").is_err());
    assert!(dispatch_task(&mut eng, "switch://license?serialNumber=serial-42").is_err());

    assert_eq!(
        dispatch_task(&mut eng, "switch://close?file=clip.mp4"),
        Ok(vec![])
    );
    assert!(eng.document().is_none());

    assert!(dispatch_task(&mut eng, "switch://unknown?file=x").is_err());
}

#[test]
fn cli_uri_includes_task_xml_and_task_subcommand_dispatches() {
    let open = run_uri("switch://open?file=a%26b.mp4&JumpToFrame=12");
    assert_eq!(open["action"], "open");
    assert_eq!(open["xml"], r#"<open file="a&amp;b.mp4" jumptoframe="12"/>"#);

    let server = run_uri("switch://server?port=8765&file=x.mp4");
    assert_eq!(server["xml"], r#"<server port="8765" file="x.mp4"/>"#);

    let unknown = run_uri("https://example.com/whatever");
    assert_eq!(unknown["action"], "unknown");
    assert!(unknown.get("xml").is_none());

    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe)
        .arg("task")
        .arg("switch://server?port=1023&file=x.mp4")
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["xml"], r#"<server port="1023" file="x.mp4"/>"#);
    let reply: Value = serde_json::from_str(v["replies"][0].as_str().unwrap()).unwrap();
    assert_eq!(reply["kind"], "error");
    assert_eq!(reply["command"], "start server");

    let out = Command::new(exe)
        .arg("task")
        .arg("switch://open?file=C%3A%5CMedia%5Cclip.mp4")
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["xml"], r#"<open file="C:\Media\clip.mp4"/>"#);
    assert_eq!(v["replies"], serde_json::json!([]));

    let out = Command::new(exe).arg("task").arg("not-a-uri").output().unwrap();
    assert_eq!(out.status.code(), Some(3));

    let out = Command::new(exe).arg("task").output().unwrap();
    assert_eq!(out.status.code(), Some(64));
}
