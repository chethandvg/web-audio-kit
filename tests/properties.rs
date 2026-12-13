// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Property tests with seeded random numbers: webaudio:ROBUST (random
//! messages never break the engine, and the sound does not depend on the block
//! size), webaudio:DECK-POSITION and webaudio:DECK-SOUND (the deck keeps
//! mixing-core's exact place and plays what mixing-core's `play` plays), webaudio:MASTER-ROWS
//! (the master rows the recording tap reads).

use signal_core::SplitMix64;
use web_audio_kit::{
    Control, Engine, Kind, Limits, Message, OUTPUTS, TrackInput, kit_sound, test_material, to_pcm,
};

const SR: u32 = 48_000;

fn small() -> Limits {
    Limits {
        decks: 2,
        tones: 2,
        gains: 3,
        splits: 2,
        crossfaders: 1,
        limiters: 1,
        filters: 1,
        pads: 1,
        drums: 1,
        synths: 1,
        fx: 1,
        // The looper's random messages are in tests/looper.rs, so these runs stay as they were.
        loopers: 0,
        track_samples: 1 << 20,
        sound_samples: 1 << 17,
        loop_samples: 0,
    }
}

/// A random message: mostly valid values for the block's kind, sometimes not.
fn random_message(rng: &mut SplitMix64, limits: &Limits, frames: u64) -> Message {
    let blocks = limits.blocks();
    let block = (rng.next_u64() % blocks as u64) as usize;
    let kind = limits.kind_of(block).unwrap();
    let controls: Vec<Control> = Control::ALL
        .into_iter()
        .filter(|c| c.applies_to(kind))
        .collect();
    let control = controls[(rng.next_u64() % controls.len() as u64) as usize];
    let s = control.spec();
    let value = match control {
        Control::InA | Control::InB => (rng.next_u64() % (blocks as u64 + 1)) as f64 - 1.0,
        Control::Seek => rng.uniform(0.0, 60_000.0),
        Control::Shift => rng.uniform(-60_000.0, 60_000.0),
        Control::LoopIn | Control::LoopOut => rng.uniform(0.0, 60_000.0),
        Control::Present | Control::On | Control::Play => (rng.next_u64() % 4).min(1) as f64,
        _ if s.whole => (s.min + (rng.next_u64() % (s.max - s.min + 1.0) as u64) as f64).min(s.max),
        _ => rng.uniform(s.min, s.max),
    };
    Message {
        frame: rng.next_u64() % frames,
        block,
        control,
        value,
    }
}

fn engine_with_tracks(limits: Limits, messages: &[Message]) -> Engine {
    let pcm = to_pcm(&test_material(f64::from(SR), SR as usize));
    let first = limits.first(Kind::Deck);
    let tracks: Vec<TrackInput> = (0..limits.decks)
        .map(|k| TrackInput {
            block: first + k,
            pcm: &pcm,
            channels: 2,
            sample_rate: [48_000.0, 44_100.0][k % 2],
        })
        .collect();
    let mut e = Engine::with_script(SR, limits, &tracks, messages).unwrap();
    // The pads and the drum machine hold the first four built-in sounds.
    for kind in [Kind::Pads, Kind::Drums] {
        for k in 0..limits.count(kind).min(1) * 4 {
            let pcm = to_pcm(&kit_sound(k, SR).unwrap());
            let block = limits.first(kind);
            assert!(e.load_sound(block, k, pcm.len(), 1, f64::from(SR)) && e.append(block, &pcm));
        }
    }
    e
}

fn render(e: &mut Engine, frames: usize, sizes: impl FnMut() -> usize) -> Vec<f32> {
    render_channels(e, frames, 2, sizes)
}

/// The first `channels` channels of the output (2: the main output; [`OUTPUTS`]: the headphones too), frame by frame.
fn render_channels(
    e: &mut Engine,
    frames: usize,
    channels: usize,
    mut sizes: impl FnMut() -> usize,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(channels * frames);
    while out.len() < channels * frames {
        let n = sizes().min(frames - out.len() / channels);
        e.render(n);
        for i in 0..n {
            out.extend(e.out[..channels].iter().map(|c| c[i]));
        }
    }
    out
}

