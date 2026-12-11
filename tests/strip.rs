// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:FILTER and webaudio:GAIN-3DB: the blocks of a channel strip. The
//! filter in the middle, and any block switched off, passes its input bit for
//! bit; the filter's two sides cut what they should; a gain of +3 dB (the
//! channel's Gain at its top) is exactly +3 dB; the peak reading is the largest
//! absolute sample.

mod support;

use support::largest_jump;
use web_audio_kit::{Control, Engine, Kind, Limits, Message, READING_STRIDE};

const SR: u32 = 48_000;

fn m(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

/// A tone at `hz` and `level` through `block` (if any) to the output, with
/// `more` messages; `frames` rendered, interleaved stereo.
fn render(hz: f64, level: f64, block: Option<usize>, more: &[Message], frames: usize) -> Vec<f32> {
    let limits = Limits::DEFAULT;
    let tone = limits.first(Kind::Tone);
    let mut e = Engine::new(SR, limits).unwrap();
    let mut msgs = vec![
        m(0, tone, Control::Present, 1.0),
        m(0, tone, Control::Freq, hz),
        m(0, tone, Control::Level, level),
    ];
    match block {
        Some(b) => msgs.extend([
            m(0, b, Control::Present, 1.0),
            m(0, b, Control::InA, tone as f64),
            m(0, 0, Control::InA, b as f64),
        ]),
        None => msgs.push(m(0, 0, Control::InA, tone as f64)),
    }
    msgs.extend_from_slice(more);
    for msg in msgs {
        assert!(e.send(msg), "{msg:?}");
    }
    let mut out = Vec::new();
    e.render_into(frames, &mut out);
    assert_eq!(e.refused(), 0);
    out
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

#[test]
fn the_filter_in_the_middle_and_off_passes_its_input_bit_for_bit() {
    let filter = Limits::DEFAULT.first(Kind::Filter);
    let gain = Limits::DEFAULT.first(Kind::Gain);
    for hz in [40.0, 440.0, 5000.0, 15_000.0] {
        let dry = render(hz, 0.8, None, &[], 24_000);
        // Added in the middle (the default), with full Edge: it fades in and passes the tone unchanged.
        let middle = render(
            hz,
            0.8,
            Some(filter),
            &[m(0, filter, Control::Edge, 1.0)],
            24_000,
        );
        // Swept to a low-pass and back to the middle: from the end of the glide back, unchanged again.
        let back = render(
            hz,
            0.8,
            Some(filter),
            &[
                m(4800, filter, Control::Filter, -0.7),
                m(9600, filter, Control::Filter, 0.0),
            ],
            24_000,
        );
        // Switched off while it cuts: once off, it gives its dry input.
        let off = render(
            hz,
            0.8,
            Some(filter),
            &[
                m(0, filter, Control::Filter, 0.8),
                m(4800, filter, Control::On, 0.0),
            ],
            24_000,
        );
        // A gain and a split switched off give their input too.
        let gain_off = render(
            hz,
            0.8,
            Some(gain),
            &[
                m(0, gain, Control::Gain, 3.0),
                m(4800, gain, Control::On, 0.0),
            ],
            24_000,
        );
        let same = |x: &[f32], from: usize| {
            x[2 * from..]
                .iter()
                .zip(&dry[2 * from..])
                .all(|(a, b)| a.to_bits() == b.to_bits())
        };
        assert!(same(&middle, 0), "{hz} Hz: the middle changed the sound");
        assert!(same(&back, 9600 + 240), "{hz} Hz: back in the middle");
        assert!(same(&off, 4800 + 240), "{hz} Hz: off");
        assert!(same(&gain_off, 4800 + 240), "{hz} Hz: a gain off");
    }
}

#[test]
fn the_filter_cuts_below_and_above() {
    let filter = Limits::DEFAULT.first(Kind::Filter);
    let level = |hz: f64, k: f64| {
        let out = render(
            hz,
            0.5,
            Some(filter),
            &[m(0, filter, Control::Filter, k)],
            48_000,
        );
        20.0 * (rms(&out[48_000..]) / rms(&render(hz, 0.5, None, &[], 48_000)[48_000..])).log10()
    };
    // At -0.5 the low-pass is at 20 kHz · (20/20 kHz)^0.5 = 632 Hz, and at +0.5 the high-pass too
    // (mixing-core's filter_cutoff): two octaves past the cutoff a second-order filter is about
    // -24 dB, and an octave inside it within 1 dB.
    let rows = [
        (2530.0, -0.5, -26.0, -22.0),
        (158.0, -0.5, -1.0, 0.1),
        (158.0, 0.5, -26.0, -22.0),
        (2530.0, 0.5, -1.0, 0.1),
    ];
    for (hz, k, lo, hi) in rows {
        let db = level(hz, k);
        println!("{hz} Hz at {k}: {db:.2} dB");
        assert!((lo..=hi).contains(&db), "{hz} Hz at {k}: {db} dB");
    }
}

/// The filter's output with the tone at `hz`, Edge `edge`, the control starting at `from` and
/// `moves` landing later, and the dry tone's own largest step.
fn sweep(hz: f64, edge: f64, from: f64, moves: &[(u64, f64)]) -> (Vec<f32>, f32) {
    let filter = Limits::DEFAULT.first(Kind::Filter);
    let mut more = vec![
        m(0, filter, Control::Edge, edge),
        m(0, filter, Control::Filter, from),
    ];
    more.extend(moves.iter().map(|&(f, v)| m(f, filter, Control::Filter, v)));
    let out = render(hz, 0.5, Some(filter), &more, 36_000);
    let own = largest_jump(&render(hz, 0.5, None, &[], 36_000), 12_000, 23_000);
    (out, own)
}

/// The largest absolute sample of the left channel of interleaved stereo `x`, over frames `from..to`.
fn peak(x: &[f32], from: usize, to: usize) -> f32 {
    x[2 * from..2 * to.min(x.len() / 2)]
        .iter()
        .step_by(2)
        .fold(0.0, |p, v| p.max(v.abs()))
}

/// Moves of the filter control in one message that are crossfades (a key's big step, Home, End,
/// a tap on the scale, a double click or Delete): across the middle end to end, back to the
/// middle, out of it, and far on one side.
const JUMPS: [(f64, f64); 16] = [
    (-1.0, 1.0),
    (1.0, -1.0),
    (-0.9, 0.9),
    (-0.6, 0.6),
    (0.5, -0.5),
    (-0.02, 0.02),
    (-0.6, 0.0),
    (0.6, 0.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (0.0, -1.0),
    (0.0, 1.0),
    (0.0, 0.6),
    (-0.1, -0.9),
    (0.9, 0.1),
    (-0.25, -0.5),
];

/// Moves of a hand's size (an arrow key is 0.05), as (frames after the first, control): they glide,
/// a sweep. The last is a drag through the middle: -0.02, the middle, then 0.02.
fn glides() -> Vec<(f64, Vec<(u64, f64)>)> {
    let mut g: Vec<(f64, Vec<(u64, f64)>)> = [(-0.5, -0.4), (-0.4, -0.5), (0.3, 0.4), (0.0, -0.05)]
        .into_iter()
        .map(|(k0, k1)| (k0, vec![(0, k1)]))
        .collect();
    g.push((-0.02, vec![(0, 0.0), (500, 0.02)]));
    g
}

/// For tones at 101.7 Hz, 443 Hz, 809.3 Hz, 2011.7 Hz and 7919 Hz at 0.5 (they drift against the
/// sample grid, so that a shift of a tone's phase does not read as a step), the filter at `k0` with Edge
/// `edge` and `moves` (frames after the first move, control): the largest step from 8 frames
/// before the first move to 2000 after the last, and the largest level on the way above the
/// larger of the levels before and after, each over the no-click bound of the sound before and
/// after (its own largest step plus 2·peak/240, the most a straight 5 ms crossfade adds), and
/// that rise in decibels.
fn over_bound(k0: f64, moves: &[(u64, f64)], edge: f64) -> (f32, f32, f32) {
    const AT: usize = 24_030;
    let end = AT + moves.last().map_or(0, |m| m.0 as usize) + 2000;
    let moves: Vec<(u64, f64)> = moves.iter().map(|&(f, k)| (AT as u64 + f, k)).collect();
    let mut worst = (0.0f32, 0.0f32, f32::NEG_INFINITY);
    let mut row = String::new();
    for hz in [101.7, 443.0, 809.3, 2011.7, 7919.0] {
        let (out, _) = sweep(hz, edge, k0, &moves);
        let (before, after) = (peak(&out, AT - 6000, AT), peak(&out, end, end + 6000));
        let own = largest_jump(&out, AT - 6000, AT - 8).max(largest_jump(&out, end, end + 6000));
        let bound = own + 2.0 * before.max(after) / 240.0;
        let step = largest_jump(&out, AT - 8, end) / bound;
        let level = (peak(&out, AT, end) - before.max(after)) / bound;
        let db = 20.0 * (peak(&out, AT, end) / before.max(after)).log10();
        worst = (worst.0.max(step), worst.1.max(level), worst.2.max(db));
        row += &format!(" {hz} Hz {step:.3}/{level:.3}");
    }
    let to = moves.last().map_or(k0, |m| m.1);
    println!(
        "{k0:>5} -> {to:>5} in {} moves, Edge {edge}: step/level over the bound:{row}",
        moves.len()
    );
    worst
}

#[test]
fn every_jump_of_the_filter_is_a_crossfade_within_the_no_click_bound() {
    let mut worst = (0.0f32, 0.0f32, f32::NEG_INFINITY);
    for (k0, k1) in JUMPS {
        for edge in [0.0, 0.2, 1.0] {
            let w = over_bound(k0, &[(0, k1)], edge);
            worst = (worst.0.max(w.0), worst.1.max(w.1), worst.2.max(w.2));
        }
    }
    println!(
        "jumps: largest step {:.3} of the bound; largest level over before and after {:.3} of it ({:+.3} dB)",
        worst.0, worst.1, worst.2
    );
    assert!(worst.0 <= 1.0 && worst.1 <= 1.0, "{worst:?}");
}

#[test]
fn a_jump_just_after_the_filter_is_added_waits_for_its_memory() {
    // A 100 Hz tone at 0.5 plays to the output; at frame ADD a filter with full Edge is put
    // between them (starting from what the output heard), and a jump to -0.8 lands `after`
    // frames later, or in the frame it is added. Primed from the silence before the block was
    // there, the filter rang (14.7 times the bound in level, a step of 0.77 of it, on the
    // engine before this rule); the jump now waits until the block has heard FILTER_PAST frames.
    const ADD: usize = 12_000;
    let limits = Limits::DEFAULT;
    let (tone, filter) = (limits.first(Kind::Tone), limits.first(Kind::Filter));
    let mut worst = (0.0f32, 0.0f32);
    for after in [0u64, 30, 300, 2000] {
        let mut e = Engine::new(SR, limits).unwrap();
        let add = ADD as u64;
        for msg in [
            m(0, tone, Control::Present, 1.0),
            m(0, tone, Control::Freq, 100.0),
            m(0, tone, Control::Level, 0.5),
            m(0, 0, Control::InA, tone as f64),
            m(add, filter, Control::Present, 1.0),
            m(add, filter, Control::Start, 1.0),
            m(add, filter, Control::InA, tone as f64),
            m(add, filter, Control::Edge, 1.0),
            m(add, 0, Control::InA, filter as f64),
            m(add + after, filter, Control::Filter, -0.8),
        ] {
            assert!(e.send(msg), "{msg:?}");
        }
        let mut out = Vec::new();
        e.render_into(36_000, &mut out);
        assert_eq!(e.refused(), 0);
        let end = ADD + 4096 + 240 + 2000;
        let (before, later) = (peak(&out, ADD - 6000, ADD), peak(&out, end, end + 6000));
        let own = largest_jump(&out, ADD - 6000, ADD - 8).max(largest_jump(&out, end, end + 6000));
        let bound = own + 2.0 * before.max(later) / 240.0;
        let step = largest_jump(&out, ADD - 8, end) / bound;
        let level = (peak(&out, ADD, end) - before.max(later)) / bound;
        println!(
            "a jump {after} frames after the add: step {step:.3}, level {level:.3} of the bound (before {before:.3}, after {later:.3})"
        );
        worst = (worst.0.max(step), worst.1.max(level));
    }
    assert!(worst.0 <= 1.0 && worst.1 <= 0.5, "{worst:?}");
}

#[test]
fn a_hand_sized_move_of_the_filter_glides_within_the_bound_up_to_some_edge() {
    let mut worst = [(0.0f32, 0.0f32, f32::NEG_INFINITY); 3];
    for (k0, moves) in glides() {
        for (i, edge) in [0.0, 0.2, 1.0].into_iter().enumerate() {
            let w = over_bound(k0, &moves, edge);
            worst[i] = (
                worst[i].0.max(w.0),
                worst[i].1.max(w.1),
                worst[i].2.max(w.2),
            );
        }
    }
    println!(
        "glides, largest step, level over the bound and rise in dB at Edge 0, 0.2 and 1: {worst:.3?}"
    );
    // At full Edge the resonance lifts a tone the moving cutoff passes: the filter's own sound.
    assert!(
        worst[..2].iter().all(|&(s, l, _)| s <= 1.0 && l <= 1.0),
        "{worst:?}"
    );
}

#[test]
fn a_gain_of_three_decibels_is_exactly_three_decibels() {
    let gain = Limits::DEFAULT.first(Kind::Gain);
    let g = 10f64.powf(3.0 / 20.0);
    assert!(Control::Gain.accepts(g));
    let unity = render(997.0, 0.5, Some(gain), &[], 48_000);
    let up = render(
        997.0,
        0.5,
        Some(gain),
        &[m(0, gain, Control::Gain, g)],
        48_000,
    );
    // Sample for sample, once the block has faded in (240 frames): the louder output is the
    // plain one times 10^(3/20), within the rounding of two 32-bit floats.
    let worst = up[480..]
        .iter()
        .zip(&unity[480..])
        .map(|(&a, &b)| (f64::from(a) - g * f64::from(b)).abs())
        .fold(0.0, f64::max);
    let db = 20.0 * (rms(&up[2400..]) / rms(&unity[2400..])).log10();
    println!(
        "+3 dB gain: {db:.9} dB, largest difference from 10^(3/20) times the plain sample {worst:e}"
    );
    assert!(worst <= 1.2e-7, "{worst}");
    assert!((db - 3.0).abs() < 1e-6, "{db}");
}

#[test]
fn the_peak_reading_is_the_largest_absolute_sample() {
    let limits = Limits::DEFAULT;
    let (tone, gain) = (limits.first(Kind::Tone), limits.first(Kind::Gain));
    let mut e = Engine::new(SR, limits).unwrap();
    for msg in [
        m(0, tone, Control::Present, 1.0),
        m(0, tone, Control::Level, 0.8),
        m(0, gain, Control::Present, 1.0),
        m(0, gain, Control::InA, tone as f64),
        m(0, gain, Control::Gain, 2.0),
        m(0, 0, Control::InA, gain as f64),
    ] {
        assert!(e.send(msg));
    }
    let mut out = Vec::new();
    e.render_into(9600, &mut out);
    let mut r = vec![0.0; e.reading_len()];
    e.readings(&mut r);
    // The gain lifts the tone over full scale (1.6), which its reading shows; the output is
    // held at full scale, and its reading is taken before that.
    let peak = |r: &[f64], b: usize| r[1 + READING_STRIDE * b + 4];
    let tone_peak = out.iter().fold(0.0f32, |p, v| p.max(v.abs()));
    println!(
        "peaks: tone {:.6}, gain {:.6}, output samples {tone_peak}",
        peak(&r, tone),
        peak(&r, gain)
    );
    assert!((peak(&r, tone) - 0.8).abs() < 1e-3 && (peak(&r, gain) - 1.6).abs() < 2e-3);
    assert_eq!(tone_peak, 1.0);
    e.readings(&mut r);
    assert_eq!(
        peak(&r, gain),
        0.0,
        "a reading with no frames since the last"
    );
}

#[test]
fn the_level_reading_is_the_rms_of_the_whole_output_also_where_two_bands_overlap() {
    let limits = Limits::DEFAULT;
    let (tone, gain) = (limits.first(Kind::Tone), limits.first(Kind::Gain));
    // At the split's crossovers (250 Hz and 2.5 kHz) each band carries half the sound, so the
    // bands' powers add to about half the whole; between them one band carries nearly all of it.
    for (hz, low_by) in [(250.0, 2.5), (2500.0, 2.5), (1000.0, 0.0)] {
        let mut e = Engine::new(SR, limits).unwrap();
        for msg in [
            m(0, tone, Control::Present, 1.0),
            m(0, tone, Control::Freq, hz),
            m(0, gain, Control::Present, 1.0),
            m(0, gain, Control::InA, tone as f64),
            m(0, 0, Control::InA, gain as f64),
        ] {
            assert!(e.send(msg));
        }
        let mut r = vec![0.0; e.reading_len()];
        let mut out = Vec::new();
        e.render_into(4800, &mut out);
        e.readings(&mut r);
        out.clear();
        e.render_into(4800, &mut out);
        e.readings(&mut r);
        let at = 1 + READING_STRIDE * gain;
        let bands = (r[at] * r[at] + r[at + 1] * r[at + 1] + r[at + 2] * r[at + 2]).sqrt();
        let whole = rms(&out);
        let db = |x: f64| 20.0 * x.log10();
        println!(
            "{hz} Hz: level reading {:.6}, RMS of the output {whole:.6}; the bands' powers add to {:.2} dB under it",
            r[at + 5],
            db(whole / bands)
        );
        assert!((r[at + 5] / whole - 1.0).abs() < 1e-6, "{hz} Hz");
        assert!(
            db(whole / bands) >= low_by,
            "{hz} Hz: the bands' powers fall short of the whole by {low_by} dB or more"
        );
    }
}

#[test]
fn the_left_and_right_readings_are_the_rms_of_each_channel() {
    // A stereo track whose left channel is a 440 Hz tone at 0.6 and whose right one a 1 kHz tone
    // at 0.15, played through a gain: each block's two channel readings are its two channels' RMS,
    // and its whole reading is the RMS of both.
    let limits = Limits::DEFAULT;
    let (deck, gain) = (limits.first(Kind::Deck), limits.first(Kind::Gain));
    let frames = 24_000;
    let tone = |hz: f64, level: f64, i: usize| {
        level * (std::f64::consts::TAU * hz * i as f64 / f64::from(SR)).sin()
    };
    let pcm: Vec<i16> = (0..frames)
        .flat_map(|i| [tone(440.0, 0.6, i), tone(1000.0, 0.15, i)])
        .map(|v| (v * 32767.0).round() as i16)
        .collect();
    let input = web_audio_kit::TrackInput {
        block: deck,
        pcm: &pcm,
        channels: 2,
        sample_rate: f64::from(SR),
    };
    let msgs = [
        m(0, deck, Control::Present, 1.0),
        m(0, deck, Control::Play, 1.0),
        m(0, gain, Control::Present, 1.0),
        m(0, gain, Control::InA, deck as f64),
        m(0, 0, Control::InA, gain as f64),
    ];
    let mut e = Engine::with_script(SR, limits, &[input], &msgs).unwrap();
    let mut r = vec![0.0; e.reading_len()];
    let mut out = Vec::new();
    e.render_into(4800, &mut out); // past both fade-ins
    e.readings(&mut r);
    out.clear();
    e.render_into(9600, &mut out);
    e.readings(&mut r);
    let side = |c: usize| rms(&out.iter().skip(c).step_by(2).copied().collect::<Vec<_>>());
    for block in [deck, gain] {
        let at = 1 + READING_STRIDE * block;
        println!(
            "block {block}: left {:.6} (RMS {:.6}), right {:.6} (RMS {:.6}), whole {:.6} (RMS {:.6})",
            r[at + 6],
            side(0),
            r[at + 7],
            side(1),
            r[at + 5],
            rms(&out)
        );
        for (got, want) in [
            (r[at + 6], side(0)),
            (r[at + 7], side(1)),
            (r[at + 5], rms(&out)),
        ] {
            assert!(
                (got / want - 1.0).abs() < 1e-4,
                "block {block}: {got} against {want}"
            );
        }
    }
}
