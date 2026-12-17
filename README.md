# OpenSight

Rust clean-room reimplementation of a Telestream Switch-class media player, inspector and
converter (Windows x64 first, portable core).

- Specification: `../cleanroom-spec/20-switch-6.0-spec.md`, `21-switch-options-workflows-deepdive.md`
- Mechanism / native-verified Engine protocol: `../cleanroom-spec/evidence/switch-engine-native-findings.md`
- Clean-room rules: `../cleanroom-spec/01-methodology.md`; decisions: `../cleanroom-spec/96-unknowns-register.md`

## Status
- [x] `opensight-engine` crate: Engine plain-text command dispatcher (spec 20 §9.1) + tests
- [ ] media core (demux/decode; optional FFmpeg bridge via runtime plugin, no static GPL link)
- [ ] player / inspector / export pipeline
- [ ] conformance S-01..S-30

## Verify
    cargo test -p opensight-engine
    cargo run -p opensight-engine --bin opensight-engine    # stdin: one command per line
