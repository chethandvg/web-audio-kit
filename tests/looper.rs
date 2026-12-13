// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:LOOPER-SEAMLESS, LOOPER-BAR, LOOPER-OVERDUB, LOOPER-UNDO, LOOPER-HOLD and
//! LOOPER-ROBUST: the looper against a model of it, frame by frame.
//!
//! The model is written from the rules alone: turn `n` starts on frame
//! ceil((b0 + n·beats)·60·rate / bpm), worked out in whole numbers; a layer recorded
//! from frame `from` plays, in every turn from the one after its take, the sound
//! heard from `from` on; the last glide of each turn crossfades (mixing-core's
//! Ramp, from 1 to 0) from the turn's end into the glide of sound heard just
//! before each layer's start. The sound heard is taken from a second engine in
//! which the same source feeds the output.

mod support;

use mixing_core::Ramp;
use signal_core::SplitMix64;
use support::{around, largest_jump};
use web_audio_kit::{
    Control, Engine, Kind, LOOP_LAYERS, Limits, Message, READING_STRIDE, TrackInput, glide_frames,
    test_material, to_pcm,
};

const LIMITS: Limits = Limits::DEFAULT;

fn at(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

fn looper() -> usize {
    LIMITS.first(Kind::Looper)
}

/// What the looper hears.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    /// A 1 kHz tone at level 0.5.
    Tone,
    /// A deck playing the test material (kick, chord, hat), 40 s of it.
    Material,
}

/// An engine at `sr` with the desk at `bpm`: `source` feeds the looper (room for 8 bars at
/// 60 BPM in each layer, level and Play at 1), which feeds the output; with `heard` false the
/// source feeds the output and the looper is left out. `more` is queued too.
fn engine(sr: u32, bpm: f64, source: Source, heard: bool, more: &[Message]) -> Engine {
    let rate = f64::from(sr);
    let pcm = to_pcm(&test_material(rate, (rate * 40.0) as usize));
    let deck = LIMITS.first(Kind::Deck);
    let tracks = [TrackInput {
        block: deck,
        pcm: &pcm,
        channels: 2,
        sample_rate: rate,
    }];
    let (src, tracks): (usize, &[TrackInput]) = match source {
        Source::Tone => (LIMITS.first(Kind::Tone), &[]),
        Source::Material => (deck, &tracks),
    };
    let mut m = vec![
        at(0, 0, Control::Tempo, bpm),
        at(0, src, Control::Present, 1.0),
    ];
    m.extend(match source {
        Source::Tone => [at(0, src, Control::Freq, 1000.0)],
        Source::Material => [at(0, src, Control::Play, 1.0)],
    });
    let l = looper();
    if heard {
        m.extend([
            at(0, l, Control::Present, 1.0),
            at(0, l, Control::InA, src as f64),
            at(0, l, Control::Level, 1.0),
            at(0, l, Control::Play, 1.0),
            at(0, 0, Control::InA, l as f64),
        ]);
    } else {
        m.push(at(0, 0, Control::InA, src as f64));
    }
    m.extend_from_slice(more);
    let mut e = Engine::with_script(sr, LIMITS, tracks, &m).unwrap();
    let room = (32.0 * rate) as usize + 2;
    assert!((0..LOOP_LAYERS).all(|_| e.reserve_layer(l, room)));
    e
}

/// Renders `frames` frames in blocks whose sizes `sizes` gives: the main output, interleaved
/// stereo, and the looper's place after every block.
fn run(e: &mut Engine, frames: usize, mut sizes: impl FnMut() -> usize) -> (Vec<f32>, Vec<f64>) {
    let mut out = Vec::with_capacity(2 * frames);
    let mut places = Vec::new();
    let mut r = vec![0.0; e.reading_len()];
    while out.len() < 2 * frames {
        let n = sizes().clamp(1, 128).min(frames - out.len() / 2);
        e.render(n);
        for i in 0..n {
            out.extend([e.out[0][i], e.out[1][i]]);
        }
        e.readings(&mut r);
        places.push(r[1 + READING_STRIDE * looper() + 3]);
    }
    (out, places)
}

/// The first frame of each bar `b0 + n·beats` at `bpm` and `sr`, the desk's beat 0 on frame 0:
/// the time rounded up, in whole numbers.
fn turn_starts(sr: u64, bpm: u64, b0: u64, beats: u64, turns: u64) -> Vec<u64> {
    (0..=turns)
        .map(|n| ((b0 + n * beats) * 60 * sr).div_ceil(bpm))
        .collect()
}

