// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Renders a message script natively: the answer the browser's offline render
//! is compared with.
//! Usage: cargo run --release --example render -- <script.json> <out.f32> [master]
//! The output is the script's channels (2, or 4 with the headphones) interleaved,
//! 32-bit floats, little-endian; with `master`, the master rows the recording tap
//! reads, left and right interleaved.

#[path = "../tests/support/mod.rs"]
mod support;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (script, out, master) = match args.as_slice() {
        [script, out] => (script, out, false),
        [script, out, m] if m == "master" => (script, out, true),
        _ => return Err("usage: render <script.json> <out.f32> [master]".into()),
    };
    let s = support::load(script)?;
    let (sound, engine) = if master {
        s.render_master()?
    } else {
        s.render(|| 128)?
    };
    let bytes: Vec<u8> = sound.iter().flat_map(|v| v.to_le_bytes()).collect();
    if let Some(dir) = std::path::Path::new(out).parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(out, bytes).map_err(|e| format!("{out}: {e}"))?;
    println!(
        "rendered {script}: {} frames at {} Hz, {} messages, {} refused",
        s.frames,
        s.sample_rate,
        s.messages.len(),
        engine.refused()
    );
    Ok(())
}
