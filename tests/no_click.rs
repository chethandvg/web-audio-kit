// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:NO-CLICK: adding, removing and switching off blocks while a tone
//! plays makes no jump between samples larger than the sound's own largest
//! step plus what a straight 5 ms crossfade can add (2 · peak / glide frames).
//! The jump is measured from 64 frames before each message, across its frame.
//! A hard cut, and a block that starts from both inputs where its reader heard
//! one, which the same measure must catch, are many times larger.

mod support;

use signal_core::SplitMix64;
use support::{largest_jump, script};
use web_audio_kit::{Control, Engine, Kind, Limits, Message, glide_frames};

/// The bound around an event at frame `f`, from the sound itself: its largest
/// step in the steady stretches before and after, plus 2 · its peak / the glide.
fn bound(out: &[f32], f: usize, glide: usize) -> (f32, f32) {
    let own = largest_jump(out, f.saturating_sub(3000), f.saturating_sub(100)).max(largest_jump(
        out,
        f + 3 * glide,
        f + 3 * glide + 3000,
    ));
    let peak = out[2 * f.saturating_sub(3000)..2 * (f + 3 * glide + 3000).min(out.len() / 2)]
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    (own, own + 2.0 * peak / glide as f32)
}

/// The largest jump from 64 frames before an event at frame `f` to 64 after its
/// glides, then the sound's own step and the bound (see [`bound`]).
fn around(out: &[f32], f: usize, glide: usize) -> (f32, f32, f32) {
    let (own, limit) = bound(out, f, glide);
    (largest_jump(out, f - 64, f + 2 * glide + 64), own, limit)
}

#[test]
fn adding_removing_and_switching_off_make_no_click() {
    let s = script("no-click.json");
    let (out, e) = s.render(|| 128).unwrap();
    assert_eq!(e.refused(), 0);
    let glide = glide_frames(s.sample_rate) as usize;
    let mut frames: Vec<u64> = s
        .messages
        .iter()
        .map(|m| m.frame)
        .filter(|&f| f > 0)
        .collect();
    frames.dedup();
    let tone_step = 2.0 * 0.5 * (std::f64::consts::PI * 440.0 / 48_000.0).sin();
    println!("tone step {tone_step:.5}, glide {glide} frames");
    for f in frames {
        let f = f as usize;
        let (jump, own, limit) = around(&out, f, glide);
        println!(
            "frame {f:>6}: largest jump {jump:.5}, own step {own:.5}, bound {limit:.5}, ratio {:.3}",
            jump / own.max(1e-9)
        );
        assert!(jump <= limit, "a click at frame {f}: {jump} > {limit}");
    }
}

#[test]
fn without_start_a_block_added_between_two_sounding_inputs_clicks() {
    // The no-click script without its two `start` messages: crossfader 20 and
    // gain 9 then start from input a plus input b while the output heard only
    // input a, so the second tone comes in at once. The measure must flag both.
    let mut s = script("no-click.json");
    let starts: Vec<u64> = s
        .messages
        .iter()
        .filter(|m| m.control == Control::Start)
        .map(|m| m.frame)
        .collect();
    assert_eq!(starts, [192_030, 252_030]);
    s.messages.retain(|m| m.control != Control::Start);
    let (out, e) = s.render(|| 128).unwrap();
    assert_eq!(e.refused(), 0);
    let glide = glide_frames(s.sample_rate) as usize;
    for f in starts {
        let (jump, own, limit) = around(&out, f as usize, glide);
        println!(
            "without start, frame {f}: largest jump {jump:.4}, own step {own:.4}, {:.1} times the bound",
            jump / limit
        );
        assert!(jump > 2.0 * limit, "frame {f}: {jump} is not a click");
    }
}

#[test]
fn a_reader_that_takes_a_block_on_both_ports_hears_it_twice() {
    // The no-click script with what the Rig sent before it cleared the second
    // port: at frame 300430 the output reads crossfader 20 on both ports, so it
    // hears twice the a plus b it heard. The measure must flag it.
    let mut s = script("no-click.json");
    let f = 300_430;
    let cleared = s
        .messages
        .iter_mut()
        .find(|m| m.frame == f && m.block == 0 && m.control == Control::InB)
        .expect("the script clears the output's in_b at 300430");
    assert_eq!(cleared.value, -1.0);
    cleared.value = 20.0;
    let (out, _) = s.render(|| 128).unwrap();
    let glide = glide_frames(s.sample_rate) as usize;
    let (jump, own, limit) = around(&out, f as usize, glide);
    println!(
        "both ports, frame {f}: largest jump {jump:.4}, own step {own:.4}, {:.1} times the bound",
        jump / limit
    );
    assert!(jump > 2.0 * limit, "frame {f}: {jump} is not a click");
}