/// The looper by its rules (see the file's notes): `input` is what it hears, `w` the first frames
/// of its turns, `layers` each layer's first recorded frame and the first frame it is heard on,
/// in the order of the looper's layers, every gain at rest.
fn model(input: &[f32], w: &[u64], layers: &[(u64, u64)], g: usize, frames: usize) -> Vec<f32> {
    let mut ramp = Ramp::new(1.0, g as u32);
    ramp.set(0.0);
    let fade: Vec<f64> = (0..g).map(|_| ramp.next_value()).collect();
    let x = |f: u64, c: usize| f64::from(input[2 * f as usize + c]);
    let mut out = vec![0.0f32; 2 * frames];
    for pair in w.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        let seam = end - g as u64;
        for f in start..end.min(frames as u64) {
            for c in 0..2 {
                let mut t = 0.0;
                for &(from, _) in layers.iter().filter(|l| l.1 <= start) {
                    t += x(from + (f - start), c);
                }
                let v = if f >= seam {
                    let j = f - seam;
                    let mut p = 0.0;
                    for &(from, _) in layers.iter().filter(|l| l.1 <= end) {
                        p += x(from - g as u64 + j, c);
                    }
                    p + fade[j as usize] * (t - p)
                } else {
                    t
                };
                out[2 * f as usize + c] = v.clamp(-1.0, 1.0) as f32;
            }
        }
    }
    out
}

/// The bound on the steps of the output across a wrap into the turn that starts on frame `start`,
/// over the frames from a glide and 64 frames before it to 64 after: there the output joins the turn's
/// end (what was heard `len` frames after the loop's first frame `w0`) to what was heard just before
/// `w0` and from it on. By the crossfade's law (webaudio:NO-CLICK's notes) no step there is larger than
/// the largest step the sound heard has in those two stretches, plus 2 · its peak there / the glide.
/// The output's own steps away from the wrap (support::bound) leave out the step the sound has on the
/// bar itself, which a loop that starts on a bar brings to every wrap (a kick on the bar).
fn wrap_bound(input: &[f32], w0: usize, len: usize, g: usize) -> f32 {
    let (a, b) = ((w0 - g - 64, w0 + 65), (w0 + len - g - 64, w0 + len + 1));
    let own = largest_jump(input, a.0, a.1).max(largest_jump(input, b.0, b.1));
    let peak = [a, b]
        .iter()
        .flat_map(|&(from, to)| &input[2 * from..2 * to])
        .fold(0.0f32, |m, v| m.max(v.abs()));
    own + 2.0 * peak / g as f32
}

/// Frames where `a` and `b` differ (as values: a sum of zeros may be either zero).
fn mismatches(a: &[f32], b: &[f32], from: usize, to: usize) -> usize {
    (2 * from..2 * to).filter(|&i| a[i] != b[i]).count()
}

