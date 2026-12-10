// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Writes the test material as a 16-bit WAV file (signal-core's writer), for
//! the browser runs that decode a file and load it into a deck.
//! Usage: cargo run --release --example media -- <out.wav> [seconds] [sample rate]

use web_audio_kit::test_material;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args
        .first()
        .ok_or("usage: media <out.wav> [seconds] [sample rate]")?;
    let seconds: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30.0);
    let rate: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(44_100);
    let x: Vec<f64> = test_material(f64::from(rate), (seconds * f64::from(rate)) as usize)
        .into_iter()
        .map(f64::from)
        .collect();
    let wav = signal_core::write_wav(&x, 2, rate, 1).map_err(|e| e.to_string())?;
    if let Some(dir) = std::path::Path::new(out).parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(out, wav).map_err(|e| format!("{out}: {e}"))?;
    println!("wrote {out}: {seconds} s of stereo at {rate} Hz");
    Ok(())
}
