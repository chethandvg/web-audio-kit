// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! webaudio:SNAP-EXACT, webaudio:STEPS-EXACT, webaudio:SYNTH-PITCH,
//! webaudio:SYNTH-NO-FALSE-TONES and webaudio:PLAYERS-NO-CLICK: the pads, the
//! drum machine and the synth. Beat frames are checked against whole-number
//! arithmetic, pitches against pitch-math, waves against their ideal
//! band-limited form, and every change against the no-click bound.

mod support;

use signal_core::SplitMix64;
use support::{around, load_kit, script};
use web_audio_kit::{
    Control, Engine, KIT, Kind, Limits, MAX_ENVELOPE_SECONDS, MIN_ENVELOPE_SECONDS, Message,
    PAD_SOUNDS, SEG_SAMPLES, glide_frames, harmonics, table_of,
};

fn at(frame: u64, block: usize, control: Control, value: f64) -> Message {
    Message {
        frame,
        block,
        control,
        value,
    }
}

/// An engine with block `block` added at frame 0, fed into the output, at full level.
fn with(sample_rate: u32, kind: Kind) -> (Engine, usize) {
    let limits = Limits::DEFAULT;
    let block = limits.first(kind);
    let mut e = Engine::new(sample_rate, limits).unwrap();
    for m in [
        at(0, block, Control::Present, 1.0),
        at(0, block, Control::Level, 1.0),
        at(0, 0, Control::InA, block as f64),
    ] {
        assert!(e.send(m));
    }
    (e, block)
}

/// A click: one frame at half scale, then silence.
fn click(e: &mut Engine, block: usize, sound: usize) {
    let rate = f64::from(e.sample_rate());
    assert!(e.load_sound(block, sound, 2, 1, rate) && e.append(block, &[16384, 0]));
}

/// Renders `frames` frames in blocks of random sizes (1 to 128), left channel.
fn render(e: &mut Engine, frames: usize, rng: &mut SplitMix64) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    while out.len() < frames {
        let n = ((rng.next_u64() % 128 + 1) as usize).min(frames - out.len());
        e.render(n);
        out.extend_from_slice(&e.out[0][..n]);
    }
    out
}

/// ⌈num / den⌉ for whole numbers (den > 0).
fn ceil_div(num: i128, den: i128) -> i128 {
    num.div_euclid(den) + i128::from(num.rem_euclid(den) != 0)
}

#[test]
fn a_pad_hit_on_a_snapped_beat_lands_on_the_frame_of_that_beat() {
    let mut rng = SplitMix64::new(11);
    let mut checked = 0;
    // (sample rate, tempo, snap as p / q beats)
    for (sr, bpm, (p, q)) in [
        (48_000u32, 120i128, (1i128, 1i128)),
        (44_100, 124, (1, 4)),
        (44_100, 128, (1, 2)),
        (48_000, 97, (4, 1)),
        (96_000, 174, (1, 4)),
    ] {
        let (mut e, pads) = with(sr, Kind::Pads);
        click(&mut e, pads, 5);
        let snap = p as f64 / q as f64;
        assert!(e.send(at(0, 0, Control::Tempo, bpm as f64)));
        assert!(e.send(at(0, pads, Control::Snap, snap)));
        // Hits at random frames; each must sound on the first frame of the next grid beat:
        // beat k·p/q is at k·p·60·sr / (q·bpm) frames exactly.
        let mut frame = 2000u64;
        let mut want = Vec::new();
        for _ in 0..12 {
            frame += 3000 + rng.next_u64() % 60_000;
            assert!(e.send(at(frame, pads, Control::Hit, 5.0)));
            let (num, den) = (p * 60 * i128::from(sr), q * bpm);
            let mut k = ceil_div(i128::from(frame) * den, num) - 1;
            while ceil_div(k * num, den) < i128::from(frame) {
                k += 1;
            }
            want.push(ceil_div(k * num, den) as usize);
        }
        want.dedup(); // two hits snapped to one beat are one hit
        let out = render(&mut e, frame as usize + 400_000, &mut rng);
        let got: Vec<usize> = (0..out.len()).filter(|&i| out[i] != 0.0).collect();
        assert_eq!(got, want, "{sr} Hz, {bpm} BPM, snap {snap}");
        assert!(got.iter().all(|&i| out[i] == 0.5));
        checked += got.len();
    }
    // Snap off: a hit sounds on the frame it lands on. And the place set by `beat` moves the grid.
    let (mut e, pads) = with(48_000, Kind::Pads);
    click(&mut e, pads, 0);
    for m in [
        at(1000, pads, Control::Hit, 0.0),
        at(30_000, 0, Control::Beat, 0.5), // half a beat at 120 BPM: the next whole beat 12000 frames on
        at(30_001, pads, Control::Snap, 1.0),
        at(30_001, pads, Control::Hit, 0.0),
    ] {
        assert!(e.send(m));
    }
    let out = render(&mut e, 60_000, &mut rng);
    let got: Vec<usize> = (0..out.len()).filter(|&i| out[i] != 0.0).collect();
    assert_eq!(got, [1000, 42_000]);
    println!("{} snapped hits on their exact frames", checked + 1);
}