/// webaudio:LOOPER-SEAMLESS and LOOPER-BAR.
#[test]
fn the_loop_repeats_exactly_with_no_gap_and_no_click_at_three_tempi() {
    // (rate, tempo, bars, the frame Record lands on (mid-bar), the bar it waits for)
    for (sr, bpm, bars, rec, bar) in [
        (48_000u32, 120u64, 1u64, 30_000u64, 1u64),
        (48_000, 126, 1, 50_000, 1),
        (44_100, 128, 1, 100_000, 2),
    ] {
        let turns = 16;
        let w = turn_starts(sr.into(), bpm, 4 * bar, 4 * bars, turns + 2);
        let frames = w[turns as usize + 1] as usize + 1_000;
        let lengths: Vec<u64> = w.windows(2).map(|p| p[1] - p[0]).collect();
        let g = glide_frames(sr) as usize;
        for source in [Source::Tone, Source::Material] {
            let rec_msg = at(rec, looper(), Control::Record, bars as f64);
            let mut e = engine(sr, bpm as f64, source, true, &[rec_msg]);
            let (out, places) = run(&mut e, frames, || 128);
            let (input, _) = run(
                &mut engine(sr, bpm as f64, source, false, &[]),
                frames,
                || 128,
            );
            let want = model(&input, &w, &[(w[0], w[1])], g, frames);
            let differ = mismatches(&out, &want, 0, frames);
            // The turns the engine reported, in order.
            let mut seen: Vec<u64> = places
                .iter()
                .filter(|&&p| p >= 0.0)
                .map(|&p| p as u64)
                .collect();
            seen.dedup();
            let (mut worst, mut share, mut share_out) = (0.0f32, 0.0f32, 0.0f32);
            for (n, &start) in w.iter().enumerate().take(turns as usize + 1).skip(1) {
                let s = start as usize;
                let jump = largest_jump(&out, s - g - 64, s + 65);
                let limit = wrap_bound(&input, w[0] as usize, (w[n] - w[n - 1]) as usize, g);
                worst = worst.max(jump);
                share = share.max(jump / limit);
                share_out = share_out.max(jump / around(&out, s - g, g).2);
                // The turn's first frame is the first frame recorded.
                let (f, r) = (2 * start as usize, 2 * w[0] as usize);
                assert_eq!((out[f], out[f + 1]), (input[r], input[r + 1]));
            }
            let name = if source == Source::Tone {
                "1 kHz tone"
            } else {
                "test material"
            };
            println!(
                "{bpm} BPM at {sr} Hz, {bars} bar, {name}: turns {:?} frames long, first on frame {} (Record at {rec}); \
                 {differ} samples differ from the model; largest step at a wrap {worst:.5}, {share:.3} of the bound from \
                 the stretches it joins ({share_out:.3} of the output's own steps away from it)",
                &lengths[..4],
                w[0]
            );
            assert_eq!(seen, w[..seen.len()], "the turns' first frames");
            assert!(seen.len() > turns as usize);
            assert_eq!(differ, 0, "no gap: the output is the model at every frame");
            assert!(share <= 1.0, "a click at a wrap");
            if source == Source::Tone {
                assert!(share_out <= 1.0, "a click at a wrap of a steady tone");
            }
            assert_eq!(e.refused(), 0);
            // Silent until the crossfade before the loop's first turn.
            assert!(out[..2 * (w[1] as usize - g)].iter().all(|&v| v == 0.0));
        }
        match (sr, bpm) {
            (48_000, 120) => assert!(lengths.iter().all(|&l| l == 96_000)),
            (48_000, 126) => {
                assert!(lengths.iter().all(|&l| l == 91_428 || l == 91_429));
                assert_eq!(w[7] - w[0], 640_000);
            }
            _ => {
                assert!(lengths.iter().all(|&l| l == 82_687 || l == 82_688));
                assert_eq!(w[2] - w[0], 165_375);
            }
        }
    }
    // 8 bars at 120 BPM: a turn of 768 000 frames.
    let mut e = engine(
        48_000,
        120.0,
        Source::Tone,
        true,
        &[at(0, looper(), Control::Record, 8.0)],
    );
    let (_, places) = run(&mut e, 1_540_000, || 128);
    let mut seen: Vec<f64> = places.into_iter().filter(|&p| p >= 0.0).collect();
    seen.dedup();
    assert_eq!(seen, [0.0, 768_000.0, 1_536_000.0]);
}

/// webaudio:LOOPER-OVERDUB: layers sum exactly, and come in through the crossfade.
#[test]
fn overdubs_sum_exactly() {
    let (sr, bpm) = (48_000u32, 126u64);
    let w = turn_starts(sr.into(), bpm, 4, 4, 10);
    let g = glide_frames(sr) as usize;
    // Record at 10 000 (turn 0 from bar 1); overdubs sent inside turns 1, 3 and 5 take turns 2, 4 and 6.
    let msgs = [
        at(10_000, looper(), Control::Record, 1.0),
        at(w[1] + 5_000, looper(), Control::Overdub, 1.0),
        at(w[3] + 5_000, looper(), Control::Overdub, 1.0),
        at(w[5] + 5_000, looper(), Control::Overdub, 1.0),
    ];
    let layers: Vec<(u64, u64)> = [0, 2, 4, 6].map(|n| (w[n], w[n + 1])).into();
    let frames = w[10] as usize;
    let mut e = engine(sr, bpm as f64, Source::Material, true, &msgs);
    let (out, places) = run(&mut e, frames, || 128);
    // The reading's place: the first frame of the turn, and while an overdub waits, of its take.
    let place = |f: u64| places[(f / 128) as usize];
    assert_eq!(place(w[1] + 4_000), w[1] as f64);
    assert_eq!(place(w[1] + 6_000), w[2] as f64);
    assert_eq!(place(w[2] + 1_000), w[2] as f64);
    let (input, _) = run(
        &mut engine(sr, bpm as f64, Source::Material, false, &[]),
        frames,
        || 128,
    );
    let want = model(&input, &w, &layers, g, frames);
    // Each layer is what was heard from its first frame on, as 32-bit floats.
    for (k, &(from, _)) in layers.iter().enumerate() {
        let body = e.loop_layer(looper(), k).unwrap();
        let heard = &input[2 * from as usize..2 * from as usize + body.len()];
        assert_eq!(body, heard, "layer {k}");
    }
    let differ = mismatches(&out, &want, 0, frames);
    // With all four heard (turn 7 on), outside the crossfade the output is the sum of the four, in f64.
    let mut exact = 0;
    for f in w[7] as usize..w[8] as usize - g {
        for c in 0..2 {
            let i = f - w[7] as usize;
            let sum = (0..4).fold(0.0, |s, k| {
                s + f64::from(e.loop_layer(looper(), k).unwrap()[2 * i + c])
            });
            exact +=
                usize::from((sum.clamp(-1.0, 1.0) as f32).to_bits() == out[2 * f + c].to_bits());
        }
    }
    println!(
        "four layers at {bpm} BPM: {differ} samples differ from the model; {exact} of {} samples of turn 7 \
         outside the crossfade equal the sum of the four bit for bit",
        2 * (w[8] - w[7]) as usize - 2 * g
    );
    assert_eq!(differ, 0);
    assert_eq!(exact, 2 * (w[8] - w[7]) as usize - 2 * g);
    assert_eq!(e.refused(), 0);
}

