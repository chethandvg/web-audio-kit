// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:CUE: the cue mix and the headphones. In Split, channel 1 is the
//! master summed to mono and channel 2 the headphones summed to mono; the
//! headphones hear exactly what the cued blocks give (their limiter's look-ahead
//! later); a block cued before the master's limiter is heard in line with itself
//! in the master at every blend; no headphone sample passes the limiter's
//! ceiling, whatever the level; with the route at the master the main output is
//! the master bit for bit, whatever is cued; and a Cue switch, the blend, the
//! level, the route, a cued block switched off, removed or added, and the
//! master's limiter switched off, removed and added make no click on any of the
//! four channels.

mod support;

use mixing_core::{LOOKAHEAD_SECONDS, limiter_latency};
use support::{around, largest_jump};
use web_audio_kit::rig::{TwoDecks, two_deck_engine};
use web_audio_kit::{
    Control, Engine, Kind, LIMITER_CEILING_DB, Limits, Message, OUTPUTS, TrackInput, glide_frames,
    test_material, to_pcm,
};

const SR: u32 = 48_000;

/// The look-ahead of every limiter in frames: the headphones' own limiter delays them by as much.
fn look() -> usize {
    limiter_latency(SR, LOOKAHEAD_SECONDS).unwrap()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn m(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

/// Renders `frames` frames: every channel of the output, one row each.
fn render(e: &mut Engine, frames: usize) -> [Vec<f32>; OUTPUTS] {
    let mut out: [Vec<f32>; OUTPUTS] = Default::default();
    let mut left = frames;
    while left > 0 {
        let n = left.min(128);
        e.render(n);
        for (row, ch) in out.iter_mut().zip(&e.out) {
            row.extend_from_slice(&ch[..n]);
        }
        left -= n;
    }
    out
}

/// Two channels as interleaved stereo (for the shared no-click measure).
fn pair(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).flat_map(|(&x, &y)| [x, y]).collect()
}

/// The largest difference between `a` and `b` from frame `from` on.
fn most_apart(a: &[f32], b: &[f32], from: usize) -> f32 {
    most_apart_late(a, b, from, 0)
}

/// The largest difference between `a` and `b` played `lag` frames later, from frame `from` of `b` on.
fn most_apart_late(a: &[f32], b: &[f32], from: usize, lag: usize) -> f32 {
    a[from + lag..]
        .iter()
        .zip(&b[from..])
        .fold(0.0, |d, (x, y)| d.max((x - y).abs()))
}

/// Two decks of the test material, each through a gain (a channel); deck 2 a third of a
/// second in and at rate 0.97, so the two differ. The output reads `heard`; the gain of
/// deck 2 is cued; the headphones hear the cue mix alone at level 1; the route is `route`.
fn two_channels(route: f64, heard: usize) -> Engine {
    let limits = Limits::DEFAULT;
    let (d1, g1) = (limits.first(Kind::Deck), limits.first(Kind::Gain));
    let (d2, g2) = (d1 + 1, g1 + 1);
    let pcm = to_pcm(&test_material(f64::from(SR), 2 * SR as usize));
    let tracks = [d1, d2].map(|block| TrackInput {
        block,
        pcm: &pcm,
        channels: 2,
        sample_rate: f64::from(SR),
    });
    let mut msgs = vec![];
    for (deck, gain) in [(d1, g1), (d2, g2)] {
        msgs.extend([
            m(0, deck, Control::Present, 1.0),
            m(0, deck, Control::Play, 1.0),
            m(0, gain, Control::Present, 1.0),
            m(0, gain, Control::InA, deck as f64),
            m(0, gain, Control::Gain, 0.8),
        ]);
    }
    msgs.extend([
        m(0, d2, Control::Seek, 16_000.0),
        m(0, d2, Control::Rate, 0.97),
        m(0, g2, Control::Cue, 1.0),
        m(0, 0, Control::InA, [g1, g2][heard] as f64),
        m(0, 0, Control::Blend, 0.0),
        m(0, 0, Control::Phones, 1.0),
        m(0, 0, Control::Route, route),
    ]);
    Engine::with_script(SR, limits, &tracks, &msgs).unwrap()
}

#[test]
fn split_is_the_master_in_mono_on_the_left_and_the_cue_mix_in_mono_on_the_right() {
    let frames = SR as usize;
    let from = 4 * glide_frames(SR) as usize; // after every fade-in
    let [l, r, pl, pr] = render(&mut two_channels(0.0, 0), frames);
    let [sl, sr, spl, spr] = render(&mut two_channels(1.0, 0), frames);
    let [al, ar, ..] = render(&mut two_channels(0.0, 1), frames);
    assert!(most_apart(&l, &r, from) > 0.01, "the master is stereo");
    let mono: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
    let ears: Vec<f32> = pl.iter().zip(&pr).map(|(a, b)| 0.5 * (a + b)).collect();
    let (left, right) = (most_apart(&sl, &mono, from), most_apart(&sr, &ears, from));
    // the headphones' limiter (idle here: the sound stays under its ceiling) delays them by its look-ahead
    let (cue_l, cue_r) = (
        most_apart_late(&pl, &al, from, look()),
        most_apart_late(&pr, &ar, from, look()),
    );
    let same = most_apart(&spl, &pl, from).max(most_apart(&spr, &pr, from));
    println!(
        "Split: left against the master's mono sum {left:e}, right against the headphones' {right:e}; the headphones against the cued channel alone, {} frames later, {cue_l:e} and {cue_r:e}; channels 3 and 4 in both routes {same:e}",
        look()
    );
    assert!(left <= 1e-6 && right <= 1e-6);
    assert!(cue_l <= 1e-6 && cue_r <= 1e-6 && same == 0.0);
    assert!(
        most_apart(&ears, &mono, from) > 0.01,
        "the two ears hear different sounds"
    );
}

#[test]
fn the_measure_finds_a_route_switched_without_its_glide() {
    // Channels 1 and 2 cut from the stereo master to Split at one frame: the click the
    // route's glide prevents. The same measure as the other tests must flag it.
    let frames = SR as usize;
    let f = 24_030;
    let [l, r, ..] = render(&mut two_channels(0.0, 0), frames);
    let [sl, sr, ..] = render(&mut two_channels(1.0, 0), frames);
    let cut: Vec<f32> = pair(&l, &r)[..2 * f]
        .iter()
        .chain(&pair(&sl, &sr)[2 * f..])
        .copied()
        .collect();
    let (jump, own, limit) = around(&cut, f, glide_frames(SR) as usize);
    println!(
        "a route cut at once: largest jump {jump:.4}, own step {own:.4}, {:.1} times the bound",
        jump / limit
    );
    assert!(jump > 1.5 * limit);
}

#[test]
fn with_the_route_at_the_master_the_main_output_is_the_master_bit_for_bit_whatever_is_cued() {
    let rig = TwoDecks::ids(&Limits::DEFAULT).unwrap();
    let frames = 2 * SR as usize;
    let mut plain = two_deck_engine(SR).unwrap();
    let mut cued = two_deck_engine(SR).unwrap();
    for msg in [
        m(1_000, rig.fader[0], Control::Cue, 1.0),
        m(2_000, 0, Control::Blend, 0.3),
        m(3_000, 0, Control::Phones, 2.0),
        m(5_000, rig.split[1], Control::Cue, 1.0),
        m(30_000, rig.split[1], Control::Cue, 0.0),
        m(40_000, rig.fader[0], Control::Cue, 0.0),
        m(50_000, rig.deck[1], Control::Cue, 1.0),
        m(70_000, 0, Control::Blend, 1.0),
    ] {
        assert!(cued.send(msg));
    }
    let [l, r, pl, ..] = render(&mut plain, frames);
    let [cl, cr, cpl, ..] = render(&mut cued, frames);
    assert!(l == cl && r == cr, "channels 1 and 2 changed");
    assert!(
        most_apart(&pl, &cpl, 0) > 0.01,
        "the headphones did hear the cue"
    );
    assert_eq!(cued.refused(), 0);
}

#[test]
fn the_cue_the_blend_the_level_and_the_route_make_no_click() {
    // A 440 Hz tone at 0.5 through gain 1 to the output; a 1009 Hz tone at 0.3 through gain
    // 2, which only the cue can bring to the headphones. Each change 30 frames after a
    // multiple of 12 000, so that the tones are not at a zero crossing.
    let limits = Limits::DEFAULT;
    let (t1, g1) = (limits.first(Kind::Tone), limits.first(Kind::Gain));
    let (t2, g2) = (t1 + 1, g1 + 1);
    let glide = glide_frames(SR);
    let mut msgs = vec![];
    for (tone, gain, hz, level) in [(t1, g1, 440.0, 0.5), (t2, g2, 1009.0, 0.3)] {
        msgs.extend([
            m(0, tone, Control::Present, 1.0),
            m(0, tone, Control::Freq, hz),
            m(0, tone, Control::Level, level),
            m(0, gain, Control::Present, 1.0),
            m(0, gain, Control::InA, tone as f64),
        ]);
    }
    msgs.push(m(0, 0, Control::InA, g1 as f64));
    let at = |k: u64| 12_000 * k + 30;
    let events = [
        (at(1), g2, Control::Cue, 1.0),
        (at(2), 0, Control::Route, 1.0),
        (at(3), 0, Control::Blend, 0.5),
        (at(4), 0, Control::Phones, 0.5),
        (at(5), g2, Control::Cue, 0.0),
        (at(6), g2, Control::Cue, 1.0),
        (at(7), g2, Control::On, 0.0),
        (at(8), g2, Control::On, 1.0),
        (at(9), g2, Control::On, 0.0), // removed as a host removes: off, then out one glide later
        (at(9) + u64::from(glide), g2, Control::Present, 0.0),
        (at(10), g2, Control::Present, 1.0), // back, cued in the frame it is added
        (at(10), g2, Control::InA, t2 as f64),
        (at(10), g2, Control::Cue, 1.0),
        (at(11), 0, Control::Blend, 0.0),
        (at(12), 0, Control::Phones, 1.5),
        (at(13), 0, Control::Route, 0.0),
    ];
    msgs.extend(events.iter().map(|&(f, b, c, v)| m(f, b, c, v)));
    let mut e = Engine::with_script(SR, limits, &[], &msgs).unwrap();
    let [l, r, pl, pr] = render(&mut e, 12_000 * 15);
    assert_eq!(e.refused(), 0);
    let (main, phones) = (pair(&l, &r), pair(&pl, &pr));
    assert!(largest_jump(&phones, at(1) as usize + 1000, at(2) as usize) > 0.01);
    let mut worst: f32 = 0.0;
    for &(f, block, control, value) in &events {
        for (name, x) in [("channels 1 and 2", &main), ("channels 3 and 4", &phones)] {
            let (jump, own, limit) = around(x, f as usize, glide as usize);
            println!(
                "frame {f:>6} ({control:?} {value} on block {block}), {name}: largest jump {jump:.5}, own step {own:.5}, bound {limit:.5}, {:.3} of the bound",
                jump / limit
            );
            worst = worst.max(jump / limit);
            assert!(
                jump <= limit,
                "a click at frame {f} on {name}: {jump} > {limit}"
            );
        }
    }
    println!("worst: {worst:.3} of the bound");
}

/// A tone of `hz` at `level` through gain 1 (cued) and the limiter (switched on or not by
/// `limit`) to the output; the headphones at `blend`, `phones`.
fn through_the_limiter(hz: f64, level: f64, blend: f64, phones: f64, limit: f64) -> Vec<Message> {
    let limits = Limits::DEFAULT;
    let (t, g, l) = (
        limits.first(Kind::Tone),
        limits.first(Kind::Gain),
        limits.first(Kind::Limiter),
    );
    vec![
        m(0, t, Control::Present, 1.0),
        m(0, t, Control::Freq, hz),
        m(0, t, Control::Level, level),
        m(0, g, Control::Present, 1.0),
        m(0, g, Control::InA, t as f64),
        m(0, g, Control::Cue, 1.0),
        m(0, l, Control::Present, 1.0),
        m(0, l, Control::InA, g as f64),
        m(0, l, Control::On, limit),
        m(0, 0, Control::InA, l as f64),
        m(0, 0, Control::Blend, blend),
        m(0, 0, Control::Phones, phones),
    ]
}

#[test]
fn a_block_cued_before_the_limiter_is_heard_in_line_with_itself_in_the_master() {
    // The limiter delays the master by its look-ahead (72 frames at 48 kHz). Unless the cue mix is
    // delayed as much, a tone that is cued and in the master cancels in the headphones where 72
    // frames are half its period or an odd number of halves (333 Hz, 1000 Hz) and doubles between.
    let frames = SR as usize / 2;
    let heard = |hz: f64, blend: f64, limit: f64| {
        let msgs = through_the_limiter(hz, 0.25, blend, 1.0, limit);
        let mut e = Engine::with_script(SR, Limits::DEFAULT, &[], &msgs).unwrap();
        let [_, _, pl, _] = render(&mut e, frames);
        rms(&pl[frames - 12_000..])
    };
    for limit in [1.0, 0.0] {
        for hz in [333.3333, 666.6667, 1000.0, 2000.0] {
            let (cue, master, mid) = (
                heard(hz, 0.0, limit),
                heard(hz, 1.0, limit),
                heard(hz, 0.5, limit),
            );
            // the smooth law: each at cos(pi/4) in the middle; in line, the two add
            let want = std::f64::consts::FRAC_1_SQRT_2 * (cue + master);
            println!(
                "limiter {limit}, {hz} Hz: headphones at the cue {cue:.5}, at the master {master:.5}, in the middle {mid:.5} (in line: {want:.5})"
            );
            assert!(
                (mid / want - 1.0).abs() <= 0.01,
                "{hz} Hz, limiter {limit}: {mid} against {want}"
            );
        }
    }
}

#[test]
fn the_limiter_switched_off_removed_and_added_under_a_cue_makes_no_click() {
    // A 440 Hz tone at 0.5, cued, through the limiter; the headphones in the middle, so that they
    // hear the cue mix and the master, each delayed by the limiter's look-ahead while it is on.
    let limits = Limits::DEFAULT;
    let (g, l) = (limits.first(Kind::Gain), limits.first(Kind::Limiter));
    let glide = glide_frames(SR);
    let at = |k: u64| 12_000 * k + 30;
    let events = [
        (at(1), l, Control::On, 0.0),
        (at(2), l, Control::On, 1.0),
        (at(3), l, Control::On, 0.0), // removed as a host removes: off, the output past it, then out
        (at(3) + u64::from(glide), 0, Control::InA, g as f64),
        (at(3) + u64::from(glide), l, Control::Present, 0.0),
        (at(4), l, Control::Present, 1.0), // back in front of the output: it holds, then fades in
        (at(4), l, Control::InA, g as f64),
        (at(4), 0, Control::InA, l as f64),
    ];
    let mut msgs = through_the_limiter(440.0, 0.5, 0.5, 1.0, 1.0);
    msgs.extend(events.iter().map(|&(f, b, c, v)| m(f, b, c, v)));
    let mut e = Engine::with_script(SR, limits, &[], &msgs).unwrap();
    let [l1, r1, pl, pr] = render(&mut e, 12_000 * 6);
    assert_eq!(e.refused(), 0);
    let (main, phones) = (pair(&l1, &r1), pair(&pl, &pr));
    let mut worst: f32 = 0.0;
    for &(f, block, control, value) in &events {
        for (name, x) in [("channels 1 and 2", &main), ("channels 3 and 4", &phones)] {
            let (jump, own, limit) = around(x, f as usize, glide as usize);
            println!(
                "frame {f:>6} ({control:?} {value} on block {block}), {name}: largest jump {jump:.5}, own step {own:.5}, {:.3} of the bound",
                jump / limit
            );
            worst = worst.max(jump / limit);
            assert!(jump <= limit, "a click at frame {f} on {name}");
        }
    }
    println!("worst: {worst:.3} of the bound");
}

#[test]
fn no_headphone_sample_passes_the_limiters_ceiling_whatever_the_level() {
    // A 220 Hz tone peaking at 0.9, cued and heard alone in the headphones at +3 dB (Patchdeck's
    // most) and at +12 dB (the control's most). Clamped only, 4064 of 9600 samples sat at full
    // scale at +3 dB (the review's probe); through the headphones' limiter none passes its ceiling.
    let ceiling = 10f64.powf(LIMITER_CEILING_DB / 20.0) as f32;
    let from = 4 * glide_frames(SR) as usize;
    for phones in [1.4125, 4.0] {
        let mut msgs = through_the_limiter(220.0, 0.9, 0.0, phones, 1.0);
        msgs.push(m(
            0,
            0,
            Control::InA,
            Limits::DEFAULT.first(Kind::Gain) as f64,
        )); // no limiter on the master
        let mut e = Engine::with_script(SR, Limits::DEFAULT, &[], &msgs).unwrap();
        let [_, _, pl, pr] = render(&mut e, SR as usize / 2);
        let ears = || pl[from..].iter().chain(&pr[from..]);
        let peak = ears().fold(0.0f32, |p, v| p.max(v.abs()));
        let full = ears().filter(|v| v.abs() >= 0.999).count();
        println!(
            "Phones {phones}: headphone peak {peak:.5} (ceiling {ceiling:.5}), {full} samples at full scale"
        );
        assert!(peak <= ceiling + 1e-6 && full == 0, "Phones {phones}");
        assert!(
            peak > 0.9 * ceiling,
            "the limiter holds them at the ceiling, not lower"
        );
    }
}

#[test]
fn a_cue_that_takes_the_headphones_over_the_ceiling_is_held_down_by_their_limiter() {
    // A 440 Hz tone at 0.5 to the master, a 1009 Hz tone at 0.3 cued, the headphones in the
    // middle at level 2: the cue switched on lifts them from a peak of 0.71 to about 1.13, so
    // their limiter takes them down over its look-ahead (1.5 ms), faster than the 5 ms glide.
    // Measured with the no-click measure, as a stated limit of the rule, not as a switch's click.
    let limits = Limits::DEFAULT;
    let (t1, g1) = (limits.first(Kind::Tone), limits.first(Kind::Gain));
    let (t2, g2) = (t1 + 1, g1 + 1);
    let ceiling = 10f64.powf(LIMITER_CEILING_DB / 20.0) as f32;
    let f = 12_030;
    let mut worst: f32 = 0.0;
    for phones in [1.0, 2.0] {
        let mut msgs = vec![];
        for (tone, gain, hz, level) in [(t1, g1, 440.0, 0.5), (t2, g2, 1009.0, 0.3)] {
            msgs.extend([
                m(0, tone, Control::Present, 1.0),
                m(0, tone, Control::Freq, hz),
                m(0, tone, Control::Level, level),
                m(0, gain, Control::Present, 1.0),
                m(0, gain, Control::InA, tone as f64),
            ]);
        }
        msgs.extend([
            m(0, 0, Control::InA, g1 as f64),
            m(0, 0, Control::Blend, 0.5),
            m(0, 0, Control::Phones, phones),
            m(f, g2, Control::Cue, 1.0),
        ]);
        let mut e = Engine::with_script(SR, limits, &[], &msgs).unwrap();
        let [_, _, pl, pr] = render(&mut e, 2 * f as usize);
        let phones_out = pair(&pl, &pr);
        let (jump, own, limit) = around(&phones_out, f as usize, glide_frames(SR) as usize);
        let peak = phones_out.iter().fold(0.0f32, |p, v| p.max(v.abs()));
        println!(
            "Phones {phones}: the cue on, largest jump {jump:.5}, own step {own:.5}, {:.3} of the bound; peak {peak:.5}",
            jump / limit
        );
        assert!(peak <= ceiling + 1e-6);
        worst = worst.max(jump / limit);
    }
    println!("worst: {worst:.3} of the bound");
    assert!(worst <= 1.0, "a click: {worst} of the bound");
}