#[test]
fn random_messages_never_break_the_engine() {
    let limits = small();
    let mut rng = SplitMix64::new(2026);
    let frames = 24_000;
    let mut refused = 0;
    let mut sent = 0;
    let (mut worst, mut differ, mut compared) = (0.0f32, 0, 0);
    for run in 0..60 {
        let msgs: Vec<Message> = (0..300)
            .map(|_| random_message(&mut rng, &limits, frames as u64))
            .collect();
        let mut a = engine_with_tracks(limits, &[]);
        let mut b = engine_with_tracks(limits, &[]);
        // The queue holds at most 1024 messages; every message is sent to both engines.
        let queued: Vec<bool> = msgs.iter().map(|&m| a.send(m)).collect();
        for (m, q) in msgs.iter().zip(&queued) {
            assert_eq!(b.send(*m), *q);
        }
        sent += queued.iter().filter(|&&q| q).count();
        let x = render_channels(&mut a, frames, OUTPUTS, || 128);
        let y = render_channels(&mut b, frames, OUTPUTS, || {
            (rng.next_u64() % 128 + 1) as usize
        });
        assert!(
            x.iter().all(|v| v.is_finite() && v.abs() <= 1.0),
            "run {run}"
        );
        assert!(
            y.iter().all(|v| v.is_finite() && v.abs() <= 1.0),
            "run {run}"
        );
        // The same sound in any block size, bit for bit: a deck reads through its
        // own Playhead (mixing-core's render_offset), its loops wrap and its
        // Keep key stage changes state on exact frames.
        for (p, q) in x.iter().zip(&y) {
            worst = worst.max((p - q).abs());
            differ += usize::from(p.to_bits() != q.to_bits());
        }
        compared += x.len();
        assert_eq!(a.refused(), b.refused());
        refused += a.refused();
        // The render order puts every present block after the blocks it reads.
        let order: Vec<usize> = a.order().collect();
        for (k, &blk) in order.iter().enumerate() {
            for i in a.inputs(blk).into_iter().flatten() {
                assert!(
                    order[..k].contains(&i),
                    "run {run}: block {blk} before its input {i}"
                );
            }
        }
        assert_eq!(
            order.len(),
            (0..limits.blocks()).filter(|&i| a.is_present(i)).count()
        );
    }
    println!("{sent} messages queued, {refused} refused when applied");
    println!(
        "random block sizes against 128: {differ} of {compared} samples differ, by at most {worst:e}"
    );
    assert_eq!((differ, worst), (0, 0.0));
    assert!(refused > 0 && (refused as usize) < sent);
}

#[test]
fn the_deck_keeps_mixing_cores_exact_place() {
    let mut rng = SplitMix64::new(5);
    let limits = small();
    let deck = limits.first(Kind::Deck);
    for _ in 0..40 {
        let m = |frame, control, value| Message {
            frame,
            block: deck,
            control,
            value,
        };
        let mut msgs = vec![m(0, Control::Present, 1.0), m(0, Control::Play, 1.0)];
        let (mut rates, mut lens) = (vec![1.0], vec![]);
        let mut at = 0u64;
        for _ in 0..6 {
            let len = rng.next_u64() % 20_000 + 1;
            at += len;
            lens.push(len);
            let r = if rng.next_u64() % 3 == 0 {
                -rng.uniform(0.0, 4.0)
            } else {
                rng.uniform(0.0, 4.0)
            };
            rates.push(r);
            msgs.push(m(at, Control::Rate, r));
        }
        let tail = rng.next_u64() % 5000 + 1;
        lens.push(tail);
        let mut e = engine_with_tracks(limits, &msgs);
        render(&mut e, (at + tail) as usize, || {
            (rng.next_u64() % 128 + 1) as usize
        });
        let (w, f) = mixing_core::position_after(0.0, &rates, &lens).unwrap();
        assert_eq!(
            e.position(deck).unwrap().to_bits(),
            (w as f64 + f).to_bits(),
            "{rates:?} {lens:?}"
        );
    }
}