#[test]
fn a_beat_that_arrives_after_its_frame_counts_on_from_that_frame() {
    // A page held up past the frame it named: the place is the same as if the message had landed on time.
    let mut rng = SplitMix64::new(12);
    for late in [1u64, 127, 128, 5_000, 47_999] {
        let (mut on_time, pads) = with(48_000, Kind::Pads);
        let (mut held_up, _) = with(48_000, Kind::Pads);
        for e in [&mut on_time, &mut held_up] {
            click(e, pads, 0);
            assert!(e.send(at(0, 0, Control::Tempo, 124.0)));
            assert!(e.send(at(0, pads, Control::Snap, 1.0)));
        }
        assert!(on_time.send(at(20_000, 0, Control::Beat, 7.25)));
        render(&mut on_time, 20_000 + late as usize, &mut rng);
        render(&mut held_up, 20_000 + late as usize, &mut rng);
        assert!(held_up.send(at(20_000, 0, Control::Beat, 7.25)));
        // the message lands at the start of the next block: from then on both clocks agree
        let mut outs = Vec::new();
        for e in [&mut on_time, &mut held_up] {
            assert!(e.send(at(20_000 + late + 10, pads, Control::Hit, 0.0)));
            render(e, 1, &mut rng);
            outs.push((e.beat(), render(e, 60_000, &mut rng)));
        }
        assert_eq!(outs[0].0, outs[1].0, "{late} frames late: the place");
        let hits = |x: &[f32]| (0..x.len()).filter(|&i| x[i] != 0.0).collect::<Vec<_>>();
        assert_eq!(
            hits(&outs[0].1),
            hits(&outs[1].1),
            "{late} frames late: a snapped hit"
        );
        assert_eq!(hits(&outs[0].1).len(), 1);
    }
    // A frame of 0 means at once: the place is set where the engine is.
    let (mut e, _) = with(48_000, Kind::Pads);
    render(&mut e, 30_000, &mut rng);
    assert!(e.send(at(0, 0, Control::Beat, 3.0)));
    render(&mut e, 1, &mut rng);
    assert!(
        (e.beat() - (3.0 + 1.0 / 24_000.0)).abs() < 1e-12,
        "{}",
        e.beat()
    );
}