/// webaudio:LOOPER-UNDO: undo gives the earlier layers back bit for bit; clear reaches silence.
#[test]
fn undo_gives_back_the_earlier_layers_bit_for_bit() {
    let (sr, bpm) = (48_000u32, 120u64);
    let turn = 96_000u64; // one bar
    let w = |n: u64| turn * (n + 1);
    let l = looper();
    let g = glide_frames(sr) as u64;
    let mut msgs = vec![
        at(1_000, l, Control::Record, 1.0),
        at(w(1) + 8_000, l, Control::Overdub, 1.0),
        at(w(3) + 8_000, l, Control::Overdub, 1.0),
        at(w(5) + 8_000, l, Control::Overdub, 1.0),
    ];
    // One undo inside each of turns 8, 10, 12 and 14.
    msgs.extend([8, 10, 12, 14].map(|n| at(w(n) + 20_000, l, Control::Undo, 1.0)));
    let mut e = engine(sr, bpm as f64, Source::Material, true, &msgs);
    // Render turn by turn; keep each turn's output and the layers held after it.
    let mut turns: Vec<Vec<f32>> = Vec::new();
    let mut held: Vec<Vec<Vec<f32>>> = Vec::new();
    let (lead, _) = run(&mut e, w(0) as usize, || 128);
    assert!(lead.iter().all(|&v| v == 0.0));
    for _ in 0..17 {
        let (out, _) = run(&mut e, turn as usize, || 128);
        turns.push(out);
        held.push(
            (0..LOOP_LAYERS)
                .filter_map(|k| e.loop_layer(l, k).map(<[f32]>::to_vec))
                .collect(),
        );
    }
    // Turns 1, 3, 5 and 7 are clean turns of 1, 2, 3 and 4 layers; after each undo plus a
    // glide, turns 9, 11 and 13 sound as 5, 3 and 1, bit for bit; turn 15 is silent.
    let same = |a: &[f32], b: &[f32]| {
        a.iter()
            .zip(b)
            .filter(|(x, y)| x.to_bits() != y.to_bits())
            .count()
    };
    let pairs = [(9, 5), (11, 3), (13, 1)];
    for (now, before) in pairs {
        let differ = same(&turns[now], &turns[before]);
        println!("turn {now} against turn {before} (the same layers): {differ} samples differ");
        assert_eq!(differ, 0);
    }
    assert!(turns[15].iter().all(|&v| v == 0.0) && turns[16].iter().all(|&v| v == 0.0));
    // The layers counted after each turn, and the earlier ones untouched by each undo.
    let counts: Vec<usize> = held.iter().map(Vec::len).collect();
    println!("layers held after each turn: {counts:?}");
    // (an overdub holds its layer from the message on, while it waits for its turn)
    assert_eq!(counts, [1, 2, 2, 3, 3, 4, 4, 4, 3, 3, 2, 2, 1, 1, 0, 0, 0]);
    for (n, layers) in held.iter().enumerate().skip(8) {
        for (k, layer) in layers.iter().enumerate() {
            assert_eq!(layer, &held[7][k], "layer {k} changed by turn {n}");
        }
    }
    assert_eq!(e.refused(), 0);
    // Until the undo, turn 8 sounds as turn 7; after it, it does not.
    let undo = 20_000;
    assert_eq!(same(&turns[8][..2 * undo], &turns[7][..2 * undo]), 0);
    assert_ne!(
        same(
            &turns[8][2 * (undo + g as usize)..],
            &turns[7][2 * (undo + g as usize)..]
        ),
        0
    );

    // Clear: every layer glides out; after one glide the output is exactly 0, and Record takes a new length.
    let msgs = [
        at(1_000, l, Control::Record, 1.0),
        at(w(1) + 8_000, l, Control::Overdub, 1.0),
        at(w(4) + 30_000, l, Control::Clear, 1.0),
        at(w(4) + 30_000 + g, l, Control::Record, 2.0),
    ];
    let mut e = engine(sr, bpm as f64, Source::Material, true, &msgs);
    let (out, places) = run(&mut e, w(8) as usize, || 128);
    let cleared = (w(4) + 30_000 + g) as usize;
    let next_bar = w(5) as usize; // Record waits for the next bar, then records 2 bars
    assert!(
        out[2 * cleared..2 * (next_bar + 2 * turn as usize - g as usize)]
            .iter()
            .all(|&v| v == 0.0)
    );
    assert!(
        out[2 * (cleared - g as usize)..2 * cleared]
            .iter()
            .any(|&v| v != 0.0)
    );
    assert!(
        places.contains(&(next_bar as f64))
            && places.contains(&((next_bar + 2 * turn as usize) as f64))
    );
    assert_eq!(e.refused(), 0);
}

