// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:LOOPER-REALTIME: a looper that records, overdubs, undoes, clears, is switched off and
//! on, has its Play and level moved while the desk's tempo and place change, requests no memory
//! while it renders, in blocks of random size; its room is requested only inside
//! `Engine::reserve_layer`. One test in this file, because the allocation counter replaces the
//! allocator of the whole binary.

use signal_core::SplitMix64;
use web_audio_kit::rig::{TwoDecks, two_deck_engine};
use web_audio_kit::{Control, Kind, LOOP_LAYERS, Limits, Message};

#[test]
fn the_looper_requests_no_memory_while_it_renders() {
    let limits = Limits::DEFAULT;
    let rig = TwoDecks::ids(&limits).unwrap();
    let l = limits.first(Kind::Looper);
    let mut e = two_deck_engine(48_000).unwrap();
    // Its room: four layers of 4 s each, requested inside reserve_layer only, and once.
    let frames = 4 * 48_000;
    let made = allocation_counter::measure(|| {
        assert!((0..LOOP_LAYERS).all(|_| e.reserve_layer(l, frames)));
    });
    let again = allocation_counter::measure(|| assert!(e.reserve_layer(l, frames)));
    println!(
        "room for {LOOP_LAYERS} layers of {frames} frames: {} allocations, {} bytes; asked again: {}",
        made.count_total, made.bytes_total, again.count_total
    );
    assert_eq!(made.count_total, LOOP_LAYERS as u64);
    assert!(made.bytes_total >= (LOOP_LAYERS * frames * 2 * 4) as u64);
    assert_eq!(again.count_total, 0);
    let m = |frame, block, control, value| Message {
        frame,
        block,
        control,
        value,
    };
    // The looper hears the crossfader, and the output hears it beside the rig; a bar is 0.8 s.
    for msg in [
        m(0, l, Control::Present, 1.0),
        m(0, l, Control::InA, rig.crossfader as f64),
        m(0, l, Control::Play, 1.0),
        m(0, 0, Control::InB, l as f64),
        m(0, 0, Control::Tempo, 300.0),
    ] {
        assert!(e.send(msg));
    }
    let mut rng = SplitMix64::new(11);
    let mut readings = vec![0.0; e.reading_len()];
    let (mut sent, mut layers) = (0, 0);
    let info = allocation_counter::measure(|| {
        for i in 0..3000u64 {
            let f = e.frame() + 64;
            let msg = match i % 2000 {
                0 => Some(m(f, l, Control::Record, 1.0)),
                1300 => Some(m(f, l, Control::Overdub, 1.0)),
                1500 => Some(m(f, l, Control::Undo, 1.0)),
                1600 => Some(m(f, l, Control::On, 0.0)),
                1650 => Some(m(f, l, Control::On, 1.0)),
                1700 => Some(m(f, l, Control::Play, 0.0)),
                1720 => Some(m(f, l, Control::Play, 1.0)),
                1750 => Some(m(f, l, Control::Level, 0.6)),
                1800 => Some(m(f, 0, Control::Tempo, 280.0 + (i % 3) as f64 * 10.0)),
                1850 => Some(m(f, 0, Control::Beat, 2.0)),
                1950 => Some(m(f, l, Control::Clear, 1.0)),
                _ => None,
            };
            if let Some(msg) = msg {
                assert!(e.send(msg));
                sent += 1;
            }
            e.render((rng.next_u64() % 128 + 1) as usize);
            if i % 6 == 0 {
                e.readings(&mut readings);
            }
            layers = layers.max(
                (0..LOOP_LAYERS)
                    .filter(|&k| e.loop_layer(l, k).is_some())
                    .count(),
            );
        }
    });
    println!(
        "allocations while the looper rendered 3000 blocks of random size with {sent} messages ({} refused): {}; \
         at most {layers} layers at once",
        e.refused(),
        info.count_total
    );
    assert_eq!(info.count_total, 0);
    assert!(layers >= 2 && e.refused() < sent);
}
