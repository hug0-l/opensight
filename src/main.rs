use std::io::{self, BufRead, Write};

fn main() {
    let stdin = io::stdin();
    let mut eng = opensight_engine::Engine::new();
    let mut out = io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        for reply in eng.handle_text(&line) {
            let _ = writeln!(out, "{reply}");
        }
    }
}