/// webaudio:LOOPER-HOLD: the loop keeps its tempo when the desk's changes.
#[test]
fn a_tempo_change_leaves_the_loop_as_it_was() {
    let (sr, l) = (48_000u32, looper());
    let rec = at(5_000, l, Control::Record, 1.0);
    let bar: f64 = 4.0 * 60.0 * 48_000.0 / 124.0; // 92 903.2 frames
    let frames = (11.0 * bar) as usize;
    let change = at((2.5 * bar) as u64, 0, Control::Tempo, 130.0);
    let mut held = engine(sr, 124.0, Source::Material, true, &[rec]);
    let mut moved = engine(sr, 124.0, Source::Material, true, &[rec, change]);
    let (a, _) = run(&mut held, frames, || 128);
    let (b, _) = run(&mut moved, frames, || 128);
    let differ = mismatches(&a, &b, 0, frames);
    let (x, y) = (held.beat(), moved.beat());
    println!(
        "a tempo change from 124 to 130 BPM in the loop's first heard turn: {differ} samples of 11 bars (the take and 9 turns) differ; \
         the desk is at beat {x:.4} at 124 and {y:.4} with the change"
    );
    assert_eq!(differ, 0);
    let want = frames as f64 * 124.0 / 2_880_000.0
        + (frames as f64 - (2.5 * bar).floor()) * 6.0 / 2_880_000.0;
    assert!((y - want).abs() < 1e-6, "{y} {want}");
    assert!(a.iter().any(|&v| v != 0.0));
}

/// Off it is silent and cancels the take; on again, the loop plays on in its place.
#[test]
fn switched_off_it_is_silent_and_keeps_its_loop() {
    let (sr, bpm, l) = (48_000u32, 120u64, looper());
    let turn = 96_000u64;
    let w: Vec<u64> = (0..8).map(|n| turn * (n + 1)).collect();
    let g = glide_frames(sr) as usize;
    let msgs = [
        at(1_000, l, Control::Record, 1.0),
        at(w[1] + 1_000, l, Control::Overdub, 1.0),
        at(w[1] + 30_000, l, Control::On, 0.0), // while the overdub waits: it is cancelled
        at(w[3] + 10_000, l, Control::On, 1.0),
    ];
    let frames = w[5] as usize;
    let mut e = engine(sr, bpm as f64, Source::Material, true, &msgs);
    let (out, _) = run(&mut e, frames, || 128);
    let (input, _) = run(
        &mut engine(sr, bpm as f64, Source::Material, false, &[]),
        frames,
        || 128,
    );
    // The model of one layer; while off the output is 0, and from a glide after it is on again it is the model.
    let want = model(&input, &w[..7], &[(w[0], w[1])], g, frames);
    let off = (w[1] + 30_000) as usize + g;
    let on = (w[3] + 10_000) as usize;
    assert!(out[2 * off..2 * on].iter().all(|&v| v == 0.0));
    assert_eq!(mismatches(&out, &want, on + g, frames), 0);
    assert_eq!(mismatches(&out, &want, 0, off - g), 0);
    assert_eq!(e.loop_layer(l, 1), None, "the overdub was cancelled");
    assert_eq!(e.refused(), 0);
}