#[test]
fn drum_steps_with_swing_land_on_their_frames() {
    let mut rng = SplitMix64::new(5);
    let (sr, bpm) = (44_100i128, 124i128);
    for (sw_num, sw_den) in [(0i128, 1i128), (1, 2), (3, 4), (1, 1)] {
        let (mut e, drums) = with(sr as u32, Kind::Drums);
        click(&mut e, drums, 0);
        let swing = sw_num as f64 / sw_den as f64;
        for m in [
            at(0, 0, Control::Tempo, bpm as f64),
            at(0, drums, Control::Steps1, 65_535.0),
            at(0, drums, Control::Swing, swing),
        ] {
            assert!(e.send(m));
        }
        let frames = 4 * 44_100;
        let out = render(&mut e, frames, &mut rng);
        let got: Vec<usize> = (0..frames).filter(|&i| out[i] != 0.0).collect();
        // Step k at beat k/4 + (odd k: swing/12): frames ⌈(3k·den + 4·[k odd]·num) · 60·sr / (12·den·bpm)⌉.
        let want: Vec<usize> = (0..)
            .map(|k: i128| {
                let beat_num = 3 * k * sw_den + if k % 2 == 1 { sw_num } else { 0 };
                ceil_div(beat_num * 60 * sr, 12 * sw_den * bpm) as usize
            })
            .take_while(|&f| f < frames)
            .collect();
        assert_eq!(got, want, "swing {swing}");
        // On the beat full, between 0.8 of it (the first, on frame 0, sounds as the block fades in).
        assert!(
            got.iter()
                .enumerate()
                .skip(1)
                .all(|(k, &f)| out[f] == if k % 4 == 0 { 0.5 } else { 0.4 })
        );
    }
    // Fill plays row 2 on every step; a mute silences its row; the reading names the step.
    let (mut e, drums) = with(48_000, Kind::Drums);
    click(&mut e, drums, 1);
    click(&mut e, drums, 2);
    for m in [
        at(0, drums, Control::Steps3, 1.0), // row 3 on step 1 only
        at(0, drums, Control::Mute, 4.0),   // and muted
        at(0, drums, Control::Fill, 1.0),
    ] {
        assert!(e.send(m));
    }
    let out = render(&mut e, 48_000, &mut rng);
    let got: Vec<usize> = (0..48_000).filter(|&i| out[i] != 0.0).collect();
    assert_eq!(got, (0..8).map(|k| k * 6000).collect::<Vec<_>>());
    let mut r = vec![0.0; e.reading_len()];
    e.readings(&mut r);
    assert_eq!(r[1 + web_audio_kit::READING_STRIDE * drums + 3], 7.0);
    assert_eq!(
        r[1 + 3],
        2.0,
        "the output's reading is the desk's place in beats"
    );
}

/// The frequency of the sine in `x` (from frame `from` on), from its rising zero crossings.
fn measured_hz(x: &[f32], from: usize, sr: f64) -> f64 {
    let ups: Vec<f64> = (from + 1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| {
            let (a, b) = (f64::from(x[i - 1]), f64::from(x[i]));
            (i - 1) as f64 + a / (a - b)
        })
        .collect();
    (ups.len() - 1) as f64 * sr / (ups[ups.len() - 1] - ups[0])
}

#[test]
fn the_synth_plays_every_key_within_a_tenth_of_a_cent() {
    let mut rng = SplitMix64::new(3);
    let sr = 48_000u32;
    let mut worst: f64 = 0.0;
    for key in 0..=127 {
        let hz = pitch_math::midi_to_hz(f64::from(key)).unwrap();
        let (mut e, synth) = with(sr, Kind::Synth);
        for m in [
            at(0, synth, Control::Wave, 0.0),
            at(0, synth, Control::Sustain, 1.0),
            at(0, synth, Control::NoteOn, hz),
        ] {
            assert!(e.send(m));
        }
        let seconds = if key < 24 { 3 } else { 1 };
        let out = render(&mut e, seconds * sr as usize, &mut rng);
        let cents = 1200.0 * (measured_hz(&out, 4800, f64::from(sr)) / hz).log2();
        worst = worst.max(cents.abs());
        assert!(
            cents.abs() < 0.1,
            "key {key} ({hz:.3} Hz): {cents:.4} cents"
        );
    }
    println!("every key 0 to 127 at 48 kHz: within {worst:.6} cents of pitch-math");
}

