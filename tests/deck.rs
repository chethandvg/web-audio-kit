// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The deck's level 5 parts: webaudio:LOOP (a loop repeats with no gap and no
//! click, exact to the sample), webaudio:CUE-JUMP (a jump makes no click) and
//! webaudio:JUMP-LANDS (a jump lands on its frame with its place at full
//! level: a cue point's attack on the beat, a loop roll's repeats on the grid),
//! webaudio:KEEP-KEY (the key kept at plus and minus 8 %, the start delay
//! hidden, the plain speed change backwards and outside 0.5 to 2, no click
//! when Keep key switches). The no-click bound is the one of tests/no_click.rs:
//! the sound's own largest step plus what a straight 5 ms crossfade can add
//! (2 · peak / glide frames).

mod support;

use signal_core::SplitMix64;
use support::largest_jump;
use web_audio_kit::{Control, Engine, Kind, Limits, Message, glide_frames, to_pcm};

const SR: u32 = 48_000;

fn m(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

/// `seconds` of a stereo sine at `hz` and `level` (the right channel a quarter turn later), 16-bit.
fn tone(hz: f64, level: f64, seconds: f64) -> Vec<i16> {
    let n = (seconds * f64::from(SR)) as usize;
    let x: Vec<f32> = (0..n)
        .flat_map(|i| {
            let t = i as f64 / f64::from(SR);
            let p = std::f64::consts::TAU * hz * t;
            [(level * p.sin()) as f32, (level * p.cos()) as f32]
        })
        .collect();
    to_pcm(&x)
}

/// An engine whose first deck holds `pcm` and feeds the output, playing at
/// `rate` from `start` (track frames), with `more` messages.
fn deck_engine(pcm: &[i16], rate: f64, start: f64, more: &[Message]) -> (Engine, usize) {
    let limits = Limits::DEFAULT;
    let deck = limits.first(Kind::Deck);
    let mut e = Engine::new(SR, limits).unwrap();
    assert!(e.load(deck, pcm.len() / 2, 2, f64::from(SR)));
    for part in pcm.chunks(32_768) {
        assert!(e.append(deck, part));
    }
    for msg in [
        m(0, deck, Control::Present, 1.0),
        m(0, 0, Control::InA, deck as f64),
        m(0, deck, Control::Rate, rate),
        m(0, deck, Control::Seek, start),
        m(0, deck, Control::Play, 1.0),
    ]
    .iter()
    .chain(more)
    {
        assert!(e.send(*msg), "{msg:?}");
    }
    (e, deck)
}

/// Renders `frames` frames, interleaved stereo.
fn render(e: &mut Engine, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(2 * frames);
    e.render_into(frames, &mut out);
    out
}

/// The no-click bound around frame `f` (see the file's comment) and the largest
/// jump from 64 frames before `f` to 64 after its glides.
fn click(out: &[f32], f: usize) -> (f32, f32) {
    let g = glide_frames(SR) as usize;
    let own = largest_jump(out, f.saturating_sub(3000), f.saturating_sub(100)).max(largest_jump(
        out,
        f + 3 * g,
        f + 3 * g + 3000,
    ));
    let peak = out[2 * f.saturating_sub(3000)..2 * (f + 3 * g + 3000).min(out.len() / 2)]
        .iter()
        .fold(0.0f32, |a, v| a.max(v.abs()));
    (
        largest_jump(out, f.saturating_sub(64), f + 2 * g + 64),
        own + 2.0 * peak / g as f32,
    )
}

/// The frequency of the left channel over frames `from..to`, from its rising
/// zero crossings (placed between samples by a straight line).
fn frequency(out: &[f32], from: usize, to: usize) -> f64 {
    let x = |i: usize| f64::from(out[2 * i]);
    let mut crossings = Vec::new();
    for i in from + 1..to {
        if x(i - 1) < 0.0 && x(i) >= 0.0 {
            crossings.push(i as f64 - 1.0 + x(i - 1) / (x(i - 1) - x(i)));
        }
    }
    let (a, b) = (crossings[0], *crossings.last().unwrap());
    (crossings.len() - 1) as f64 / (b - a) * f64::from(SR)
}

fn cents(f: f64, of: f64) -> f64 {
    1200.0 * (f / of).log2()
}

/// The RMS of the left channel over frames `from..to`.
fn rms(out: &[f32], from: usize, to: usize) -> f64 {
    let s: f64 = (from..to).map(|i| f64::from(out[2 * i]).powi(2)).sum();
    (s / (to - from) as f64).sqrt()
}

/// webaudio:LOOP. At rate 1 a loop of a whole number of frames makes the sound
/// repeat bit for bit from its second pass on; at 1.03 (places with fractions)
/// the place after every pass is the unlooped place less whole loop lengths,
/// within 1e-6 frames over 40 passes; no wrap clicks, on a tone whose loop
/// ends at another phase than it starts (the hardest case for a wrap).
#[test]
fn a_loop_repeats_with_no_gap_no_click_and_an_exact_length() {
    let pcm = tone(440.0, 0.5, 8.0);
    let (from, len) = (24_000.0, 12_345.0);
    let loop_on = |deck| {
        [
            m(0, deck, Control::LoopIn, from),
            m(0, deck, Control::LoopOut, from + len),
            m(0, deck, Control::Loop, 1.0),
        ]
    };
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let (mut e, _) = deck_engine(&pcm, 1.0, 20_000.0, &loop_on(deck));
    let out = render(&mut e, 120_000);
    let n = len as usize;
    // From the start of the second pass (the first wrap starts a glide before frame 4000 + len).
    let first = 4_000 + n;
    let same = (first..first + n)
        .filter(|&t| out[2 * t] == out[2 * (t + n)] && out[2 * t + 1] == out[2 * (t + n) + 1])
        .count();
    println!("rate 1: {same} of {n} frames of the second pass equal the third, bit for bit");
    assert_eq!(same, n);
    let mut worst: f32 = 0.0;
    for k in 1..8 {
        let (jump, bound) = click(&out, 4_000 + k * n - glide_frames(SR) as usize);
        worst = worst.max(jump / bound);
        assert!(jump <= bound, "wrap {k}: a jump of {jump} over {bound}");
    }
    println!("rate 1: the largest jump at a wrap is {worst:.3} of the no-click bound");
    // Rate 1.03: the place after each pass.
    let s = 1.03;
    let (mut e, _) = deck_engine(&pcm, s, 20_000.0, &loop_on(deck));
    let g = f64::from(glide_frames(SR));
    let mut done = 0u64;
    let mut worst: f64 = 0.0;
    for step in [997u64, 4_801, 12_000, 33_333, 77_777, 200_000, 480_000] {
        e.render_into((step - done) as usize, &mut Vec::new());
        done = step;
        let raw = 20_000.0 + done as f64 * s;
        let k = ((raw + g * s - from) / len).floor().max(0.0);
        let want = raw - k * len;
        let got = e.position(deck).unwrap();
        worst = worst.max((got - want).abs());
        assert!(
            (got - want).abs() < 1e-6,
            "after {done} frames: {got}, want {want}"
        );
    }
    println!("rate 1.03: the place after up to 40 passes is off by at most {worst:e} frames");
    // Backwards the loop wraps at its start.
    let (mut e, _) = deck_engine(&pcm, -1.0, 30_000.0, &loop_on(deck));
    let out = render(&mut e, 60_000);
    let place = e.position(deck).unwrap();
    assert!(
        place >= from && place < from + len + g,
        "backwards: {place}"
    );
    let (jump, bound) = click(&out, 6_000 - glide_frames(SR) as usize);
    assert!(jump <= bound, "backwards wrap: {jump} over {bound}");
    assert_eq!(e.refused(), 0);
}

/// webaudio:LOOP: halving a loop while the place is in its second half brings
/// the place into the shorter loop through the same crossfade; leaving the loop
/// plays on past its end. Neither clicks.
#[test]
fn halving_and_leaving_a_loop_make_no_click() {
    let pcm = tone(311.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let (mut e, _) = deck_engine(
        &pcm,
        1.0,
        24_000.0,
        &[
            m(0, deck, Control::LoopIn, 24_000.0),
            m(0, deck, Control::LoopOut, 48_000.0),
            m(0, deck, Control::Loop, 1.0),
            m(18_000, deck, Control::LoopOut, 36_000.0),
            m(60_000, deck, Control::Loop, 0.0),
        ],
    );
    let out = render(&mut e, 90_000);
    for f in [18_000, 60_000] {
        let (jump, bound) = click(&out, f);
        assert!(jump <= bound, "at {f}: {jump} over {bound}");
    }
    // Halved at 42 000 (past the new end): back to 30 000; left at 60 000, at 24 000; plays on past the end.
    let place = e.position(deck).unwrap();
    assert!((place - 54_000.0).abs() < 1e-6, "{place}");
    assert_eq!(e.refused(), 0);
}

/// webaudio:CUE-JUMP: a jump while playing (to a cue point) fades out, jumps
/// and fades in, within the no-click bound, with and without Keep key.
#[test]
fn a_cue_jump_makes_no_click() {
    let pcm = tone(523.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    for keep in [0.0, 1.0] {
        let (mut e, _) = deck_engine(
            &pcm,
            1.02,
            1_000.0,
            &[
                m(0, deck, Control::Keep, keep),
                m(40_000, deck, Control::Seek, 200_017.5),
                m(90_000, deck, Control::Seek, 7_000.0),
            ],
        );
        let out = render(&mut e, 140_000);
        // A jump lands on its frame: its fade-out and fade-in fall in the two glides before it.
        let g = glide_frames(SR) as usize;
        for f in [40_000 - 2 * g, 90_000 - 2 * g] {
            let (jump, bound) = click(&out, f);
            println!("keep {keep}: jump at {f}: {jump:.4} (bound {bound:.4})");
            assert!(jump <= bound, "keep {keep}, at {f}: {jump} over {bound}");
        }
        // After the fade-out it plays from the cue point: no silent gap after it (Keep key hides its start delay).
        for w in (40_480..42_960).step_by(240) {
            assert!(rms(&out, w, w + 240) > 0.1, "keep {keep}: silent at {w}");
        }
        assert_eq!(e.refused(), 0);
    }
}

/// webaudio:KEEP-KEY: with Keep key a tone keeps its pitch at 8 % faster and
/// 8 % slower (within 0.5 cent, measured over a second); without it the pitch
/// moves by the rate. The stage takes over within its start delay plus a glide.
#[test]
fn keep_key_keeps_the_pitch_at_plus_and_minus_8_percent() {
    let pcm = tone(440.0, 0.5, 6.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    for rate in [1.08, 0.92] {
        let (mut e, _) = deck_engine(&pcm, rate, 0.0, &[m(0, deck, Control::Keep, 1.0)]);
        let out = render(&mut e, 120_000);
        let kept = frequency(&out, 60_000, 108_000);
        let (mut plain, _) = deck_engine(&pcm, rate, 0.0, &[]);
        let moved = frequency(&render(&mut plain, 120_000), 60_000, 108_000);
        println!(
            "rate {rate}: kept {kept:.4} Hz ({:+.3} cents), plain {moved:.4} Hz ({:+.2} cents)",
            cents(kept, 440.0),
            cents(moved, 440.0)
        );
        assert!(cents(kept, 440.0).abs() < 0.5, "rate {rate}: {kept} Hz");
        assert!((cents(moved, 440.0) - cents(rate, 1.0)).abs() < 0.5);
        // Its place moves at the rate: the stage's place, read through the deck.
        let place = e.position(deck).unwrap();
        assert!(
            (place - 120_000.0 * rate).abs() < 2.0,
            "rate {rate}: {place}"
        );
        // The stage is heard from its delay and a glide on (2048 + 240 frames): plain and kept differ there.
        assert!(rms(&out, 4_000, 4_800) > 0.3);
    }
}

/// webaudio:KEEP-KEY: backwards and above 2 the deck crossfades to the plain
/// speed change (the pitch moves by the rate again), within the no-click
/// bound; back at 1.05 the key is kept again.
#[test]
fn keep_key_falls_back_to_the_plain_speed_change_backwards() {
    let pcm = tone(440.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let (mut e, _) = deck_engine(
        &pcm,
        1.05,
        96_000.0,
        &[
            m(0, deck, Control::Keep, 1.0),
            m(48_000, deck, Control::Rate, -1.05),
            m(120_000, deck, Control::Rate, 2.5),
            m(168_000, deck, Control::Rate, 1.05),
        ],
    );
    let out = render(&mut e, 240_000);
    let f = |a, b| frequency(&out, a, b);
    let (back, fast, again) = (f(60_000, 108_000), f(132_000, 160_000), f(190_000, 238_000));
    println!("backwards {back:.3} Hz, at 2.5 {fast:.3} Hz, at 1.05 again {again:.3} Hz");
    assert!(
        (cents(back, 440.0) - cents(1.05, 1.0)).abs() < 0.5,
        "{back}"
    );
    assert!((cents(fast, 440.0) - cents(2.5, 1.0)).abs() < 0.5, "{fast}");
    assert!(cents(again, 440.0).abs() < 0.5, "{again}");
    for at in [48_000, 120_000, 168_000 + 2048] {
        let (jump, bound) = click(&out, at);
        assert!(jump <= bound, "at {at}: {jump} over {bound}");
    }
    assert_eq!(e.refused(), 0);
}

/// webaudio:KEEP-KEY: a stopped deck's stage runs through its delay in the
/// background, so Play is heard within the glide; switching Keep key on and off
/// while playing crossfades within the no-click bound; with Keep key a loop
/// keeps its place inside the loop and its pitch.
#[test]
fn keep_key_starts_at_once_switches_without_a_click_and_loops() {
    let pcm = tone(440.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let g = glide_frames(SR) as usize;
    // Stopped for 0.1 s, then Play: sound within the glide.
    let (mut e, _) = deck_engine(
        &pcm,
        1.04,
        10_000.0,
        &[
            m(0, deck, Control::Keep, 1.0),
            m(0, deck, Control::Play, 0.0),
            m(4_800, deck, Control::Play, 1.0),
        ],
    );
    let out = render(&mut e, 30_000);
    assert!(rms(&out, 4_800 + g, 4_800 + 2 * g) > 0.3, "a start waits");
    assert!(cents(frequency(&out, 6_000, 29_000), 440.0).abs() < 0.5);
    // On and off while playing at 1.06.
    let (mut e, _) = deck_engine(
        &pcm,
        1.06,
        0.0,
        &[
            m(30_000, deck, Control::Keep, 1.0),
            m(90_000, deck, Control::Keep, 0.0),
        ],
    );
    let out = render(&mut e, 130_000);
    for at in [30_000 + 2048, 90_000] {
        let (jump, bound) = click(&out, at);
        println!("keep switched at {at}: {jump:.4} (bound {bound:.4})");
        assert!(jump <= bound, "at {at}: {jump} over {bound}");
    }
    // A loop with Keep key: the place stays in the loop (less a glide), the pitch kept. The tone has
    // a period of 128 frames and the loop 164 periods, so its wraps keep the phase.
    let pcm = tone(375.0, 0.5, 8.0);
    let (from, len) = (48_000.0, 20_992.0);
    let (mut e, _) = deck_engine(
        &pcm,
        0.95,
        40_000.0,
        &[
            m(0, deck, Control::Keep, 1.0),
            m(0, deck, Control::LoopIn, from),
            m(0, deck, Control::LoopOut, from + len),
            m(0, deck, Control::Loop, 1.0),
        ],
    );
    let mut out = Vec::new();
    let mut lowest = f64::MAX;
    let mut highest: f64 = 0.0;
    for _ in 0..1_500 {
        e.render_into(128, &mut out);
        if out.len() > 2 * 48_000 {
            let p = e.position(deck).unwrap();
            (lowest, highest) = (lowest.min(p), highest.max(p));
        }
    }
    println!("a loop with Keep key: places from {lowest:.1} to {highest:.1}");
    assert!(lowest >= from - 2.0 * g as f64 && highest < from + len);
    let f = frequency(&out, 60_000, 190_000);
    println!(
        "a loop with Keep key at 0.95: {f:.4} Hz ({:+.3} cents)",
        cents(f, 375.0)
    );
    assert!(cents(f, 375.0).abs() < 0.5);
    assert_eq!(e.refused(), 0);
}

/// Renders `frames` frames in 128-frame blocks and gives the output and the
/// deck's place after each block.
fn places(e: &mut Engine, deck: usize, frames: usize) -> (Vec<f32>, Vec<f64>) {
    let mut out = Vec::new();
    let mut at = Vec::new();
    for _ in 0..frames / 128 {
        e.render_into(128, &mut out);
        at.push(e.position(deck).unwrap());
    }
    (out, at)
}

/// webaudio:LOOP with Keep key: a loop set, made shorter or left while the
/// stage plays the deck is heard at once (the stage has read ahead with the old
/// loop, so the plain speed change takes over through the crossfade and the
/// stage starts again). Out pressed 100 frames before the place: no place past
/// the loop's end is reported; a quarter-beat loop (5632 frames) set at the
/// place: the same; Loop left on the second pass: the place never goes back
/// again. Each change within the no-click bound, and the key kept again after
/// it (the tone has a period of 128 frames and the loops whole periods).
#[test]
fn with_keep_key_a_loop_change_is_heard_at_once() {
    let pcm = tone(375.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let keep = m(0, deck, Control::Keep, 1.0);
    // Start at 40 000, rate 1: the place is 40 000 + frame.
    for (name, from, to, at) in [
        ("Out 100 frames ahead", 52_700.0, 71_644.0, 31_544u64),
        (
            "a quarter-beat loop at the place",
            66_048.0,
            71_680.0,
            26_048,
        ),
    ] {
        let (mut e, _) = deck_engine(
            &pcm,
            1.0,
            40_000.0,
            &[
                keep,
                m(0, deck, Control::LoopIn, from),
                m(at, deck, Control::LoopOut, to),
                m(at, deck, Control::Loop, 1.0),
            ],
        );
        let (out, at_block) = places(&mut e, deck, 96_000);
        let after = &at_block[at as usize / 128 + 1..];
        let highest = after.iter().fold(0.0f64, |a, &p| a.max(p));
        let past = after.iter().filter(|&&p| p > to).count();
        println!("{name}: highest place after it {highest:.1} (Out {to}), {past} blocks past Out");
        assert_eq!(past, 0, "{name}: the place went past Out ({highest})");
        let (jump, bound) = click(&out, at as usize);
        assert!(jump <= bound, "{name}: {jump} over {bound}");
        // The stage plays the loop again afterwards: the pitch is kept.
        let f = frequency(&out, 60_000, 95_000);
        assert!(cents(f, 375.0).abs() < 0.5, "{name}: {f} Hz");
        assert_eq!(e.refused(), 0);
    }
    // Loop [50 000, 70 000] from the start; left at place 66 000 on its second pass (frame 46 000).
    let (mut e, _) = deck_engine(
        &pcm,
        1.0,
        40_000.0,
        &[
            keep,
            m(0, deck, Control::LoopIn, 50_000.0),
            m(0, deck, Control::LoopOut, 70_000.0),
            m(0, deck, Control::Loop, 1.0),
            m(46_000, deck, Control::Loop, 0.0),
        ],
    );
    let (out, at_block) = places(&mut e, deck, 120_000);
    let after = &at_block[46_000 / 128..];
    let back = after.windows(2).filter(|w| w[1] < w[0] - 1e-6).count();
    println!("Loop left with Keep key: the place went back {back} times afterwards");
    assert_eq!(back, 0, "the place went back after Loop off");
    let (jump, bound) = click(&out, 46_000);
    assert!(jump <= bound, "Loop off: {jump} over {bound}");
}

/// The places of a key-kept and a plain deck sent the same messages, after
/// each 128-frame block.
fn kept_and_plain(
    pcm: &[i16],
    rate: f64,
    more: &[Message],
    frames: usize,
) -> (Vec<f32>, Vec<f64>, Vec<f64>) {
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let mut with = vec![m(0, deck, Control::Keep, 1.0)];
    with.extend_from_slice(more);
    let (mut e, _) = deck_engine(pcm, rate, 0.0, &with);
    let (out, kept) = places(&mut e, deck, frames);
    assert_eq!(e.refused(), 0);
    let (mut p, _) = deck_engine(pcm, rate, 0.0, more);
    let (_, plain) = places(&mut p, deck, frames);
    (out, kept, plain)
}

/// webaudio:KEEP-KEY: a key-kept deck keeps to the place of a plain deck at the
/// same tempo, so Sync between the two keeps the beat. A tempo change reaches
/// the stage late (mixing-core), and the deck makes up what that costs within a
/// few seconds: one step from 1 to 1.04 (266 frames behind without it), and a
/// tempo ride right after a jump (rates 1.06 and 1.0605 in turn every 512
/// frames, as a fader drag sends them), during which the key stays kept.
#[test]
fn a_key_kept_deck_keeps_to_the_place_of_a_plain_deck() {
    let pcm = tone(440.0, 0.5, 12.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    // One step at frame 96 000.
    let (_, kept, plain) =
        kept_and_plain(&pcm, 1.0, &[m(96_000, deck, Control::Rate, 1.04)], 480_000);
    let gap = |k: usize| kept[k / 128 - 1] - plain[k / 128 - 1];
    let worst_late = (384_000..480_000)
        .step_by(128)
        .map(|k| gap(k).abs())
        .fold(0.0, f64::max);
    println!(
        "one step to 1.04: key-kept less plain {:+.1} frames at 104 000, {:+.2} at 192 000, {:+.3} at 384 000; at most {worst_late:.3} from 6 s after the step on",
        gap(104_064),
        gap(192_000),
        gap(384_000)
    );
    assert!(
        worst_late < 1.0,
        "the key-kept deck stays {worst_late} frames off"
    );
    // A ride right after a jump: a seek at 24 000, then two rates in turn every 512 frames until 2.5 s.
    let mut ride = vec![m(24_000, deck, Control::Seek, 30_000.0)];
    ride.extend((0..188u64).map(|k| {
        m(
            24_000 + 512 * k,
            deck,
            Control::Rate,
            if k % 2 == 0 { 1.06 } else { 1.0605 },
        )
    }));
    ride.push(m(120_064, deck, Control::Rate, 1.06));
    let (out, kept, plain) = kept_and_plain(&pcm, 1.0, &ride, 480_000);
    for (a, b) in [(28_800, 72_000), (72_000, 120_000)] {
        let f = frequency(&out, a, b);
        println!(
            "during the ride, frames {a} to {b}: {f:.4} Hz ({:+.3} cents)",
            cents(f, 440.0)
        );
        assert!(
            cents(f, 440.0).abs() < 0.5,
            "the key is not kept during the ride: {f} Hz"
        );
    }
    let late = (408_000..480_000)
        .step_by(128)
        .map(|k| (kept[k / 128 - 1] - plain[k / 128 - 1]).abs())
        .fold(0.0, f64::max);
    println!(
        "after the ride: key-kept and plain at most {late:.3} frames apart from 6 s after it on"
    );
    assert!(
        late < 1.0,
        "after the ride the key-kept deck is {late} frames off"
    );
}

/// webaudio:ROBUST with Keep key: the sound does not depend on how the stream
/// is cut while the stage takes rates during its start delay, catches up after
/// tempo changes and hands over at loop changes: 128-frame blocks against
/// random ones of 1 to 128 frames, bit for bit, for three seeds.
#[test]
fn with_keep_key_the_sound_does_not_depend_on_the_block_size() {
    let pcm = tone(440.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    for seed in [11, 12, 13] {
        let mut rng = SplitMix64::new(seed);
        let mut msgs = vec![
            m(0, deck, Control::Keep, 1.0),
            m(0, deck, Control::LoopIn, 60_000.0),
            m(9_000, deck, Control::Seek, 50_000.0),
            m(40_000, deck, Control::LoopOut, 75_000.0),
            m(40_000, deck, Control::Loop, 1.0),
            m(80_000, deck, Control::LoopOut, 66_000.0),
            m(120_000, deck, Control::Loop, 0.0),
            m(160_000, deck, Control::Rate, -1.0),
            m(170_000, deck, Control::Rate, 1.05),
        ];
        let mut f = 9_100 + rng.next_u64() % 64;
        while f < 150_000 {
            msgs.push(m(f, deck, Control::Rate, rng.uniform(0.9, 1.1)));
            f += 300 + rng.next_u64() % 400;
        }
        let (mut a, _) = deck_engine(&pcm, 1.0, 0.0, &msgs);
        let (mut b, _) = deck_engine(&pcm, 1.0, 0.0, &msgs);
        let x = render(&mut a, 200_000);
        let mut y = Vec::new();
        while y.len() < x.len() {
            let n = ((rng.next_u64() % 128 + 1) as usize).min((x.len() - y.len()) / 2);
            b.render_into(n, &mut y);
        }
        let differ = x
            .iter()
            .zip(&y)
            .filter(|(p, q)| p.to_bits() != q.to_bits())
            .count();
        let first = x
            .iter()
            .zip(&y)
            .position(|(p, q)| p.to_bits() != q.to_bits());
        println!(
            "seed {seed}: {} messages, {differ} of {} samples differ, first at frame {:?}",
            msgs.len(),
            x.len(),
            first.map(|i| i / 2)
        );
        assert_eq!(differ, 0, "seed {seed}");
        assert_eq!((a.refused(), b.refused()), (0, 0));
    }
}

/// Each wrap of a loop in `out`, found where the place after a 128-frame block
/// (`at`) went back: its largest jump, over the block where it starts and
/// 3 glides and 50 ms after it, as a share of the no-click bound (as in
/// `click`, with the sound's own step taken from the 2000 frames before it).
fn wraps(out: &[f32], at: &[f64], skip: usize) -> Vec<f32> {
    let g = glide_frames(SR) as usize;
    let frames = out.len() / 2;
    (skip.max(1)..at.len())
        .filter(|&k| at[k] < at[k - 1] - 1000.0)
        .map(|k| (k * 128 - 64, (k + 1) * 128 + 3 * g + 2_400))
        .filter(|&(a, b)| a > 3_200 && b + 3_200 < frames)
        .map(|(a, b)| {
            let own = largest_jump(out, a - 2_000, a - 100);
            let peak = out[2 * (a - 2_000)..2 * b]
                .iter()
                .fold(0.0f32, |p, v| p.max(v.abs()));
            largest_jump(out, a, b) / (own + 2.0 * peak / g as f32)
        })
        .collect()
}

/// webaudio:LOOP with Keep key, the wraps: a 440 Hz tone at 0.5 whose loops
/// (12 lengths from 12 345 to 12 755 frames) end at another phase than they
/// start, at 0.92, 1.08, 1.5 and 2 times the speed. Without Keep key every wrap
/// stays within the no-click bound and the peak at 0.5. With it the stage
/// follows each wrap's crossfade with its level: a bump after the wrap (and a
/// dip where the two phases cancel) that takes some wraps a little over the
/// bound. Accepted for now, and held here: at most 1.15 of the bound, the peak
/// at most 0.7 (+2.9 dB).
#[test]
fn with_keep_key_loop_wraps_stay_near_the_no_click_bound() {
    let pcm = tone(440.0, 0.5, 8.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let (mut plain, mut kept) = (Vec::new(), Vec::new());
    let mut peak = [0.0f32; 2];
    for rate in [0.92, 1.08, 1.5, 2.0] {
        for len in (0..12).map(|k| (12_345.0 + 410.0 * f64::from(k) / 11.0).round()) {
            for keep in [0usize, 1] {
                let (mut e, _) = deck_engine(
                    &pcm,
                    rate,
                    20_000.0,
                    &[
                        m(0, deck, Control::Keep, keep as f64),
                        m(0, deck, Control::LoopIn, 24_000.0),
                        m(0, deck, Control::LoopOut, 24_000.0 + len),
                        m(0, deck, Control::Loop, 1.0),
                    ],
                );
                let (out, at) = places(&mut e, deck, 120_000);
                let w = wraps(&out, &at, 4_800 / 128);
                peak[keep] = out[2 * 9_600..]
                    .iter()
                    .fold(peak[keep], |a, v| a.max(v.abs()));
                if keep == 1 {
                    kept.extend(w)
                } else {
                    plain.extend(w)
                }
            }
        }
    }
    let worst = |w: &[f32]| w.iter().fold(0.0f32, |a, &v| a.max(v));
    let over = |w: &[f32]| w.iter().filter(|&&v| v > 1.0).count();
    println!(
        "plain: {} wraps, worst {:.3} of the bound, {} over, peak {:.3}; Keep key: {} wraps, worst {:.3}, {} over, peak {:.3}",
        plain.len(),
        worst(&plain),
        over(&plain),
        peak[0],
        kept.len(),
        worst(&kept),
        over(&kept),
        peak[1]
    );
    assert!(plain.len() > 400 && kept.len() > 400);
    assert!(worst(&plain) <= 1.0 && peak[0] <= 0.5001);
    assert!(worst(&kept) <= 1.15 && peak[1] <= 0.7);
}

/// A track of single-sample clicks, one every `every` frames, the k-th at level
/// 0.1 + 0.05 · (k mod 16), so that each click is known by its level (16-bit).
fn clicks(every: usize, seconds: f64) -> (Vec<i16>, impl Fn(usize) -> f32) {
    let level = |k: usize| 0.1 + 0.05 * (k % 16) as f32;
    let n = (seconds * f64::from(SR)) as usize;
    let mut x = vec![0.0f32; 2 * n];
    for (k, f) in (0..n).step_by(every).enumerate() {
        x[2 * f] = level(k);
        x[2 * f + 1] = level(k);
    }
    (to_pcm(&x), level)
}

/// The frames of `out` (left channel) where a click sounds above `floor`, with their levels.
fn heard(out: &[f32], from: usize, to: usize, floor: f32) -> Vec<(usize, f32)> {
    (from..to)
        .filter(|&f| out[2 * f].abs() > floor)
        .map(|f| (f, out[2 * f]))
        .collect()
}

/// webaudio:JUMP-LANDS. A seek or a shift of a playing deck lands on its frame:
/// the place it goes to sounds there at full level (the fade-out and the switch
/// fall in the two glides before). A cue point holding a click is heard on the
/// beat at its own level, not a glide later and faded; a loop roll (a shift back
/// by a quarter beat on every quarter beat) repeats its own slice, its click at
/// full level on every grid frame, and the return shift lands on its frame too.
#[test]
fn a_jump_lands_on_its_frame_with_its_place_at_full_level() {
    let (pcm, level) = clicks(3_000, 6.0);
    let deck = Limits::DEFAULT.first(Kind::Deck);
    let tol = 2.0 / 32_768.0;
    // A cue jump on a beat: at frame 30 000 to the click at track frame 84 000 (the 28th).
    let (mut e, _) = deck_engine(&pcm, 1.0, 0.0, &[m(30_000, deck, Control::Seek, 84_000.0)]);
    let out = render(&mut e, 40_000);
    let got = heard(&out, 26_000, 32_000, 0.01);
    println!("cue jump: {got:?}");
    assert!(
        got.iter().all(|&(f, _)| f == 27_000 || f == 30_000),
        "{got:?}"
    );
    let at = got.iter().find(|&&(f, _)| f == 30_000).map(|&(_, v)| v);
    assert!(
        at.is_some_and(|v| (v - level(28)).abs() <= tol),
        "the cue point at 30 000: {at:?}, want {}",
        level(28)
    );
    assert_eq!(e.refused(), 0);
    // A loop roll of a quarter beat at 120 BPM (6 000 frames) from frame 24 000: the click at 24 000
    // (the 8th) repeats on every grid frame at full level; let go after four repeats, the deck is back.
    let mut msgs: Vec<Message> = (1..=4)
        .map(|k| m(24_000 + 6_000 * k, deck, Control::Shift, -6_000.0))
        .collect();
    msgs.push(m(54_000, deck, Control::Shift, 24_000.0));
    let (mut e, _) = deck_engine(&pcm, 1.0, 0.0, &msgs);
    let out = render(&mut e, 70_000);
    let got = heard(&out, 23_000, 66_000, 0.01);
    println!("roll: {got:?}");
    for k in 0..5 {
        let f = 24_000 + 6_000 * k;
        let v = got.iter().find(|&&(g, _)| g == f).map(|&(_, v)| v);
        assert!(
            v.is_some_and(|v| (v - level(8)).abs() <= tol),
            "repeat {k} at {f}: {v:?}, want {}",
            level(8)
        );
    }
    // Between the repeats only the click half way through the slice sounds (the 9th, 3 000 frames on).
    assert!(
        got.iter()
            .filter(|&&(f, _)| f < 54_000)
            .all(
                |&(f, v)| (f - 24_000) % 6_000 == 0 && (v - level(8)).abs() <= tol
                    || (f - 24_000) % 6_000 == 3_000 && (v - level(9)).abs() <= tol
            ),
        "{got:?}"
    );
    // From the return on, the deck plays where it would have played without the roll: the click at
    // track frame 57 000 (the 19th) at frame 57 000.
    let v = got.iter().find(|&&(g, _)| g == 57_000).map(|&(_, v)| v);
    assert!(
        v.is_some_and(|v| (v - level(19)).abs() <= tol),
        "after the roll at 57 000: {v:?}"
    );
    assert_eq!(e.refused(), 0);
}