/// Each refusal rule refuses, and the engine counts it.
#[test]
fn refusals_are_refused_and_counted() {
    let l = looper();
    let tries: [(&str, Vec<Message>, u64); 9] = [
        (
            "a length other than 1, 2, 4 or 8 bars",
            vec![at(100, l, Control::Record, 3.0)],
            1,
        ),
        (
            "Record while off",
            vec![
                at(100, l, Control::On, 0.0),
                at(500, l, Control::Record, 1.0),
            ],
            1,
        ),
        (
            "8 bars at 20 BPM: more than the room (32 s)",
            vec![
                at(0, 0, Control::Tempo, 20.0),
                at(100, l, Control::Record, 8.0),
            ],
            1,
        ),
        (
            "Record over a loop",
            vec![
                at(100, l, Control::Record, 1.0),
                at(200, l, Control::Record, 1.0),
            ],
            1,
        ),
        (
            "Overdub with no loop",
            vec![at(100, l, Control::Overdub, 1.0)],
            1,
        ),
        (
            "Overdub in the glide after the first take is cancelled (undo while it waits)",
            vec![
                at(1_000, l, Control::Record, 1.0),
                at(50_000, l, Control::Undo, 1.0),
                at(50_100, l, Control::Overdub, 1.0),
            ],
            1,
        ),
        (
            "Overdub while the first take waits",
            vec![
                at(100, l, Control::Record, 1.0),
                at(200, l, Control::Overdub, 1.0),
            ],
            1,
        ),
        ("Undo with nothing", vec![at(100, l, Control::Undo, 1.0)], 1),
        (
            "a fifth layer",
            vec![
                // the takes: turns 0, 2, 4 and 6 (96 000 frames each, from frame 0); the fifth is refused
                at(0, l, Control::Record, 1.0),
                at(100_000, l, Control::Overdub, 1.0),
                at(300_000, l, Control::Overdub, 1.0),
                at(490_000, l, Control::Overdub, 1.0),
                at(500_000, l, Control::Overdub, 1.0),
            ],
            1,
        ),
    ];
    for (what, msgs, refused) in tries {
        let mut e = engine(48_000, 120.0, Source::Tone, true, &msgs);
        run(&mut e, 600_000, || 128);
        println!("{what}: {} refused", e.refused());
        assert_eq!(e.refused(), refused, "{what}");
    }
    // Without room every Record is refused; room past the limits, or in another kind of block, is refused.
    let mut e = Engine::new(48_000, LIMITS).unwrap();
    for m in [
        at(0, l, Control::Present, 1.0),
        at(10, l, Control::Record, 1.0),
    ] {
        assert!(e.send(m));
    }
    e.render(128);
    assert_eq!(e.refused(), 1);
    assert!(!e.reserve_layer(l, LIMITS.loop_samples / 2 + 1) && !e.reserve_layer(1, 1_000));
    assert_eq!(e.loop_room(l), 0);
    assert!((0..LOOP_LAYERS).all(|_| e.reserve_layer(l, 100_000)));
    assert_eq!(e.loop_room(l), 100_000);
}

