// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Times one 128-frame block natively: the full two-deck rig (two decks
//! playing, a split and a channel fader each, the crossfader, a master gain,
//! the limiter and the output, every block metered), and the four-deck rig
//! with Keep key on every deck, playing, with all four decks jumping
//! together every 2 s, and jumping with every deck's tempo moved on every
//! block. Each deck loops its material, so no block is timed in silence.
//! The two-deck rig is also timed with an effects unit after it running its echo, its reverb or
//! its flanger at full amount.
//! With `players` after the number of blocks, the pads, the drum machine and the synth play too on
//! the two-deck rig, at their heaviest (`rig::add_players`; all sixteen pads struck again every 256
//! blocks), with a looper that records the pads and the drum machine and plays four layers from 11 s on.
//! Usage: cargo run --release --example bench -- [blocks] [players]. Prints JSON, one object per rig and sample rate.

use std::hint::black_box;
use std::time::Instant;
use web_audio_kit::{
    BLOCK,
    rig::{
        add_players, bench_block, four_deck_engine, strike_pads, two_deck_engine,
        two_deck_fx_engine,
    },
};

fn main() -> Result<(), String> {
    let blocks: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_000)
        .max(1);
    let players = std::env::args().nth(2).as_deref() == Some("players");
    let mut lines = Vec::new();
    for (rig, jumps, ride, effect) in [
        ("two decks", false, false, -1.0),
        ("two decks, echo", false, false, 0.0),
        ("two decks, reverb", false, false, 1.0),
        ("two decks, flanger", false, false, 2.0),
        ("four decks, Keep key", false, false, -1.0),
        (
            "four decks, Keep key, all jumping every 2 s",
            true,
            false,
            -1.0,
        ),
        (
            "four decks, Keep key, all jumping every 2 s, tempo moved every block",
            true,
            true,
            -1.0,
        ),
    ] {
        for sample_rate in [44_100u32, 48_000] {
            let two = rig == "two decks";
            let mut e = if effect >= 0.0 {
                two_deck_fx_engine(sample_rate, effect)?
            } else if two {
                two_deck_engine(sample_rate)?
            } else {
                four_deck_engine(sample_rate, true)?
            };
            let players = players && two;
            if players {
                add_players(&mut e)?;
            }
            for _ in 0..1000 {
                bench_block(&mut e, jumps, ride);
            }
            let mut us = Vec::with_capacity(blocks);
            for i in 0..blocks {
                if players && i % 256 == 0 {
                    strike_pads(&mut e)?; // about every 0.7 s, so the pads always ring
                }
                let start = Instant::now();
                bench_block(&mut e, jumps, ride);
                us.push(start.elapsed().as_nanos() as f64 / 1000.0);
                black_box(e.out[0][0]);
            }
            us.sort_by(f64::total_cmp);
            let mean = us.iter().sum::<f64>() / blocks as f64;
            let q = |p: f64| us[((blocks - 1) as f64 * p).round() as usize];
            let budget = BLOCK as f64 / f64::from(sample_rate) * 1e6;
            lines.push(format!(
            "{{\"rig\":\"{rig}\",\"sample_rate\":{sample_rate},\"players\":{players},\"blocks\":{blocks},\"mean_us\":{mean:.2},\"p50_us\":{:.2},\"p99_us\":{:.2},\"p999_us\":{:.2},\"max_us\":{:.2},\"budget_us\":{budget:.1},\"mean_share_of_budget\":{:.4},\"p99_share_of_budget\":{:.4}}}",
            q(0.5),
            q(0.99),
            q(0.999),
            us[blocks - 1],
            mean / budget,
            q(0.99) / budget
        ));
        }
    }
    println!("[\n{}\n]", lines.join(",\n"));
    Ok(())
}
