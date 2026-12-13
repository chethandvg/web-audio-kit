// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:SCRIPT-NATIVE and webaudio:READINGS: the message scripts render
//! with nothing refused and the same sound in any block size; the readings name
//! the right band and the deck's place.

mod support;

use signal_core::SplitMix64;
use support::{Script, script};
use web_audio_kit::{Control, Engine, Kind, Limits, Message, READING_STRIDE, describe};

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

#[test]
fn scripts_render_the_same_in_any_block_size_with_nothing_refused() {
    for name in [
        "two-deck.json",
        "no-click.json",
        "loop-cue.json",
        "beats.json",
        "cue.json",
        "fx.json",
        "record.json",
        "looper.json",
    ] {
        let s: Script = script(name);
        let (a, ea) = s.render(|| 128).unwrap();
        let mut rng = SplitMix64::new(7);
        let (b, eb) = s.render(|| (rng.next_u64() % 128 + 1) as usize).unwrap();
        assert_eq!((ea.refused(), eb.refused()), (0, 0), "{name}");
        // Bit for bit (see tests/properties.rs).
        let worst = a
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max);
        let differ = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x.to_bits() != y.to_bits())
            .count();
        println!("{name}: random block sizes: {differ} samples differ, by at most {worst:e}");
        assert_eq!(
            (differ, worst),
            (0, 0.0),
            "{name}: block sizes changed the sound"
        );
        assert!(a.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "{name}");
        println!(
            "{name}: {} frames of {} channels, RMS {:.4}",
            a.len() / s.channels,
            s.channels,
            rms(&a)
        );
        assert!(rms(&a) > 0.01, "{name} is silent");
    }
}

#[test]
fn the_rig_responds_to_its_messages() {
    let s = script("two-deck.json");
    let (out, e) = s.render(|| 128).unwrap();
    let at = |f: usize, n: usize| rms(&out[2 * f..2 * (f + n)]);
    // Under the sharp curve at x = 0.9 both decks are at full level, so pausing
    // deck 1 (240000) or switching deck 2 off (336000) clearly drops the level,
    // and switching deck 2 on again (348000) brings it back.
    let (both, paused) = (at(230_000, 4800), at(250_000, 4800));
    let (both2, off, back) = (at(330_000, 4800), at(340_000, 4800), at(352_000, 4800));
    println!(
        "RMS: both {both:.4}, deck 1 paused {paused:.4}; both {both2:.4}, deck 2 off {off:.4}, on again {back:.4}"
    );
    assert!(paused < 0.85 * both && off < 0.85 * both2 && back > 0.85 * both2);
    assert!(at(24_000, 4800) > 0.02);
    // The decks' places: deck 2 jumped to 48000 at 168000 (plus the fade-out) and
    // ran on at 0.97 · 44100/48000 per frame.
    let p2 = e.position(2).unwrap();
    assert!(
        p2 > 48_000.0 && p2 < 48_000.0 + 216_240.0 * 0.97 * 44_100.0 / 48_000.0 + 1.0,
        "{p2}"
    );
}

#[test]
fn readings_name_the_right_band_and_the_place() {
    let limits = Limits::DEFAULT;
    let tone = limits.first(Kind::Tone);
    for (hz, band) in [(80.0, 0), (1000.0, 1), (9000.0, 2)] {
        let mut e = Engine::new(48_000, limits).unwrap();
        for (control, value) in [(Control::Present, 1.0), (Control::Freq, hz)] {
            assert!(e.send(Message {
                frame: 0,
                block: tone,
                control,
                value
            }));
        }
        let mut r = vec![0.0; e.reading_len()];
        e.render_into(24_000, &mut Vec::new());
        e.readings(&mut r);
        e.render_into(12_000, &mut Vec::new());
        e.readings(&mut r);
        assert_eq!(r[0], 36_000.0);
        let at = 1 + READING_STRIDE * tone;
        let levels = &r[at..at + 3];
        for (b, &v) in levels.iter().enumerate() {
            if b != band {
                assert!(levels[band] > 10.0 * v, "{hz} Hz: {levels:?}");
            }
        }
        // A sine of level 0.5 has an RMS of 0.354; the band holds nearly all of it.
        assert!(
            (levels[band] - 0.5 / 2f64.sqrt()).abs() < 0.03,
            "{hz} Hz: {levels:?}"
        );
    }
    let s = script("two-deck.json");
    let mut e = s.engine().unwrap();
    e.render_into(4800, &mut Vec::new());
    let mut r = vec![0.0; e.reading_len()];
    e.readings(&mut r);
    assert_eq!(r[1 + READING_STRIDE + 3], e.position(1).unwrap());
    assert_eq!(e.position(1), Some(4800.0 * 1.02));
}