#[test]
fn the_waves_hold_no_false_tone_louder_than_90_db_under_their_fundamental() {
    // A false tone is sound at a frequency that is no harmonic of the note: a harmonic above the
    // Nyquist limit folded back, or an image of the table's interpolation. The note is chosen so that
    // a whole number P of its periods fills the window of W = 2^16 frames (P odd): every harmonic then
    // falls on bin k·P of the window's spectrum, and what folds back falls between them (the first fold
    // is |m·P - W|, never a multiple of P). So the energy outside the harmonics' bins is the false tones'.
    const W: usize = 1 << 16;
    let mut rng = SplitMix64::new(9);
    let mut planner = rustfft::FftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(W);
    let mut worst = f64::NEG_INFINITY;
    let mut table = String::new();
    for sr in [44_100u32, 48_000] {
        let srf = f64::from(sr);
        // From 27.5 Hz (the piano's lowest A) to about 12.5 kHz (the highest MIDI key), every octave.
        for target in [
            27.5, 39.0, 55.0, 79.0, 110.0, 160.0, 220.0, 320.0, 440.0, 640.0, 880.0, 1280.0,
            1760.0, 2560.0, 3520.0, 5000.0, 7040.0, 10_000.0, 12_543.0,
        ] {
            let p = ((target * W as f64 / srf) as usize) | 1;
            let hz = p as f64 * srf / W as f64;
            for (wave, name) in WAVE.iter().enumerate().skip(1) {
                let (mut e, synth) = with(sr, Kind::Synth);
                for m in [
                    at(0, synth, Control::Wave, wave as f64),
                    at(0, synth, Control::Sustain, 1.0),
                    at(0, synth, Control::NoteOn, hz),
                ] {
                    assert!(e.send(m));
                }
                let out = render(&mut e, 4096 + W, &mut rng);
                let mut x: Vec<rustfft::num_complex::Complex<f64>> =
                    out[4096..].iter().map(|&v| f64::from(v).into()).collect();
                fft.process(&mut x);
                let power = |b: usize| x[b].norm_sqr();
                let total: f64 = (0..W).map(power).sum();
                let harmonics: f64 = (0..=W / 2 / p)
                    .map(|k| {
                        if k == 0 {
                            power(0)
                        } else {
                            power(k * p) + power(W - k * p)
                        }
                    })
                    .sum();
                let fundamental = power(p) + power(W - p);
                let db = 10.0 * ((total - harmonics).max(1e-300) / fundamental).log10();
                worst = worst.max(db);
                assert!(
                    db < -90.0,
                    "{name} at {hz:.2} Hz, {sr} Hz: false tones at {db:.1} dB"
                );
                if wave == 1 {
                    table += &format!(" {hz:.0}:{db:.0}");
                }
            }
            // No harmonic in the note's table lies at or above the Nyquist limit.
            assert!(harmonics(table_of(hz), srf) as f64 * hz < srf / 2.0);
        }
    }
    println!("false tones (energy off the harmonics), saw, Hz:dB:{table}");
    println!(
        "worst over saw, square and triangle, 27.5 Hz to 12.5 kHz at 44.1 and 48 kHz: {worst:.1} dB under the fundamental"
    );
}

const WAVE: [&str; 4] = ["sine", "saw", "square", "triangle"];