/// webaudio:LOOPER-ROBUST: random messages to a looper never break it, and the sound is the
/// same in any block size, bit for bit.
#[test]
fn random_messages_keep_the_looper_whole_in_any_block_size() {
    let l = looper();
    let mut rng = SplitMix64::new(77);
    let frames = 400_000;
    let (mut refused, mut sent, mut differ) = (0, 0, 0);
    let controls = [
        Control::Record,
        Control::Overdub,
        Control::Undo,
        Control::Clear,
        Control::On,
        Control::Play,
        Control::Level,
    ];
    for runs in 0..8 {
        let mut msgs = Vec::new();
        for _ in 0..40 {
            let c = controls[(rng.next_u64() % controls.len() as u64) as usize];
            let v = match c {
                Control::Record => [1.0, 2.0, 4.0, 8.0, 3.0][(rng.next_u64() % 5) as usize],
                Control::Level => rng.uniform(0.0, 1.0),
                Control::On | Control::Play => (rng.next_u64() % 4).min(1) as f64,
                _ => 1.0,
            };
            msgs.push(at(rng.next_u64() % frames as u64, l, c, v));
        }
        // The desk's tempo and place move too.
        msgs.push(at(
            rng.next_u64() % frames as u64,
            0,
            Control::Tempo,
            rng.uniform(60.0, 180.0),
        ));
        msgs.push(at(
            rng.next_u64() % frames as u64,
            0,
            Control::Beat,
            rng.uniform(0.0, 64.0),
        ));
        sent += msgs.len();
        let mut a = engine(48_000, 128.0, Source::Material, true, &msgs);
        let mut b = engine(48_000, 128.0, Source::Material, true, &msgs);
        let (x, _) = run(&mut a, frames, || 128);
        let (y, _) = run(&mut b, frames, || (rng.next_u64() % 128 + 1) as usize);
        assert!(
            x.iter().all(|v| v.is_finite() && v.abs() <= 1.0),
            "run {runs}"
        );
        differ += x
            .iter()
            .zip(&y)
            .filter(|(p, q)| p.to_bits() != q.to_bits())
            .count();
        assert_eq!(a.refused(), b.refused());
        refused += a.refused();
    }
    println!(
        "{sent} messages to a looper, {refused} refused; random block sizes: {differ} samples differ"
    );
    assert_eq!(differ, 0);
    assert!(refused > 0 && (refused as usize) < sent);
}

/// Renders `e` up to frame `to` and gives the looper's reading there: its place and its state.
fn reading_at(e: &mut Engine, to: u64) -> (f64, f64) {
    while e.frame() < to {
        e.render((to - e.frame()).min(128) as usize);
    }
    let mut r = vec![0.0; e.reading_len()];
    e.readings(&mut r);
    let at = 1 + READING_STRIDE * looper();
    (r[at + 3], r[at + 8])
}

/// The reading's ninth number follows the looper's layers: how many it keeps, negative while the
/// newest is a take (waiting for its bar or turn, or recording); a layer gliding out is not counted.
#[test]
fn the_reading_counts_the_layers_and_marks_the_take() {
    let l = looper();
    let bar = 96_000u64; // 120 BPM at 48 kHz: Record at frame 1 000 waits for frame 96 000
    let mid = |n: u64| bar * n + bar / 2;
    let msgs = [
        at(1_000, l, Control::Record, 1.0),
        at(mid(2), l, Control::Overdub, 1.0), // records bar 3, heard from bar 4
        at(mid(4), l, Control::Undo, 1.0),
        at(mid(5), l, Control::Clear, 1.0),
    ];
    let mut e = engine(48_000, 120.0, Source::Tone, true, &msgs);
    let g = glide_frames(48_000) as u64;
    let seen: Vec<(u64, (f64, f64))> = [
        500,
        mid(0),
        mid(1),
        mid(2) - 1_000,
        mid(2) + 1_000,
        mid(3),
        mid(4) - 1_000,
        mid(4) + g / 2,
        mid(4) + 2 * g,
        mid(5) + g / 2,
        mid(5) + 2 * g,
    ]
    .into_iter()
    .map(|f| (f, reading_at(&mut e, f)))
    .collect();
    println!("(frame, (place, state)): {seen:?}");
    let want = [
        (-1.0, 0.0),              // no loop
        (bar as f64, -1.0),       // the take waits for its bar
        (bar as f64, -1.0),       // and records it
        (2.0 * bar as f64, 1.0),  // heard
        (3.0 * bar as f64, -2.0), // an overdub waits for its turn
        (3.0 * bar as f64, -2.0), // and records it
        (4.0 * bar as f64, 2.0),  // two heard
        (4.0 * bar as f64, 1.0),  // undo: the newest glides out and is not counted
        (4.0 * bar as f64, 1.0),  // gone
        (5.0 * bar as f64, 0.0),  // clear: the loop glides out
        (-1.0, 0.0),              // and ends
    ];
    assert_eq!(seen.iter().map(|s| s.1).collect::<Vec<_>>(), want);
    assert_eq!(e.refused(), 0);
}

