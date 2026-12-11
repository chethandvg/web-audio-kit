// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:FX: the effects block runs mixing-core's FxUnit and keeps the rules
//! of every block. Added, it passes its input bit for bit until it is engaged;
//! switched off it gives its input bit for bit; it keeps time with the desk's
//! tempo (the output's `tempo`); what it plays equals mixing-core's FxUnit on the
//! same sound; adding, engaging, switching, moving, switching off and removing
//! it make no click; removed or off, it rings out unheard and comes back clean.

mod support;

use mixing_core::{Effect, FxUnit, echo_delay};
use support::largest_jump;
use web_audio_kit::{Control, Engine, Kind, Limits, Message, glide_frames};

const SR: u32 = 48_000;

fn m(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

/// A 440 Hz tone at 0.5 (block 5) through the effects block (if given) to the output, with `more`.
fn render(fx: Option<usize>, more: &[Message], frames: usize) -> (Vec<f32>, Engine) {
    let limits = Limits::DEFAULT;
    let tone = limits.first(Kind::Tone);
    let mut e = Engine::new(SR, limits).unwrap();
    let mut msgs = vec![
        m(0, tone, Control::Present, 1.0),
        m(0, tone, Control::Freq, 440.0),
        m(0, tone, Control::Level, 0.5),
    ];
    match fx {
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
    (out, e)
}

/// The tone of `render` as the engine computes it: its sine (`sin_turns`) at level 0.5, faded
/// in over the 5 ms glide as a block that was added, interleaved stereo, in 64-bit floats.
fn tone(frames: usize) -> Vec<f64> {
    let mut on = mixing_core::Ramp::new(0.0, glide_frames(SR));
    on.set(1.0);
    let (step, mut phase) = (440.0 / f64::from(SR), 0.0);
    let mut out = Vec::with_capacity(2 * frames);
    for _ in 0..frames {
        let v = web_audio_kit::sin_turns(phase) * 0.5;
        phase += step;
        if phase >= 1.0 {
            phase -= 1.0;
        }
        let g = if on.steady() { 1.0 } else { on.next_value() };
        let o = if g == 1.0 && on.steady() {
            v
        } else {
            g * v + (1.0 - g) * 0.0
        };
        out.extend([o, o]);
    }
    out
}

fn same(x: &[f32], y: &[f32], from: usize) -> bool {
    x[2 * from..]
        .iter()
        .zip(&y[2 * from..])
        .all(|(a, b)| a.to_bits() == b.to_bits())
}

#[test]
fn added_out_or_off_the_effects_block_passes_its_input_bit_for_bit() {
    let fx = Limits::DEFAULT.first(Kind::Fx);
    let (dry, _) = render(None, &[], 96_000);
    // Added with its defaults (engage 0): it fades in passing the tone unchanged.
    let (added, _) = render(Some(fx), &[m(0, fx, Control::Amount, 1.0)], 96_000);
    assert!(same(&added, &dry, 0), "added, not engaged");
    // Engaged and switched off: once off, its dry input.
    let (off, _) = render(
        Some(fx),
        &[
            m(0, fx, Control::Engage, 1.0),
            m(12_000, fx, Control::Effect, 1.0),
            m(24_000, fx, Control::On, 0.0),
        ],
        96_000,
    );
    assert!(same(&off, &dry, 24_000 + 240), "off");
    // A flanger taken out: once its 5 ms glide is over, its input bit for bit.
    let (out, _) = render(
        Some(fx),
        &[
            m(0, fx, Control::Effect, 2.0),
            m(0, fx, Control::Engage, 1.0),
            m(30_000, fx, Control::Engage, 0.0),
        ],
        96_000,
    );
    assert!(!same(&out, &dry, 6_000), "the flanger changed nothing");
    assert!(same(&out, &dry, 30_000 + 240), "a flanger taken out");
}

#[test]
fn the_engine_plays_what_mixing_cores_effects_unit_plays_in_time_with_the_desk() {
    // The same tone through mixing-core's FxUnit, with the same changes on the same frames: the
    // engine's output, once the block has faded in, is that sound as 32-bit floats, bit for bit.
    let fx = Limits::DEFAULT.first(Kind::Fx);
    let changes = [
        m(0, 0, Control::Tempo, 128.0),
        m(0, fx, Control::Engage, 1.0),
        m(20_000, fx, Control::Beats, 0.75),
        m(40_000, 0, Control::Tempo, 100.0),
        m(60_000, fx, Control::Effect, 1.0),
        m(80_000, fx, Control::Amount, 0.9),
        m(100_000, fx, Control::Effect, 2.0),
        m(120_000, fx, Control::Engage, 0.0),
    ];
    let frames = 150_000;
    let (out, _) = render(Some(fx), &changes, frames);
    let (dry, _) = render(None, &[], frames);
    let x = tone(frames);
    assert!(
        same(&dry, &x.iter().map(|&v| v as f32).collect::<Vec<_>>(), 0),
        "the tone as the engine makes it"
    );
    let mut unit = FxUnit::new(SR, 2).unwrap();
    let mut y = x;
    let mut at = 0;
    for f in [0, 20_000, 40_000, 60_000, 80_000, 100_000, 120_000, frames] {
        unit.process(&mut y[2 * at..2 * f]).unwrap();
        for c in changes.iter().filter(|c| c.frame as usize == f) {
            match c.control {
                Control::Tempo => unit.set_bpm(c.value),
                Control::Engage => unit.set_engaged(c.value == 1.0),
                Control::Beats => unit.set_beats(c.value),
                Control::Amount => unit.set_amount(c.value),
                _ => unit.set_effect(Effect::from_index(c.value as usize).unwrap()),
            }
            .unwrap();
        }
        at = f;
    }
    let want: Vec<f32> = y.iter().map(|&v| v.clamp(-1.0, 1.0) as f32).collect();
    assert!(same(&out, &want, 240));
    // The first repeat comes back after half a beat of 128 BPM (the desk's tempo), 11 250 frames.
    let d = echo_delay(0.5, 128.0, SR).unwrap();
    assert_eq!(d, 11_250);
    assert!(
        same(&out[..2 * d], &dry[..2 * d], 0)
            && !same(&out[..2 * (d + 10)], &dry[..2 * (d + 10)], 0)
    );
}

#[test]
fn the_flangers_sweep_is_read_from_the_engine() {
    let fx = Limits::DEFAULT.first(Kind::Fx);
    let (_, mut e) = render(
        Some(fx),
        &[
            m(0, fx, Control::Effect, 2.0),
            m(0, fx, Control::Engage, 1.0),
            m(0, 0, Control::Tempo, 120.0),
        ],
        30_000,
    );
    let mut r = vec![0.0; e.reading_len()];
    e.readings(&mut r);
    let sweep = r[1 + web_audio_kit::READING_STRIDE * fx + 3];
    // Half a beat at 120 BPM sweeps once in two beats (48 000 frames); after 30 000 frames the
    // phase is 0.625, past the top: 1 − |2 · 0.625 − 1| = 0.75.
    assert!((sweep - 0.75).abs() < 1e-9, "{sweep}");
}

/// The bound around a change at frame `f` (web-audio-kit's no-click measure, tests/no_click.rs).
fn around(out: &[f32], f: usize, glide: usize) -> (f32, f32) {
    let own = largest_jump(out, f - 3000, f - 100).max(largest_jump(
        out,
        f + 3 * glide,
        f + 3 * glide + 3000,
    ));
    let peak = out[2 * (f - 3000)..2 * (f + 3 * glide + 3000)]
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    (
        largest_jump(out, f - 64, f + 2 * glide + 64),
        own + 2.0 * peak / glide as f32,
    )
}

#[test]
fn adding_engaging_switching_and_removing_the_effects_block_make_no_click() {
    let limits = Limits::DEFAULT;
    let (tone, gain, fx) = (
        limits.first(Kind::Tone),
        limits.first(Kind::Gain),
        limits.first(Kind::Fx),
    );
    let glide = glide_frames(SR) as usize;
    let f = |i: u64| i * 12_000 + 30;
    let mut msgs = vec![
        m(0, tone, Control::Present, 1.0),
        m(0, tone, Control::Freq, 440.0),
        m(0, tone, Control::Level, 0.5),
        m(0, gain, Control::Present, 1.0),
        m(0, gain, Control::InA, tone as f64),
        m(0, 0, Control::InA, gain as f64),
        // Added between the gain and the output, as the host's Rig adds it: it starts from its input.
        m(f(2), fx, Control::Present, 1.0),
        m(f(2), fx, Control::InA, gain as f64),
        m(f(2), 0, Control::InA, fx as f64),
        m(f(3), fx, Control::Engage, 1.0),
        m(f(4), fx, Control::Beats, 0.25),
        m(f(5), 0, Control::Tempo, 131.0),
        m(f(6), fx, Control::Effect, 1.0),
        m(f(7), fx, Control::Amount, 1.0),
        m(f(8), fx, Control::Effect, 2.0),
        m(f(9), fx, Control::Beats, 2.0),
        m(f(10), fx, Control::On, 0.0),
        m(f(11), fx, Control::On, 1.0),
        m(f(12), fx, Control::Effect, 0.0),
        // Removed as the Rig removes it: off, then one glide later wired round and taken out.
        m(f(14), fx, Control::On, 0.0),
        m(f(14) + glide as u64, 0, Control::InA, gain as f64),
        m(f(14) + glide as u64, fx, Control::Present, 0.0),
        // Added again 2 s later: its old repeats are gone (it rang out unheard while removed).
        m(f(22), fx, Control::Present, 1.0),
        m(f(22), fx, Control::InA, gain as f64),
        m(f(22), 0, Control::InA, fx as f64),
    ];
    let mut e = Engine::new(SR, limits).unwrap();
    for msg in msgs.drain(..) {
        assert!(e.send(msg));
    }
    let mut out = Vec::new();
    e.render_into(f(26) as usize, &mut out);
    assert_eq!(e.refused(), 0);
    let mut worst: f32 = 0.0;
    for i in [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 22] {
        let at = f(i) as usize;
        let (jump, bound) = around(&out, at, glide);
        println!("frame {at:>6}: largest jump {jump:.5}, bound {bound:.5}");
        assert!(jump <= bound, "a click at frame {at}: {jump} > {bound}");
        worst = worst.max(jump / bound);
    }
    println!("largest jump as a share of its bound: {worst:.3}");
    // Back in, not engaged: the plain tone through the gain, bit for bit, from the start of its fade-in.
    let (dry, _) = render(None, &[], f(26) as usize);
    assert!(same(
        &out[2 * f(22) as usize..],
        &dry[2 * f(22) as usize..],
        0
    ));
}