#[test]
fn the_players_make_no_click_when_added_switched_removed_or_played() {
    let sr = 48_000;
    let glide = glide_frames(sr) as usize;
    let limits = Limits::DEFAULT;
    let (pads, drums, synth) = (
        limits.first(Kind::Pads),
        limits.first(Kind::Drums),
        limits.first(Kind::Synth),
    );
    let gain = limits.first(Kind::Gain);
    let mut e = Engine::new(sr, limits).unwrap();
    // A hit's own attack is its sound's (each built-in sound rises over its first millisecond); what must
    // not click is everything around it. So the pads hold a soft tone (440 Hz, rising over 10 ms, 1 s),
    // whose second hit fades the first out; the drums the Kick and the Tom, on steps away from the events.
    let s = |e: &mut Engine, f, b, c, v| assert!(e.send(at(f, b, c, v)));
    for block in [pads, drums, synth] {
        s(&mut e, 0, block, Control::Present, 1.0);
    }
    for (block, sound, kit) in [(drums, 0, 0), (drums, 1, 4)] {
        load_kit(&mut e, block, sound, kit).unwrap();
    }
    let soft: Vec<i16> = (0..48_000)
        .map(|i| {
            (12_000.0
                * (i as f64 / 480.0).min(1.0)
                * (std::f64::consts::TAU * 440.0 * i as f64 / 48_000.0).sin()) as i16
        })
        .collect();
    assert!(
        e.load_sound(pads, 0, soft.len(), 1, 48_000.0)
            && soft.chunks(SEG_SAMPLES).all(|c| e.append(pads, c))
    );
    s(&mut e, 0, pads, Control::Hit, 0.0);
    // The three summed by two gains into the output.
    for (f, b, c, v) in [
        (0, gain, Control::Present, 1.0),
        (0, gain, Control::InA, pads as f64),
        (0, gain, Control::InB, drums as f64),
        (0, gain + 1, Control::Present, 1.0),
        (0, gain + 1, Control::InA, gain as f64),
        (0, gain + 1, Control::InB, synth as f64),
        (0, 0, Control::InA, (gain + 1) as f64),
        (0, drums, Control::Steps1, 0x0101 as f64),
        (0, drums, Control::Steps2, 0x1010 as f64),
        (0, synth, Control::Wave, 3.0),
        (0, synth, Control::Sustain, 0.8),
    ] {
        s(&mut e, f, b, c, v);
    }
    // Events, each in a steady stretch and half a drum step (3000 frames) from the steps: a pad hit then switched off and on, notes started and let go,
    // a wave switch, a large cutoff move, a ninth note taking the oldest one's place, the drums switched
    // off and on, and every block removed while it sounds.
    let events: Vec<(u64, usize, Control, f64)> = vec![
        (27000, pads, Control::Hit, 0.0), // a second hit while the first sounds: the first fades out
        (39000, pads, Control::On, 0.0),
        (51000, pads, Control::On, 1.0),
        (63000, synth, Control::NoteOn, 220.0),
        (75000, synth, Control::NoteOn, 277.18),
        (87000, synth, Control::Wave, 1.0),
        (99000, synth, Control::Filter, -0.6),
        (111000, synth, Control::NoteOff, 220.0),
        (123000, drums, Control::On, 0.0),
        (135000, drums, Control::On, 1.0),
        (147000, synth, Control::On, 0.0),
        (159000, synth, Control::On, 1.0),
        (171000, synth, Control::NoteOff, 0.0),
    ];
    for &(f, b, c, v) in &events {
        s(&mut e, f, b, c, v);
    }
    let mut notes: Vec<u64> = Vec::new();
    for i in 0..9 {
        let f = 195_000 + i * 6000;
        s(
            &mut e,
            f,
            synth,
            Control::NoteOn,
            110.0 * (1.0 + i as f64 / 9.0),
        );
        notes.push(f);
    }
    // Removal while sounding: off, one glide later its reader lets go, then it goes.
    let gone = 261_000u64;
    for (b, port, from) in [
        (pads, Control::InA, gain),
        (drums, Control::InB, gain),
        (synth, Control::InB, gain + 1),
    ] {
        s(&mut e, gone, b, Control::On, 0.0);
        s(&mut e, gone + glide as u64, from, port, -1.0);
        s(&mut e, gone + glide as u64, b, Control::Present, 0.0);
    }
    let mut out = Vec::new();
    e.render_into(300_000, &mut out);
    assert_eq!(e.refused(), 0);
    let mut worst: f32 = 0.0;
    for f in events.iter().map(|ev| ev.0).chain(notes).chain([gone]) {
        let (jump, own, limit) = around(&out, f as usize, glide);
        assert!(
            jump <= limit,
            "a click at frame {f}: {jump} > {limit} (own step {own})"
        );
        worst = worst.max(jump / limit);
    }
    println!(
        "{} events: the largest jump is {:.3} of the no-click bound",
        events.len() + 10,
        worst
    );
}

#[test]
fn a_player_switched_off_is_exactly_silent_and_its_voices_stop() {
    for kind in [Kind::Pads, Kind::Drums, Kind::Synth] {
        let (mut e, b) = with(48_000, kind);
        if kind == Kind::Synth {
            assert!(e.send(at(0, b, Control::NoteOn, 330.0)));
        } else {
            load_kit(&mut e, b, 0, 14).unwrap(); // the Crash: 1.5 s long
            let (c, v) = if kind == Kind::Pads {
                (Control::Hit, 0.0)
            } else {
                (Control::Steps1, 1.0)
            };
            assert!(e.send(at(0, b, c, v)));
        }
        assert!(e.send(at(12_000, b, Control::On, 0.0)));
        let mut out = Vec::new();
        e.render_into(40_000, &mut out);
        assert!(out[..24_000].iter().any(|&v| v != 0.0), "{kind:?} sounded");
        assert!(
            out[2 * 12_240..].iter().all(|&v| v == 0.0),
            "{kind:?} silent once off"
        );
        // On again: the old voices are gone (a pad's crash does not come back); the drums play on the clock.
        assert!(e.send(at(e.frame(), b, Control::On, 1.0)));
        out.clear();
        e.render_into(2000, &mut out);
        if kind != Kind::Drums {
            assert!(
                out.iter().all(|&v| v == 0.0),
                "{kind:?}: nothing left to sound"
            );
        }
    }
}