/// webaudio:LOOPER-BAR: a take that waits for its bar follows the desk's clock. A tempo change or a
/// jump of the desk's place before the bar moves the take to the desk's next bar on the clock as it
/// is then, and the loop takes the tempo it is recorded at; one that no longer fits is cancelled.
#[test]
fn a_take_that_waits_follows_the_desks_clock() {
    let (sr, l) = (48_000u32, looper());
    let rate = f64::from(sr);
    // The desk at 123.456 BPM with beat 0.37 on frame 777; Record lands on frame 50 000 (bar 1 is
    // beat 4); the clock then moves on frame 60 000, before that bar.
    let per = 60.0 * rate / 123.456;
    let beat_then = 0.37 + (60_000.0 - 777.0) / per;
    let first = |m: Message| {
        let mut e = engine(
            sr,
            123.456,
            Source::Tone,
            true,
            &[
                at(777, 0, Control::Beat, 0.37),
                at(50_000, l, Control::Record, 1.0),
                m,
            ],
        );
        let (_, places) = run(&mut e, 600_000, || 97);
        let mut starts: Vec<f64> = places.into_iter().filter(|&p| p >= 0.0).collect();
        starts.dedup();
        (starts, e.refused())
    };
    // (the clock's frame rule: the first whole frame at or after the beat's time)
    let frame_of = |mark: f64, at: f64, per: f64, x: f64| (mark + (x - at) * per - 1e-6).ceil();
    let old = frame_of(777.0, 0.37, per, 4.0);
    // A tempo change to 130: the take moves to the desk's bar at 130, and so does every turn.
    let per130 = 60.0 * rate / 130.0;
    let (tempo, refused) = first(at(60_000, 0, Control::Tempo, 130.0));
    let bars130: Vec<f64> = (1..4)
        .map(|n| frame_of(60_000.0, beat_then, per130, 4.0 * n as f64))
        .collect();
    println!(
        "tempo 123.456 -> 130 before the bar: places {tempo:?}; the old clock's bar {old}, the desk's {bars130:?}"
    );
    assert_eq!(
        tempo[0], old,
        "before the change the take waits for the old clock's bar"
    );
    assert_eq!(
        tempo[1..4],
        bars130[..],
        "then for the desk's bar at 130, and its turns are bars at 130"
    );
    assert_eq!(refused, 0);
    // The same tempo change on the take's own first frame (the bar it waited for): the take starts
    // there, and its turns are the desk's bars at 130 from there.
    let beat_old = 0.37 + (old - 777.0) / per;
    let (on_start, _) = first(at(old as u64, 0, Control::Tempo, 130.0));
    let from_start: Vec<f64> = (1..3)
        .map(|n| frame_of(old, beat_old, per130, 4.0 + 4.0 * n as f64))
        .collect();
    println!(
        "tempo 130 on the take's first frame: places {on_start:?}; the desk's bars {from_start:?}"
    );
    assert_eq!(on_start[0], old);
    assert_eq!(
        on_start[1..3],
        from_start[..],
        "its turns are the desk's bars at 130"
    );
    // A jump of the desk's place on the take's own first frame, to beat 3.9: the take waits for beat 4.
    let (on_jump, _) = first(at(old as u64, 0, Control::Beat, 3.9));
    assert_eq!(
        (on_jump[0], on_jump[1]),
        (old, frame_of(old, 3.9, per, 4.0)),
        "until the jump the take waits for the old bar, then it moves to the desk's"
    );
    // A jump of the desk's place to beat 7.5: the take waits for beat 8, half a beat on.
    let (jump, _) = first(at(60_000, 0, Control::Beat, 7.5));
    let jumped = frame_of(60_000.0, 7.5, per, 8.0);
    println!("the place jumped to beat 7.5: places {jump:?}; the desk's next bar {jumped}");
    assert_eq!((jump[0], jump[1]), (old, jumped));
    assert_eq!(jump[2], frame_of(60_000.0, 7.5, per, 12.0));
    // A take of 8 bars at 120 BPM (16 s) that waits while the desk goes to 59 BPM, where 8 bars
    // (32.5 s) no longer fit the room of 32 s: it is cancelled, and nothing is recorded or heard.
    let mut e = engine(
        sr,
        120.0,
        Source::Tone,
        true,
        &[
            at(1_000, l, Control::Record, 8.0),
            at(20_000, 0, Control::Tempo, 59.0),
        ],
    );
    let (out, places) = run(&mut e, 400_000, || 128);
    // (a place after every block of 128 frames: block 100 ends on frame 12 928, block 200 on 25 728)
    assert_eq!(places[100], 96_000.0, "the take waits for its bar");
    assert!(
        places[200..].iter().all(|&p| p == -1.0),
        "the take is cancelled"
    );
    assert!(out.iter().all(|&v| v == 0.0) && e.loop_layer(l, 0).is_none());
    assert_eq!(e.refused(), 0);
}
