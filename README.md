# OpenSight

Rust clean-room reimplementation of a Telestream Switch-class media player, inspector and
converter (Windows x64 first, portable core).

- Specification: `../cleanroom-spec/20-switch-6.0-spec.md`, `21-switch-options-workflows-deepdive.md`
- Mechanism / native-verified Engine protocol: `../cleanroom-spec/evidence/switch-engine-native-findings.md`
- Clean-room rules: `../cleanroom-spec/01-methodology.md`; decisions: `../cleanroom-spec/96-unknowns-register.md`

## Status
- [x] `opensight-engine` crate: Engine plain-text command dispatcher (spec 20 §9.1), WebSocket server, URI dispatch (SW-03), analysis providers (SW-04), HDR tone-map module, WAV trim + tests
- [x] optional runtime FFmpeg/FFprobe bridge (`ffprobe` / `frame` CLI; env overrides `OPENSIGHT_FFMPEG`, `OPENSIGHT_FFPROBE`; never a static GPL link)
- [ ] native demux/decode for additional open containers; export presets & full converter pipeline
- [ ] player / inspector UI (editable-field matrix, per-format inspector rows)
- [ ] conformance S-01..S-34, W-31..W-33

## Verify
    cargo test -p opensight-engine
    cargo run -p opensight-engine --bin opensight-engine    # stdin: one command per line
    cargo run --bin opensight -- ffprobe <file>               # FFmpeg bridge JSON (optional install)
    cargo run --bin opensight -- frame <in> <out.png> [secs]  # extract one frame
