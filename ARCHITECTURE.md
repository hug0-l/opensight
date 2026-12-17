# OpenSight architecture (draft)

- `src/engine.rs` — transport-agnostic `Engine::handle_text(&str) -> Vec<String>`: lowercased
  plain-text matching, JSON replies, state (document/captions/licence/server port).
- next: `model` (document, tracks), `media` (containers/codecs), `ui`, `export`.
- Codec policy: native for open formats; patent-encumbered codecs through an optional runtime
  FFmpeg bridge (separate dynamic library / process).