#[test]
fn sounds_load_only_at_the_engine_rate_and_while_quiet() {
    let (mut e, pads) = with(48_000, Kind::Pads);
    assert!(!e.load_sound(pads, 0, 100, 1, 44_100.0), "another rate");
    assert!(!e.load_sound(pads, 32, 100, 1, 48_000.0), "no sound 33");
    assert!(
        !e.load_sound(1, 0, 100, 1, 48_000.0),
        "a deck has no sounds"
    );
    assert!(!e.load(pads, 100, 1, 48_000.0), "pads hold no track");
    load_kit(&mut e, pads, 3, 7).unwrap();
    assert_eq!(e.channels(pads), 1);
    assert!(e.send(at(0, pads, Control::Hit, 3.0)));
    e.render(128);
    assert!(
        !e.load_sound(pads, 3, 100, 1, 48_000.0),
        "refused while it plays"
    );
    assert!(
        e.load_sound(pads, 4, 2 * SEG_SAMPLES, 2, 48_000.0),
        "another sound may load"
    );
    assert_eq!(e.channels(pads), 2);
    assert_eq!(KIT.len(), 16);
}

#[test]
fn the_players_script_makes_no_click_at_any_message() {
    let s = script("beats.json");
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
    let mut worst: f32 = 0.0;
    for &f in &frames {
        let (jump, own, limit) = around(&out, f as usize, glide);
        assert!(
            jump <= limit,
            "a click at frame {f}: {jump} > {limit} (own step {own})"
        );
        worst = worst.max(jump / limit);
    }
    println!(
        "beats.json: {} message frames, the largest jump {:.3} of the bound",
        frames.len(),
        worst
    );
}

#[test]
fn the_synths_envelope_controls_make_no_click_when_moved_while_a_note_sounds() {
    // A sine note of 480 Hz: 100 frames a period at 48 kHz, so from its start a peak falls on every
    // frame 25 + 100·k. Each control is moved by its largest step at a peak, in the stage it shapes.
    let sr = 48_000;
    let glide = glide_frames(sr) as usize;
    let (lo, hi) = (MIN_ENVELOPE_SECONDS, MAX_ENVELOPE_SECONDS);
    // (what, attack, decay, sustain and release at the start, the note let go at this frame (0: held),
    // the frame of the move, the control, its new value)
    let cases = [
        (
            "Sustain 0 to 0.6 while held",
            [lo, lo, 0.0, 0.3],
            0,
            24_025,
            Control::Sustain,
            0.6,
        ),
        (
            "Sustain 1 to 0.6 (its default) while held",
            [lo, lo, 1.0, 0.3],
            0,
            24_025,
            Control::Sustain,
            0.6,
        ),
        (
            "Sustain 0.6 to 0.7 (a big key step) while held",
            [lo, lo, 0.6, 0.3],
            0,
            24_025,
            Control::Sustain,
            0.7,
        ),
        (
            "Sustain 1 to 0 during a 4 s decay",
            [lo, hi, 1.0, 0.3],
            0,
            24_025,
            Control::Sustain,
            0.0,
        ),
        (
            "Attack 4 s to 5 ms during the attack",
            [hi, 0.3, 0.6, 0.3],
            0,
            48_025,
            Control::Attack,
            lo,
        ),
        (
            "Attack 0.5 s to 4 s during the attack",
            [0.5, 0.3, 0.6, 0.3],
            0,
            12_025,
            Control::Attack,
            hi,
        ),
        (
            "Decay 4 s to 5 ms during the decay",
            [lo, hi, 0.0, 0.3],
            0,
            24_025,
            Control::Decay,
            lo,
        ),
        (
            "Decay 0.5 s to 4 s during the decay",
            [lo, 0.5, 0.0, 0.3],
            0,
            6_225,
            Control::Decay,
            hi,
        ),
        (
            "Release 4 s to 5 ms during the release",
            [lo, lo, 1.0, hi],
            4_800,
            52_825,
            Control::Release,
            lo,
        ),
        (
            "Release 0.5 s to 4 s during the release",
            [lo, lo, 1.0, 0.5],
            4_800,
            10_825,
            Control::Release,
            hi,
        ),
    ];
    let mut worst: f32 = 0.0;
    for (what, [a, d, s, r], off, f, control, value) in cases {
        let (mut e, synth) = with(sr, Kind::Synth);
        for m in [
            at(0, synth, Control::Wave, 0.0),
            at(0, synth, Control::Attack, a),
            at(0, synth, Control::Decay, d),
            at(0, synth, Control::Sustain, s),
            at(0, synth, Control::Release, r),
            at(0, synth, Control::NoteOn, 480.0),
            at(f, synth, control, value),
        ] {
            assert!(e.send(m));
        }
        if off > 0 {
            assert!(e.send(at(off, synth, Control::NoteOff, 480.0)));
        }
        let mut out = Vec::new();
        e.render_into(f as usize + 8000, &mut out);
        let (jump, own, limit) = around(&out, f as usize, glide);
        assert!(
            jump <= limit,
            "{what}: a click, {jump} > {limit} (own step {own})"
        );
        worst = worst.max(jump / limit);
    }
    println!(
        "{} envelope moves while a note sounds: the largest jump is {worst:.3} of the no-click bound",
        cases.len()
    );
}

