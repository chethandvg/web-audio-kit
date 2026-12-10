// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Times one 128-frame block of the full two-deck rig natively (two decks
//! playing, a split and a channel fader each, the crossfader, a master gain,
//! the limiter and the output, every block metered).
//! Usage: cargo run --release --example bench -- [blocks]. Prints JSON, one object per sample rate.

use std::hint::black_box;
use std::time::Instant;
use web_audio_kit::{BLOCK, rig::two_deck_engine};

fn main() -> Result<(), String> {
    let blocks: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_000)
        .max(1);
    let mut lines = Vec::new();
    for sample_rate in [44_100u32, 48_000] {
        let mut e = two_deck_engine(sample_rate)?;
        for _ in 0..1000 {
            e.render(BLOCK);
        }
        let mut us = Vec::with_capacity(blocks);
        for _ in 0..blocks {
            let start = Instant::now();
            e.render(BLOCK);
            us.push(start.elapsed().as_nanos() as f64 / 1000.0);
            black_box(e.out[0][0]);
        }
        us.sort_by(f64::total_cmp);
        let mean = us.iter().sum::<f64>() / blocks as f64;
        let q = |p: f64| us[((blocks - 1) as f64 * p).round() as usize];
        let budget = BLOCK as f64 / f64::from(sample_rate) * 1e6;
        lines.push(format!(
            "{{\"sample_rate\":{sample_rate},\"blocks\":{blocks},\"mean_us\":{mean:.2},\"p50_us\":{:.2},\"p99_us\":{:.2},\"p999_us\":{:.2},\"max_us\":{:.2},\"budget_us\":{budget:.1},\"mean_share_of_budget\":{:.4},\"p99_share_of_budget\":{:.4}}}",
            q(0.5),
            q(0.99),
            q(0.999),
            us[blocks - 1],
            mean / budget,
            q(0.99) / budget
        ));
    }
    println!("[\n{}\n]", lines.join(",\n"));
    Ok(())
}