/// An engine at 48 kHz whose first deck holds `seconds` of a 44.1 kHz track
/// (so it moves 44100/48000 track frames a frame, times its rate) and is added; `playing` starts it.
fn one_deck(seconds: usize, playing: bool) -> (Engine, usize) {
    let mut e = Engine::new(48_000, Limits::DEFAULT).unwrap();
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let frames = seconds * 44_100;
    assert!(e.load(deck, frames, 1, 44_100.0));
    assert!(e.append(deck, &vec![1000; frames]));
    let play = f64::from(u8::from(playing));
    for (control, value) in [
        (Control::Present, 1.0),
        (Control::Rate, 1.03),
        (Control::Play, play),
    ] {
        assert!(e.send(Message {
            frame: 0,
            block: deck,
            control,
            value
        }));
    }
    (e, deck)
}

fn at(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

/// webaudio:SHIFT: a shift moves the place by exactly its amount, counted from
/// where the deck is at the jump, so it does not matter when the message lands.
#[test]
fn a_shift_moves_the_place_by_its_amount_whenever_it_lands() {
    let d = 12_345.678;
    let (mut reference, deck) = one_deck(20, true);
    reference.render_into(240_000, &mut Vec::new());
    let unmoved = reference.position(deck).unwrap();
    for frame in [1_000, 3_333, 100_000] {
        let (mut e, _) = one_deck(20, true);
        assert!(e.send(at(frame, deck, Control::Shift, d)));
        e.render_into(240_000, &mut Vec::new());
        let moved = e.position(deck).unwrap() - unmoved;
        println!("a shift landing at frame {frame}: moved {moved} track frames (asked {d})");
        assert!(
            (moved - d).abs() < 1e-6,
            "landing at {frame}: moved {moved}"
        );
        assert_eq!(e.refused(), 0);
    }
    // A stopped deck moves at once; a move past the start stops there.
    let (mut e, _) = one_deck(20, false);
    e.render_into(1_000, &mut Vec::new());
    assert!(e.send(at(1_000, deck, Control::Shift, 500.25)));
    e.render_into(10, &mut Vec::new());
    assert_eq!(e.position(deck), Some(500.25));
    assert!(e.send(at(1_010, deck, Control::Shift, -9_000.0)));
    e.render_into(10, &mut Vec::new());
    assert_eq!(e.position(deck), Some(0.0));
    // While a playing deck fades out: a seek then a shift lands at the seek's
    // place plus the shift; a shift then a seek lands at the seek's place.
    for (first, second, want) in [
        ((Control::Seek, 30_000.0), (Control::Shift, 700.0), 30_700.0),
        ((Control::Shift, 700.0), (Control::Seek, 30_000.0), 30_000.0),
    ] {
        let (mut e, _) = one_deck(20, true);
        e.render_into(48_000, &mut Vec::new());
        assert!(e.send(at(48_000, deck, first.0, first.1)));
        assert!(e.send(at(48_001, deck, second.0, second.1)));
        e.render_into(2 * e.glide_frames() as usize + 2, &mut Vec::new());
        let place = e.position(deck).unwrap();
        // Two frames after the jump lands (two glides after it is applied: the fade-out, the switch
        // to a glide of track short of the place, the fade-in) the deck has moved two frames' worth
        // (under 2) from the place it went to.
        assert!(
            place >= want && place < want + 2.0,
            "{first:?} then {second:?}: {place}, want {want}"
        );
    }
}

#[test]
fn the_generated_files_are_current() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for (path, text) in describe::FILES.iter().zip(describe::files()) {
        let on_disk = std::fs::read_to_string(root.join(path))
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            on_disk == text,
            "{path} is stale: run `cargo run --example describe -- --write`"
        );
    }
}
