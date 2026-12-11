// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:REALTIME: rendering, messages (adding, removing, switching off,
//! wiring, a filter swept across its middle, Keep key, loops, the pads, drum
//! machine and synth playing, hits, notes, a wave switch, tempo changes, the cue mix and its routes, an
//! effects unit switched between its effects) and
//! readings request no memory; loading a track requests none when
//! room was set up, and otherwise one 64 KB piece at a time. One test in this
//! file, because the allocation counter replaces the allocator of the whole binary.

use web_audio_kit::rig::{TwoDecks, two_deck_engine};
use web_audio_kit::{
    Control, Kind, Limits, Message, SEG_SAMPLES, kit_sound, test_material, to_pcm,
};

#[test]
fn the_audio_thread_calls_request_no_memory() {
    let limits = Limits::DEFAULT;
    let rig = TwoDecks::ids(&limits).unwrap();
    let (tone, split) = (limits.first(Kind::Tone), limits.first(Kind::Split) + 2);
    let filter = limits.first(Kind::Filter);
    let fx = limits.first(Kind::Fx);
    let mut e = two_deck_engine(48_000).unwrap();
    let mut readings = vec![0.0; e.reading_len()];
    let m = |frame, block, control, value| Message {
        frame,
        block,
        control,
        value,
    };
    // The players, with their sounds loaded beforehand (loading may request memory), playing throughout.
    let (pads, drums, synth) = (
        limits.first(Kind::Pads),
        limits.first(Kind::Drums),
        limits.first(Kind::Synth),
    );
    for (block, sounds) in [(pads, 0..16), (drums, 0..4)] {
        for k in sounds {
            let pcm = to_pcm(&kit_sound(k, 48_000).unwrap());
            assert!(e.load_sound(block, k, pcm.len(), 1, 48_000.0));
            assert!(pcm.chunks(SEG_SAMPLES).all(|c| e.append(block, c)));
        }
    }
    for msg in [
        m(0, pads, Control::Present, 1.0),
        m(0, pads, Control::Snap, 0.25),
        m(0, drums, Control::Present, 1.0),
        m(0, drums, Control::Steps1, 0x1111 as f64),
        m(0, drums, Control::Steps3, 0xFFFF as f64),
        m(0, drums, Control::Swing, 0.4),
        m(0, synth, Control::Present, 1.0),
    ] {
        assert!(e.send(msg));
    }
    let info = allocation_counter::measure(|| {
        for i in 0..3000u64 {
            let f = e.frame() + 64;
            let msgs: &[Message] = match i % 32 {
                0 => &[m(
                    f,
                    rig.deck[0],
                    Control::Rate,
                    1.0 + (i % 7) as f64 * 0.01,
                )],
                1 => &[m(f, rig.crossfader, Control::X, (i % 11) as f64 / 10.0)],
                // A tone joins the output's input b, then leaves again.
                2 => &[
                    m(f, tone, Control::Present, 1.0),
                    m(f, 0, Control::InB, tone as f64),
                    m(f, tone, Control::Cue, 1.0),
                ],
                // A split goes in after the tone, is switched off, and comes out.
                4 => &[
                    m(f, split, Control::Present, 1.0),
                    m(f, split, Control::InA, tone as f64),
                    m(f, 0, Control::InB, split as f64),
                ],
                6 => &[
                    m(f, split, Control::On, 0.0),
                    m(f, rig.split[1], Control::KillMid, 1.0),
                ],
                8 => &[
                    m(f, 0, Control::InB, tone as f64),
                    m(f, split, Control::Present, 0.0),
                ],
                10 => &[
                    m(f, tone, Control::On, 0.0),
                    m(f, rig.split[1], Control::KillMid, 0.0),
                ],
                12 => &[
                    m(f, 0, Control::InB, -1.0),
                    m(f, tone, Control::Present, 0.0),
                ],
                // A filter goes in after deck 1, sweeps across its middle, is switched off and comes out.
                3 => &[
                    m(f, filter, Control::Present, 1.0),
                    m(f, filter, Control::InA, rig.deck[0] as f64),
                    m(f, rig.split[0], Control::InA, filter as f64),
                ],
                5 => &[
                    m(f, filter, Control::Filter, -0.5),
                    m(f, filter, Control::Edge, 0.7),
                ],
                7 => &[m(f, filter, Control::Filter, 0.4)],
                9 => &[m(f, filter, Control::On, 0.0)],
                11 => &[
                    m(f, rig.split[0], Control::InA, rig.deck[0] as f64),
                    m(f, filter, Control::Present, 0.0),
                ],
                14 => &[m(f, rig.deck[1], Control::Seek, (i * 100) as f64)],
                // The headphones: deck 2's channel cued, Split, the blend and the level moved, then back.
                24 => &[
                    m(f, rig.fader[1], Control::Cue, 1.0),
                    m(f, 0, Control::Route, 1.0),
                ],
                25 => &[
                    m(f, 0, Control::Blend, (i % 5) as f64 / 4.0),
                    m(f, 0, Control::Phones, 0.5 + (i % 3) as f64 * 0.25),
                ],
                26 => &[
                    m(f, rig.fader[1], Control::Cue, 0.0),
                    m(f, 0, Control::Route, 0.0),
                ],
                // An effects unit goes in after the crossfader, is engaged, switched between its
                // effects with its time and the desk's tempo changed, switched off and comes out.
                27 => &[
                    m(f, fx, Control::Present, 1.0),
                    m(f, fx, Control::InA, rig.crossfader as f64),
                    m(f, rig.master, Control::InA, fx as f64),
                    m(f, fx, Control::Engage, 1.0),
                ],
                28 => &[
                    m(f, fx, Control::Effect, (i / 20 % 3) as f64),
                    m(
                        f,
                        fx,
                        Control::Beats,
                        [0.25, 0.75, 2.0][(i / 20 % 3) as usize],
                    ),
                    m(f, 0, Control::Tempo, 100.0 + (i % 50) as f64),
                ],
                29 => &[m(f, fx, Control::On, 0.0)],
                31 => &[
                    m(f, rig.master, Control::InA, rig.crossfader as f64),
                    m(f, fx, Control::Present, 0.0),
                ],
                16 => &[m(f, rig.limiter, Control::On, (i % 40 / 20) as f64)],
                // Keep key on deck 0 (its stage runs through its delay, then plays), a jump and a
                // tempo outside the stage's range (back to the plain speed change); a loop on deck 1
                // that wraps, is halved and is left.
                13 => &[m(f, rig.deck[0], Control::Keep, 1.0)],
                15 => &[
                    m(f, rig.deck[1], Control::LoopIn, (i * 100) as f64),
                    m(f, rig.deck[1], Control::LoopOut, (i * 100 + 3_000) as f64),
                    m(f, rig.deck[1], Control::Loop, 1.0),
                ],
                17 => &[
                    m(f, rig.deck[0], Control::Seek, (i * 50) as f64),
                    m(f, rig.deck[1], Control::LoopOut, (i * 100 + 1_500) as f64),
                ],
                18 => &[m(f, rig.deck[0], Control::Rate, -1.0 - (i % 3) as f64)],
                19 => &[
                    m(f, rig.deck[1], Control::Loop, (i % 40 / 20) as f64),
                    m(f, rig.deck[0], Control::Keep, (i % 60 / 40) as f64),
                ],
                // The players: hits, notes (nine, so the oldest is taken), a wave switch, the tempo.
                20 => &[
                    m(f, pads, Control::Hit, (i % 16) as f64),
                    m(f, synth, Control::NoteOn, 110.0 + (i % 9) as f64 * 37.0),
                ],
                21 => &[
                    m(f, synth, Control::Wave, (i % 4) as f64),
                    m(f, synth, Control::Filter, -((i % 5) as f64) / 5.0),
                    m(f, drums, Control::Swing, (i % 3) as f64 / 3.0),
                ],
                22 => &[
                    m(
                        f,
                        synth,
                        Control::NoteOff,
                        110.0 + ((i + 5) % 9) as f64 * 37.0,
                    ),
                    m(f, 0, Control::Tempo, 100.0 + (i % 50) as f64),
                ],
                23 => &[
                    m(f, drums, Control::On, (i % 40 / 20) as f64),
                    m(f, 0, Control::Beat, (i % 8) as f64),
                ],
                _ => &[],
            };
            for &msg in msgs {
                assert!(e.send(msg));
            }
            e.render(128);
            if i % 6 == 0 {
                e.readings(&mut readings);
            }
        }
    });
    println!(
        "allocations while rendering 3000 blocks with messages: {}",
        info.count_total
    );
    assert_eq!(info.count_total, 0);
    assert_eq!(e.refused(), 0);

    // Loading into room set up beforehand requests nothing; a second load reuses it.
    let frames = 7 * SEG_SAMPLES / 4 + 77;
    let pcm = to_pcm(&test_material(48_000.0, frames));
    let deck = limits.first(Kind::Deck) + 3;
    assert!(e.reserve(deck, frames, 2));
    let info = allocation_counter::measure(|| {
        for _ in 0..2 {
            assert!(e.load(deck, frames, 2, 48_000.0));
            for part in pcm.chunks(SEG_SAMPLES) {
                assert!(e.append(deck, part));
            }
        }
    });
    assert_eq!(info.count_total, 0);

    // Without room, memory comes one 64 KB piece per chunk at most.
    let deck = deck - 1;
    assert!(e.load(deck, frames, 2, 48_000.0));
    for part in pcm.chunks(SEG_SAMPLES) {
        let info = allocation_counter::measure(|| assert!(e.append(deck, part)));
        assert!(
            info.count_total <= 1 && info.bytes_total <= 2 * SEG_SAMPLES as u64,
            "{info:?}"
        );
    }

    // The counter does count: one small vector is one allocation.
    let probe = allocation_counter::measure(|| {
        std::hint::black_box(vec![0.0_f64; 16]);
    });
    assert_eq!(probe.count_total, 1);
}