#[test]
fn the_deck_plays_what_mixing_core_plays() {
    let mut rng = SplitMix64::new(11);
    let limits = small();
    let deck = limits.first(Kind::Deck);
    let stereo = to_pcm(&test_material(f64::from(SR), SR as usize));
    let mono: Vec<i16> = stereo.iter().step_by(2).copied().collect();
    let mut worst = 0.0f64;
    for (pcm, ch) in [(&stereo, 2), (&mono, 1)] {
        let track: Vec<f64> = pcm.iter().map(|&v| f64::from(v) / 32768.0).collect();
        for interp in [0.0, 1.0] {
            for _ in 0..8 {
                let start = rng.uniform(1000.0, 40_000.0);
                let rate = rng.uniform(-3.0, 3.0);
                let m = |block, control, value| Message {
                    frame: 0,
                    block,
                    control,
                    value,
                };
                let msgs = [
                    m(deck, Control::Present, 1.0),
                    m(deck, Control::Seek, start),
                    m(deck, Control::Rate, rate),
                    m(deck, Control::Interp, interp),
                    m(deck, Control::Play, 1.0),
                    m(0, Control::InA, deck as f64),
                ];
                let input = TrackInput {
                    block: deck,
                    pcm,
                    channels: ch,
                    sample_rate: f64::from(SR),
                };
                let mut e = Engine::with_script(SR, limits, &[input], &msgs).unwrap();
                let frames = 6000;
                let got = render(&mut e, frames, || (rng.next_u64() % 128 + 1) as usize);
                let name = if interp == 0.0 { "linear" } else { "cubic" };
                let want = mixing_core::play(&track, ch, start, rate, frames, name).unwrap();
                // After the deck's 5 ms fade-in (240 frames), the output is
                // mixing-core's, as f32; a mono track goes to both channels.
                for i in 240..frames {
                    for c in 0..2 {
                        let (g, w) = (got[2 * i + c], want[ch * i + c.min(ch - 1)]);
                        let d = (f64::from(g) - w).abs();
                        worst = worst.max(d);
                        assert!(
                            d <= 1e-6,
                            "{ch} channels, {name}, start {start}, rate {rate}, frame {i}: {g} against {w}"
                        );
                    }
                }
            }
        }
    }
    println!("largest difference from mixing_core::play: {worst:e}");
}

/// The output's master rows and its main channels, frame by frame, each interleaved stereo.
fn render_master(
    e: &mut Engine,
    frames: usize,
    mut sizes: impl FnMut() -> usize,
) -> (Vec<f32>, Vec<f32>) {
    let (mut master, mut main) = (
        Vec::with_capacity(2 * frames),
        Vec::with_capacity(2 * frames),
    );
    while master.len() < 2 * frames {
        let n = sizes().min(frames - master.len() / 2);
        e.render(n);
        for i in 0..n {
            master.extend([e.master[0][i], e.master[1][i]]);
            main.extend([e.out[0][i], e.out[1][i]]);
        }
    }
    (master, main)
}

/// webaudio:MASTER-ROWS: the master rows are the main output while the route rests at 0, and in
/// every route they are the main output of the same script with the route left at 0, bit for bit
/// (64 seeded scripts of random messages on a playing deck, the route to Split and back, random block sizes).
#[test]
fn the_master_rows_are_the_main_output_with_the_route_at_rest() {
    let limits = small();
    let mut rng = SplitMix64::new(77);
    let frames = 2400;
    let deck = limits.first(Kind::Deck);
    let (mut sounding, mut split, mut rested) = (0, 0, 0);
    for run in 0..64 {
        let m = |frame, block, control, value| Message {
            frame,
            block,
            control,
            value,
        };
        let mut msgs = vec![
            m(0, deck, Control::Present, 1.0),
            m(0, deck, Control::Play, 1.0),
            m(0, 0, Control::InA, deck as f64),
        ];
        msgs.extend((0..60).map(|_| random_message(&mut rng, &limits, frames as u64)));
        let at = rng.next_u64() % (frames as u64 / 2);
        msgs.push(m(at, 0, Control::Route, 1.0));
        msgs.push(m(at + 600, 0, Control::Route, 0.0));
        let flat: Vec<Message> = msgs
            .iter()
            .filter(|x| x.control != Control::Route)
            .copied()
            .collect();
        let mut a = engine_with_tracks(limits, &msgs);
        let mut b = engine_with_tracks(limits, &flat);
        let (master, main) = render_master(&mut a, frames, || (rng.next_u64() % 128 + 1) as usize);
        let (master_flat, main_flat) = render_master(&mut b, frames, || 128);
        let bits = |x: &[f32]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        assert_eq!(
            bits(&master),
            bits(&main_flat),
            "run {run}: the master against the main output with the route at 0"
        );
        assert_eq!(
            bits(&master_flat),
            bits(&main_flat),
            "run {run}: with the route at 0, the master is the main output"
        );
        sounding += usize::from(master.iter().any(|v| v.abs() > 1e-3));
        split += usize::from(bits(&master) != bits(&main));
        rested += usize::from(master[2 * (frames - 1)..] == main[2 * (frames - 1)..]);
    }
    println!(
        "64 scripts: {sounding} with sound, {split} whose main output differs from the master in Split, {rested} back at rest by the end"
    );
    assert!(
        sounding > 32 && split > 16,
        "the property was not exercised"
    );
}
