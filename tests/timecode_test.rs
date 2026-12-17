use opensight_engine::timecode::{Timecode, FPS_2997};

#[test]
fn parse_format_and_frame_numbers() {
    let tc = Timecode::parse("01:00:00:00").unwrap();
    assert!(!tc.drop_frame);
    assert_eq!(tc.to_frame_number(25.0), 90000);
    assert_eq!(tc.to_frame_number(50.0), 180000);
    assert_eq!(tc.format(false), "01:00:00:00");

    let tc2 = Timecode::from_frame_number(90000, 25.0, false);
    assert_eq!((tc2.hours, tc2.minutes, tc2.seconds, tc2.frames), (1, 0, 0, 0));
    let tc3 = Timecode::from_frame_number(12345, 25.0, false);
    assert_eq!(tc3.format(false), "00:08:13:20");
    assert_eq!(Timecode::parse("00:08:13:20").unwrap().to_frame_number(25.0), 12345);
}

#[test]
fn drop_frame_2997_rules() {
    // 01:00:00;00 at 29.97 DF = 30*3600*... minus dropped numbers: 108000 - 108 = 107892
    let t = Timecode::parse("01:00:00;00").unwrap();
    assert!(t.drop_frame);
    assert_eq!(t.to_frame_number(FPS_2997), 107892);
    let back = Timecode::from_frame_number(107892, FPS_2997, true);
    assert_eq!(back.format(true), "01:00:00;00");
    // minute 0 is full (1800 frames); at minute 1 labels ;00 and ;01 are skipped
    assert_eq!(Timecode::from_frame_number(1798, FPS_2997, true).format(true), "00:00:59;28");
    assert_eq!(Timecode::from_frame_number(1799, FPS_2997, true).format(true), "00:00:59;29");
    assert_eq!(Timecode::from_frame_number(1800, FPS_2997, true).format(true), "00:01:00;02");
    assert_eq!(Timecode::parse("00:01:00;02").unwrap().to_frame_number(FPS_2997), 1800);
    // minute 10 does not drop -> 00:10:00;00 exists and round-trips
    let m10 = Timecode::parse("00:10:00;00").unwrap();
    let n = m10.to_frame_number(FPS_2997);
    assert_eq!(n, 17982);
    assert_eq!(Timecode::from_frame_number(n, FPS_2997, true).format(true), "00:10:00;00");
}

#[test]
fn rejects_bad_timecodes() {
    assert!(Timecode::parse("01:00:00").is_err());
    assert!(Timecode::parse("aa:00:00:00").is_err());
    assert!(Timecode::parse("00:61:00:00").is_err());
}
