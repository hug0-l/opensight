//! SW-03 URI handling: library + CLI integration tests.
use std::process::Command;

use opensight_engine::uri::{dispatch, parse_uri, percent_decode, UriAction};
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
fn parse_license_uri() {
    assert_eq!(parse_uri("switch-license://activate"), UriAction::License);
    assert_eq!(dispatch("switch-license://"), UriAction::License);
    assert_eq!(parse_uri("switch-license://help?topic=activation"), UriAction::License);
    assert_eq!(parse_uri("SWITCH-LICENSE://anything"), UriAction::License);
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
    assert_eq!(license["action"], "license");
    assert!(license.get("file").is_none());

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
