// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Writes the files generated from the engine's table (the JavaScript table and
//! the JSON Schemas), or checks them.
//! Usage: cargo run --example describe -- [--write]

use std::path::Path;
use web_audio_kit::describe;

fn main() -> Result<(), String> {
    let write = std::env::args().any(|a| a == "--write");
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut stale = Vec::new();
    for (path, text) in describe::FILES.iter().zip(describe::files()) {
        let file = root.join(path);
        let now = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if now == text {
            continue;
        }
        if write {
            std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&file, text).map_err(|e| format!("{path}: {e}"))?;
            println!("wrote {path}");
        } else {
            stale.push(*path);
        }
    }
    if stale.is_empty() {
        Ok(())
    } else {
        Err(format!("stale (run with --write): {}", stale.join(", ")))
    }
}
