// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:REALTIME: rendering, messages (adding, removing, switching off,
//! wiring, a filter swept across its middle) and readings request no memory; loading a track requests none when
//! room was set up, and otherwise one 64 KB piece at a time. One test in this
//! file, because the allocation counter replaces the allocator of the whole binary.

use web_audio_kit::rig::{TwoDecks, two_deck_engine};
use web_audio_kit::{Control, Kind, Limits, Message, SEG_SAMPLES, test_material, to_pcm};

#[test]
fn the_audio_thread_calls_request_no_memory() {
    let limits = Limits::DEFAULT;
    let rig = TwoDecks::ids(&limits).unwrap();
    let (tone, split) = (limits.first(Kind::Tone), limits.first(Kind::Split) + 2);
    let filter = limits.first(Kind::Filter);
    let mut e = two_deck_engine(48_000).unwrap();
    let mut readings = vec![0.0; e.reading_len()];
    let m = |frame, block, control, value| Message {
        frame,
        block,
        control,
        value,
    };
    let info = allocation_counter::measure(|| {
        for i in 0..3000u64 {
            let f = e.frame() + 64;
            let msgs: &[Message] = match i % 20 {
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
                16 => &[m(f, rig.limiter, Control::On, (i % 40 / 20) as f64)],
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