#[test]
fn start_is_taken_only_in_the_frame_a_block_is_added() {
    let limits = Limits::DEFAULT;
    let gain = limits.first(Kind::Gain);
    let mut e = Engine::new(48_000, limits).unwrap();
    let m = |frame, control, value| Message {
        frame,
        block: gain,
        control,
        value,
    };
    for msg in [
        m(0, Control::Present, 1.0),
        m(0, Control::Start, 0.0),
        m(128, Control::Start, 0.0),
    ] {
        assert!(e.send(msg));
    }
    // The queue refuses a value out of range and a kind without inputs.
    assert!(!e.send(m(0, Control::Start, 4.0)));
    assert!(!e.event(0, limits.first(Kind::Tone), Control::Start.id(), 1.0));
    let mut out = Vec::new();
    e.render_into(256, &mut out);
    assert_eq!(e.refused(), 1);
}

#[test]
fn the_measure_catches_a_hard_cut_and_removal_waits_for_off() {
    let limits = Limits::DEFAULT;
    let tone = limits.first(Kind::Tone);
    let mut e = Engine::new(48_000, limits).unwrap();
    let m = |frame, block, control, value| Message {
        frame,
        block,
        control,
        value,
    };
    for msg in [
        m(0, tone, Control::Present, 1.0),
        m(0, 0, Control::InA, tone as f64),
        // A hard cut: the output stops reading the tone at once.
        m(24_010, 0, Control::InA, -1.0),
        // Removing a block that is on, or still read, is refused.
        m(30_000, tone, Control::Present, 0.0),
    ] {
        assert!(e.send(msg));
    }
    let mut out = Vec::new();
    e.render_into(36_000, &mut out);
    let own = largest_jump(&out, 12_000, 24_000);
    let cut = largest_jump(&out, 24_000, 24_100);
    println!("hard cut: jump {cut:.4} against the tone's own step {own:.4}");
    assert!(cut > 5.0 * (own + 2.0 * 0.5 / 240.0), "{cut}");
    assert_eq!(e.refused(), 1);
    assert!(e.is_present(tone));
}

#[test]
fn random_tones_and_events_make_no_click() {
    let mut rng = SplitMix64::new(42);
    let limits = Limits::DEFAULT;
    let (tone, gain, split, limiter) = (
        limits.first(Kind::Tone),
        limits.first(Kind::Gain),
        limits.first(Kind::Split),
        limits.first(Kind::Limiter),
    );
    let glide = 240;
    let mut worst: f32 = 0.0;
    for _ in 0..12 {
        let hz = rng.uniform(80.0, 4000.0);
        let level = rng.uniform(0.1, 1.0);
        let mut e = Engine::new(48_000, limits).unwrap();
        let m = |frame, block, control, value| Message {
            frame,
            block,
            control,
            value,
        };
        let mut msgs = vec![
            m(0, tone, Control::Present, 1.0),
            m(0, tone, Control::Freq, hz),
            m(0, tone, Control::Level, level),
            m(0, gain, Control::Present, 1.0),
            m(0, gain, Control::InA, tone as f64),
            m(0, 0, Control::InA, gain as f64),
        ];
        // Six events at random frames, each at least 4000 frames after the last.
        let mut f = 8000u64;
        let mut events = Vec::new();
        let mut next = |rng: &mut SplitMix64| {
            f += 4000 + rng.next_u64() % 2000;
            f
        };
        let a = next(&mut rng);
        msgs.extend([
            m(a, split, Control::Present, 1.0),
            m(a, split, Control::InA, tone as f64),
            m(a, gain, Control::InA, split as f64),
        ]);
        let b = next(&mut rng);
        msgs.push(m(b, split, Control::On, 0.0));
        let c = next(&mut rng);
        msgs.extend([
            m(c, limiter, Control::Present, 1.0),
            m(c, limiter, Control::InA, gain as f64),
            m(c, 0, Control::InA, limiter as f64),
        ]);
        let d = next(&mut rng);
        msgs.extend([m(d, split, Control::Present, 0.0)]); // refused: the gain still reads it
        msgs.extend([
            m(d + glide, gain, Control::InA, tone as f64),
            m(d + glide, split, Control::Present, 0.0),
        ]);
        let g = next(&mut rng);
        msgs.push(m(g, tone, Control::On, 0.0));
        let h = next(&mut rng);
        msgs.push(m(h, tone, Control::On, 1.0));
        events.extend([a, b, c, d, g, h]);
        for msg in msgs {
            assert!(e.send(msg));
        }
        let mut out = Vec::new();
        e.render_into((f + 8000) as usize, &mut out);
        assert_eq!(e.refused(), 1);
        for ev in events {
            let (jump, own, limit) = around(&out, ev as usize, glide as usize);
            assert!(
                jump <= limit,
                "{hz:.1} Hz, level {level:.2}, frame {ev}: {jump} > {limit}"
            );
            worst = worst.max(jump / own);
        }
    }
    println!("largest jump over the sound's own step, over 72 random events: {worst:.3}");
}