#[test]
fn a_small_line_up_of_the_desks_place_plays_every_step_once() {
    // 48 kHz at 120 BPM: beat x falls on frame 24 000·x and step k on frame 6000·k. The desk is lined up
    // by d beats, back or forward, 10 frames after or before step 4 (frame 24 000), as the page does
    // when the desk drifts from the deck it follows. Steps 2 to 6 must each play once: the step whose
    // frame has not come keeps its number and takes its new frame (at once if that has passed).
    let mut rng = SplitMix64::new(21);
    let mut checked = 0;
    for d in [0.001, 0.002, 0.004, 0.005, 0.01] {
        let moved = (d * 24_000.0_f64).round() as i64;
        for (offset, sign) in [(10i64, -1i64), (-10, 1), (10, 1), (-10, -1)] {
            let (mut e, drums) = with(48_000, Kind::Drums);
            click(&mut e, drums, 0);
            let f = 24_000 + offset;
            let beat = f as f64 / 24_000.0 + sign as f64 * d;
            for m in [
                at(0, drums, Control::Steps1, 65_535.0),
                at(f as u64, 0, Control::Beat, beat),
            ] {
                assert!(e.send(m));
            }
            let out = render(&mut e, 48_000, &mut rng);
            let got: Vec<i64> = (12_000..41_000)
                .filter(|&i| out[i] != 0.0)
                .map(|i| i as i64)
                .collect();
            let want: Vec<i64> = (2..=6)
                .map(|k| {
                    if 6000 * k < f {
                        6000 * k
                    } else {
                        (6000 * k - sign * moved).max(f)
                    }
                })
                .collect();
            let dir = if sign < 0 { "back" } else { "forward" };
            assert_eq!(got, want, "{d} beat {dir}, {offset} frames from step 4");
            checked += 1;
        }
    }
    println!("{checked} small line-ups: every step played once, on its frame");
}

#[test]
fn a_pad_hit_with_every_voice_busy_cuts_no_voice_dead() {
    // Sound 1 a 100 Hz tone of 2 s, sounds 2 to 32 two seconds of silence: all 32 are hit at once, so 32
    // voices play. A second hit of sound 7 then needs a voice while its first fades out: none is cut.
    let sr = 48_000;
    let glide = glide_frames(sr) as usize;
    let (mut e, pads) = with(sr, Kind::Pads);
    let tone: Vec<i16> = (0..96_000)
        .map(|i| {
            (8000.0
                * (i as f64 / 480.0).min(1.0)
                * (std::f64::consts::TAU * 100.0 * i as f64 / 48_000.0).sin()) as i16
        })
        .collect();
    let quiet = vec![0i16; 96_000];
    for sound in 0..PAD_SOUNDS {
        let pcm = if sound == 0 { &tone } else { &quiet };
        assert!(
            e.load_sound(pads, sound, pcm.len(), 1, 48_000.0)
                && pcm.chunks(SEG_SAMPLES).all(|c| e.append(pads, c))
        );
    }
    for sound in 0..PAD_SOUNDS {
        assert!(e.send(at(0, pads, Control::Hit, sound as f64)));
    }
    assert!(e.send(at(29_880, pads, Control::Hit, 6.0))); // at a peak of the tone
    let mut out = Vec::new();
    e.render_into(40_000, &mut out);
    let (jump, own, limit) = around(&out, 29_880, glide);
    assert!(jump <= limit, "a click: {jump} > {limit} (own step {own})");
    println!(
        "a hit with 32 voices busy: the largest jump is {:.3} of the bound",
        jump / limit
    );
}
