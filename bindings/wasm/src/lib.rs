// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Plain WebAssembly exports of the engine for the browser's audio thread:
//! numbers in and out, arrays in linear memory, no imports and no generated
//! glue code (wasm-bindgen's glue for text needs a TextDecoder, which the
//! audio thread does not have).
//!
//! Every argument is an `f64` and is checked here: a JS number passed to an
//! `i32` parameter would be silently truncated or wrapped. A function returns
//! 1 for done and 0 for refused, or a number (an address, a length, a count).

use std::cell::UnsafeCell;
use web_audio_kit::{
    BLOCK, Control, Engine, KIT, Limits, MAX_BLOCKS, MAX_TRACK_SAMPLES, Message, PAD_SOUNDS,
    SEG_SAMPLES, kit_sound, quantize, rig, test_material, to_pcm,
};

/// The most frames a looper's layer may be asked to hold (`eng_reserve_layer`).
const MAX_LOOP_FRAMES: u64 = MAX_TRACK_SAMPLES as u64 / 2;

struct Global<T>(UnsafeCell<T>);

// SAFETY: one instance is driven by one thread: the audio thread, the page, or one test.
unsafe impl<T> Sync for Global<T> {}

impl<T> Global<T> {
    const fn new(v: T) -> Self {
        Self(UnsafeCell::new(v))
    }

    #[allow(clippy::mut_from_ref)]
    fn get(&self) -> &mut T {
        // SAFETY: see the `Sync` note; no two references are alive at once.
        unsafe { &mut *self.0.get() }
    }
}

static ENGINE: Global<Option<Engine>> = Global::new(None);
static BENCH: Global<Option<(Engine, u32, u64)>> = Global::new(None);
static CHUNK: Global<[i16; SEG_SAMPLES]> = Global::new([0; SEG_SAMPLES]);
static READINGS: Global<Vec<f64>> = Global::new(Vec::new());
static MATERIAL: Global<Vec<i16>> = Global::new(Vec::new());
static KIT_SOUND: Global<Vec<f32>> = Global::new(Vec::new());
static PCM: Global<Vec<f32>> = Global::new(Vec::new());
static WAV: Global<Vec<u8>> = Global::new(Vec::new());
/// The most stereo frames one call of [`eng_wav16`] takes (a recorder writes pieces of 32 768).
const MAX_WAV_FRAMES: u64 = 1 << 20;
/// The largest whole number a JS number holds exactly, 2^53 - 1.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// `v` as a whole number in `lo..=hi`, or `None` (also for NaN and infinities).
fn whole(v: f64, lo: u64, hi: u64) -> Option<u64> {
    (v.fract() == 0.0 && v >= lo as f64 && v <= hi as f64).then_some(v as u64)
}

fn flag(done: bool) -> f64 {
    if done { 1.0 } else { 0.0 }
}

fn address<T>(p: *const T) -> f64 {
    p as usize as f64
}

fn engine() -> Option<&'static mut Engine> {
    ENGINE.get().as_mut()
}

fn rate(sample_rate: f64) -> Option<u32> {
    whole(sample_rate, 8000, 384_000).map(|v| v as u32)
}

/// Starts a fresh engine at `sample_rate` with the given numbers of blocks
/// (the device limits, in the order of the kinds), the most 16-bit samples a
/// deck may hold, the most one sound of the pads or the drum machine may
/// hold and the most 32-bit samples a looper's layer may hold. Call once,
/// before anything else: this is where memory is set up (a looper's layers
/// get theirs later, from `eng_reserve_layer`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn eng_init(
    sample_rate: f64,
    decks: f64,
    tones: f64,
    gains: f64,
    splits: f64,
    crossfaders: f64,
    limiters: f64,
    filters: f64,
    pads: f64,
    drums: f64,
    synths: f64,
    fx: f64,
    loopers: f64,
    track_samples: f64,
    sound_samples: f64,
    loop_samples: f64,
) -> f64 {
    let counts = [
        decks,
        tones,
        gains,
        splits,
        crossfaders,
        limiters,
        filters,
        pads,
        drums,
        synths,
        fx,
        loopers,
    ]
    .map(|v| whole(v, 0, MAX_BLOCKS as u64).map(|x| x as usize));
    let samples = |v| whole(v, 0, MAX_TRACK_SAMPLES as u64).map(|x| x as usize);
    let (
        Some(sr),
        [
            Some(decks),
            Some(tones),
            Some(gains),
            Some(splits),
            Some(crossfaders),
            Some(limiters),
            Some(filters),
            Some(pads),
            Some(drums),
            Some(synths),
            Some(fx),
            Some(loopers),
        ],
        Some(track_samples),
        Some(sound_samples),
        Some(loop_samples),
    ) = (
        rate(sample_rate),
        counts,
        samples(track_samples),
        samples(sound_samples),
        samples(loop_samples),
    )
    else {
        return 0.0;
    };
    let limits = Limits {
        decks,
        tones,
        gains,
        splits,
        crossfaders,
        limiters,
        filters,
        pads,
        drums,
        synths,
        fx,
        loopers,
        track_samples,
        sound_samples,
        loop_samples,
    };
    match Engine::new(sr, limits) {
        Ok(e) => {
            *READINGS.get() = vec![0.0; e.reading_len()];
            *ENGINE.get() = Some(e);
            1.0
        }
        Err(_) => 0.0,
    }
}

/// The number of blocks (0 before `eng_init`).
#[unsafe(no_mangle)]
pub extern "C" fn eng_blocks() -> f64 {
    engine().map_or(0.0, |e| e.blocks() as f64)
}

/// The kind id of block `block`, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn eng_kind(block: f64) -> f64 {
    let kind = whole(block, 0, MAX_BLOCKS as u64).and_then(|b| engine()?.kind(b as usize));
    kind.map_or(-1.0, |k| f64::from(k.id()))
}

/// The glide time of every switch and control, in frames.
#[unsafe(no_mangle)]
pub extern "C" fn eng_glide_frames() -> f64 {
    engine().map_or(0.0, |e| f64::from(e.glide_frames()))
}

/// Queues "set `control` of `block` to `value` at `frame`" (see `Control` for
/// the ids). A frame that has passed means the start of the next block.
#[unsafe(no_mangle)]
pub extern "C" fn eng_event(frame: f64, block: f64, control: f64, value: f64) -> f64 {
    let (Some(e), Some(f), Some(b), Some(c)) = (
        engine(),
        whole(frame, 0, 1 << 53),
        whole(block, 0, MAX_BLOCKS as u64),
        whole(control, 0, u64::from(u32::MAX)),
    ) else {
        return 0.0;
    };
    flag(e.event(f, b as usize, c as u32, value))
}

/// The frame a message for `block`, `control` and `value` waits for: that of
/// the last queued message that names a block it names (`Engine::wait`), or 0.
/// The host starts a relative batch no earlier than this for any message in it.
#[unsafe(no_mangle)]
pub extern "C" fn eng_wait(block: f64, control: f64, value: f64) -> f64 {
    let (Some(e), Some(b), Some(c)) = (
        engine(),
        whole(block, 0, MAX_BLOCKS as u64),
        whole(control, 0, u64::from(u32::MAX)).and_then(|c| Control::from_id(c as u32)),
    ) else {
        return 0.0;
    };
    let m = Message {
        frame: 0,
        block: b as usize,
        control: c,
        value,
    };
    e.wait(&m) as f64
}

/// Renders `frames` (1 to 128) frames into the output block.
#[unsafe(no_mangle)]
pub extern "C" fn eng_render(frames: f64) -> f64 {
    match (engine(), whole(frames, 1, BLOCK as u64)) {
        (Some(e), Some(n)) => {
            e.render(n as usize);
            1.0
        }
        _ => 0.0,
    }
}

/// Address of the output: 128 samples (f32) of each of its four channels, one after the
/// other: the main output's left and right, then the headphones' left and right.
#[unsafe(no_mangle)]
pub extern "C" fn eng_out_ptr() -> f64 {
    engine().map_or(0.0, |e| address(e.out.as_ptr()))
}

/// Address of the master of the last rendered block: 128 samples (f32) of its left, then 128 of its
/// right, clamped as the main output is (the recording tap reads it; in Split it differs from channels
/// 1 and 2, which then carry the master in mono and the headphones).
#[unsafe(no_mangle)]
pub extern "C" fn eng_master_ptr() -> f64 {
    engine().map_or(0.0, |e| address(e.master.as_ptr()))
}

/// The engine's clock: frames rendered so far.
#[unsafe(no_mangle)]
pub extern "C" fn eng_frame() -> f64 {
    engine().map_or(0.0, |e| e.frame() as f64)
}

/// Messages refused when they came to be applied, so far.
#[unsafe(no_mangle)]
pub extern "C" fn eng_refused() -> f64 {
    engine().map_or(0.0, |e| e.refused() as f64)
}

/// Takes the readings into the readings array (f64) and returns its address.
#[unsafe(no_mangle)]
pub extern "C" fn eng_readings() -> f64 {
    let r = READINGS.get();
    if let Some(e) = engine() {
        e.readings(r);
    }
    address(r.as_ptr())
}

/// Length of the readings array.
#[unsafe(no_mangle)]
pub extern "C" fn eng_readings_len() -> f64 {
    READINGS.get().len() as f64
}

/// Address of the loading buffer (16-bit samples, interleaved).
#[unsafe(no_mangle)]
pub extern "C" fn eng_chunk_ptr() -> f64 {
    address(CHUNK.get().as_ptr())
}

/// 16-bit samples the loading buffer holds.
#[unsafe(no_mangle)]
pub extern "C" fn eng_chunk_len() -> f64 {
    SEG_SAMPLES as f64
}

/// Block, frames and channels (1 or 2), checked.
fn track_args(
    block: f64,
    frames: f64,
    channels: f64,
) -> Option<(&'static mut Engine, usize, usize, usize)> {
    let c = whole(channels, 1, 2)? as usize;
    Some((
        engine()?,
        whole(block, 0, MAX_BLOCKS as u64)? as usize,
        whole(frames, 1, (MAX_TRACK_SAMPLES / c) as u64)? as usize,
        c,
    ))
}

/// Sets up room in deck `block` for a track of `frames` frames of 1 or 2
/// channels, before the first block: loading a track up to that size then requests no memory.
#[unsafe(no_mangle)]
pub extern "C" fn eng_reserve(block: f64, frames: f64, channels: f64) -> f64 {
    track_args(block, frames, channels).map_or(0.0, |(e, b, f, c)| flag(e.reserve(b, f, c)))
}

/// Makes room for `frames` frames in the next layer of looper `block` that has less: called once
/// per layer, outside the render (it requests memory). 1 when made, or every layer has that room.
#[unsafe(no_mangle)]
pub extern "C" fn eng_reserve_layer(block: f64, frames: f64) -> f64 {
    let (Some(e), Some(b), Some(f)) = (
        engine(),
        whole(block, 0, MAX_BLOCKS as u64),
        whole(frames, 1, MAX_LOOP_FRAMES),
    ) else {
        return 0.0;
    };
    flag(e.reserve_layer(b as usize, f as usize))
}

/// The frames every layer of looper `block` has room for (0 for any other block).
#[unsafe(no_mangle)]
pub extern "C" fn eng_loop_room(block: f64) -> f64 {
    let room = whole(block, 0, MAX_BLOCKS as u64).zip(engine());
    room.map_or(0.0, |(b, e)| e.loop_room(b as usize) as f64)
}

/// Starts loading a track of `frames` frames of 1 or 2 channels at
/// `sample_rate` Hz into deck `block`. Refused while the deck can be heard.
#[unsafe(no_mangle)]
pub extern "C" fn eng_load(block: f64, frames: f64, channels: f64, sample_rate: f64) -> f64 {
    let (Some((e, b, f, c)), Some(r)) = (track_args(block, frames, channels), rate(sample_rate))
    else {
        return 0.0;
    };
    flag(e.load(b, f, c, f64::from(r)))
}

/// Starts loading sound `sound` (0 to 31) of pads or a drum machine `block`:
/// `frames` frames of 1 or 2 channels at `sample_rate` Hz, which must be the
/// engine's own. Then `eng_append` fills it. Refused while that sound plays.
#[unsafe(no_mangle)]
pub extern "C" fn eng_load_sound(
    block: f64,
    sound: f64,
    frames: f64,
    channels: f64,
    sample_rate: f64,
) -> f64 {
    let (Some((e, b, f, c)), Some(s), Some(r)) = (
        track_args(block, frames, channels),
        whole(sound, 0, PAD_SOUNDS as u64 - 1),
        rate(sample_rate),
    ) else {
        return 0.0;
    };
    flag(e.load_sound(b, s as usize, f, c, f64::from(r)))
}

/// Makes built-in sound `index` (`KIT` in table.js) at `sample_rate`, mono
/// float samples, and returns their number; `eng_kit_ptr` gives their address.
/// 0 when there is no such sound. For the page's own instance, never the audio
/// thread: it requests memory.
#[unsafe(no_mangle)]
pub extern "C" fn eng_kit(index: f64, sample_rate: f64) -> f64 {
    let sound = whole(index, 0, KIT.len() as u64 - 1)
        .zip(rate(sample_rate))
        .and_then(|(i, sr)| kit_sound(i as usize, sr));
    let k = KIT_SOUND.get();
    *k = sound.unwrap_or_default();
    k.len() as f64
}

/// The address of the samples `eng_kit` made last.
#[unsafe(no_mangle)]
pub extern "C" fn eng_kit_ptr() -> f64 {
    address(KIT_SOUND.get().as_ptr())
}

/// The equal-tempered frequency of key `midi` (69 is the A at 440 Hz), from
/// pitch-math: the synth's keys are given in hertz. NaN when refused.
#[unsafe(no_mangle)]
pub extern "C" fn eng_note_hz(midi: f64) -> f64 {
    pitch_math::midi_to_hz(midi).unwrap_or(f64::NAN)
}

/// Appends `frames` frames from the loading buffer to the track loading in deck `block`,
/// or to the sound loading in pads or a drum machine `block`.
#[unsafe(no_mangle)]
pub extern "C" fn eng_append(block: f64, frames: f64) -> f64 {
    let (Some(e), Some(b)) = (engine(), whole(block, 0, MAX_BLOCKS as u64)) else {
        return 0.0;
    };
    let b = b as usize;
    let ch = e.channels(b);
    let Some(f) = whole(frames, 1, (SEG_SAMPLES / ch.max(1)) as u64).filter(|_| ch > 0) else {
        return 0.0;
    };
    flag(e.append(b, &CHUNK.get()[..f as usize * ch]))
}

/// A float sample as the engine's 16-bit sample: for the test that the page converts the same way.
#[unsafe(no_mangle)]
pub extern "C" fn eng_quantize(x: f64) -> f64 {
    f64::from(quantize(x as f32))
}

/// Makes `frames` frames of the built-in test material at `sample_rate`, as
/// interleaved stereo 16-bit samples, and returns their address. For the
/// page's own instance (the script test), never the audio thread: it requests memory.
#[unsafe(no_mangle)]
pub extern "C" fn eng_material(sample_rate: f64, frames: f64) -> f64 {
    let (Some(sr), Some(n)) = (
        rate(sample_rate),
        whole(frames, 1, (MAX_TRACK_SAMPLES / 2) as u64),
    ) else {
        return 0.0;
    };
    let m = MATERIAL.get();
    *m = to_pcm(&test_material(f64::from(sr), n as usize));
    address(m.as_ptr())
}

/// Renders `blocks` blocks of a rig on a second engine and returns a sum of
/// samples (so the work cannot be skipped). `rig` 0 is the full two-deck rig
/// with an effects unit running its reverb (the effect that costs the most)
/// after it, 1 the four-deck rig with Keep key on every deck, 2 the same with
/// all four decks jumping together every 2 s (four Keep key stages starting at
/// once), 3 the same jumping with every deck's tempo moved on every block.
/// `blocks` = 0 only builds the rig, which requests memory: call it before
/// timing. NaN when refused.
#[unsafe(no_mangle)]
pub extern "C" fn eng_bench(sample_rate: f64, blocks: f64, rig: f64) -> f64 {
    let (Some(sr), Some(n), Some(kind)) = (
        rate(sample_rate),
        whole(blocks, 0, 1 << 24),
        whole(rig, 0, 3),
    ) else {
        return f64::NAN;
    };
    let bench = BENCH.get();
    if n == 0 || bench.as_ref().is_none_or(|b| b.1 != sr || b.2 != kind) {
        let made = match kind {
            0 => rig::two_deck_fx_engine(sr, 1.0),
            _ => rig::four_deck_engine(sr, true),
        };
        *bench = made.ok().map(|e| (e, sr, kind));
    }
    let Some((e, _, _)) = bench.as_mut() else {
        return f64::NAN;
    };
    let mut sum = 0.0;
    for _ in 0..n {
        rig::bench_block(e, kind >= 2, kind == 3);
        sum += f64::from(e.out[0][0]);
    }
    sum
}

/// Room for `frames` stereo frames of 32-bit floats, left and right interleaved, for [`eng_wav16`]; their
/// address (0 when refused). For a page's or a worker's own instance, never the audio thread: it requests memory.
#[unsafe(no_mangle)]
pub extern "C" fn eng_pcm_ptr(frames: f64) -> f64 {
    let Some(n) = whole(frames, 1, MAX_WAV_FRAMES) else {
        return 0.0;
    };
    let p = PCM.get();
    p.clear();
    p.resize(2 * n as usize, 0.0);
    address(p.as_ptr())
}

/// The first `frames` stereo frames at [`eng_pcm_ptr`] as 16-bit samples, by signal-core's `write_wav`
/// (each sample `clip(round_half_even((x + d / 32768) · 32767))`, `d` its TPDF dither from `seed`):
/// the address of the samples, 4 bytes a frame, after the file's 44-byte header (0 when refused). A
/// recorder writes a long take as pieces, each with a seed of its own, and the header itself. For a
/// page's or a worker's own instance, never the audio thread: it requests memory.
#[unsafe(no_mangle)]
pub extern "C" fn eng_wav16(frames: f64, sample_rate: f64, seed: f64) -> f64 {
    let p = PCM.get();
    let (Some(n), Some(sr), Some(seed)) = (
        whole(frames, 1, (p.len() / 2) as u64),
        rate(sample_rate),
        whole(seed, 0, MAX_SAFE_INTEGER),
    ) else {
        return 0.0;
    };
    let x: Vec<f64> = p[..2 * n as usize].iter().map(|&v| f64::from(v)).collect();
    match signal_core::write_wav(&x, 2, sr, seed) {
        Ok(bytes) => {
            let w = WAV.get();
            *w = bytes;
            address(w[44..].as_ptr())
        }
        Err(_) => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wav_writer_is_signal_cores() {
        assert_eq!((eng_pcm_ptr(0.0), eng_pcm_ptr(0.5)), (0.0, 0.0));
        let at = eng_pcm_ptr(1000.0);
        assert_ne!(at, 0.0);
        let x: Vec<f32> = (0..2000).map(|i| ((i as f32) * 0.37).sin() * 0.9).collect();
        PCM.get().copy_from_slice(&x);
        assert_eq!(eng_wav16(1001.0, 48_000.0, 5.0), 0.0);
        assert_eq!(eng_wav16(1000.0, 7_999.0, 5.0), 0.0);
        let got = eng_wav16(1000.0, 48_000.0, 5.0);
        assert_ne!(got, 0.0);
        let wide: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
        let want = signal_core::write_wav(&wide, 2, 48_000, 5).unwrap();
        assert_eq!(WAV.get().as_slice(), want.as_slice());
        assert_eq!(got, address(WAV.get()[44..].as_ptr()));
    }

    #[test]
    fn the_exports_check_their_numbers() {
        let init = |sr, decks, filters, synths, fx| {
            eng_init(
                sr, decks, 2.0, 8.0, 4.0, 2.0, 2.0, filters, 1.0, 1.0, synths, fx, 1.0, 1e6, 1e5,
                4e5,
            )
        };
        assert_eq!(init(44_100.5, 4.0, 4.0, 1.0, 2.0), 0.0);
        assert_eq!(init(48_000.0, 65.0, 4.0, 1.0, 2.0), 0.0);
        assert_eq!(init(48_000.0, 4.0, 0.5, 1.0, 2.0), 0.0);
        assert_eq!(init(48_000.0, 4.0, 4.0, 1.5, 2.0), 0.0);
        assert_eq!(init(48_000.0, 4.0, 4.0, 1.0, 0.5), 0.0);
        assert_eq!(init(48_000.0, 4.0, 4.0, 1.0, 2.0), 1.0);
        assert_eq!(eng_blocks(), 33.0);
        assert_eq!(
            (
                eng_kind(0.0),
                eng_kind(1.0),
                eng_kind(5.0),
                eng_kind(23.0),
                eng_kind(30.0),
                eng_kind(33.0)
            ),
            (0.0, 1.0, 2.0, 7.0, 11.0, -1.0)
        );
        // The looper (the last block, loopers coming last): room for its four layers, one at a time;
        // at most the limit.
        let looper = eng_blocks() - 1.0;
        assert_eq!(
            eng_kind(looper),
            f64::from(web_audio_kit::Kind::Looper.id())
        );
        assert_eq!(
            (
                eng_reserve_layer(looper, 2e5 + 1.0),
                eng_reserve_layer(1.0, 100.0)
            ),
            (0.0, 0.0)
        );
        assert_eq!(
            (eng_reserve_layer(looper, 0.5), eng_loop_room(looper)),
            (0.0, 0.0)
        );
        assert!((0..4).all(|_| eng_reserve_layer(looper, 2e5) == 1.0));
        assert_eq!((eng_loop_room(looper), eng_loop_room(1.0)), (2e5, 0.0));
        assert_eq!(
            (eng_kind(27.0), eng_kind(28.0), eng_kind(29.0)),
            (8.0, 9.0, 10.0)
        );
        assert_eq!(eng_glide_frames(), 240.0);
        for bad in [0.0, 128.5, 129.0, -1.0, f64::INFINITY] {
            assert_eq!(eng_render(bad), 0.0, "{bad}");
        }
        assert_eq!(eng_render(128.0), 1.0);
        assert_eq!(eng_frame(), 128.0);
        assert_eq!(eng_event(0.0, 33.0, 0.0, 1.0), 0.0);
        assert_eq!(eng_event(0.0, 0.5, 1.0, 1.0), 0.0);
        assert_eq!(eng_event(-1.0, 1.0, 0.0, 1.0), 0.0);
        assert_eq!(eng_event(0.0, 1.0, 0.0, 1.0), 1.0);
        // Deck 1 present at frame 0, then the output fed from deck 1 at frame 500.
        assert_eq!(eng_event(500.0, 0.0, 2.0, 1.0), 1.0);
        assert_eq!(eng_wait(1.0, 1.0, 0.5), 500.0); // names deck 1, which the wiring at 500 names
        assert_eq!(eng_wait(2.0, 2.0, 1.0), 500.0); // feeds from deck 1
        assert_eq!(eng_wait(2.0, 2.0, -1.0), 0.0);
        for bad in [(64.0, 1.0), (1.5, 1.0), (1.0, 99.0)] {
            assert_eq!(eng_wait(bad.0, bad.1, 0.0), 0.0, "{bad:?}");
        }
        assert_eq!(eng_load(1.0, 10.0, 3.0, 48_000.0), 0.0);
        assert_eq!(eng_load(1.0, 10.0, 2.0, 1000.0), 0.0);
        assert_eq!(eng_load(0.0, 10.0, 2.0, 48_000.0), 0.0);
        assert_eq!(eng_load(1.0, 10.0, 2.0, 44_100.0), 1.0);
        assert_eq!(eng_append(1.0, 11.0), 0.0);
        assert_eq!(eng_append(1.0, 10.0), 1.0);
        assert_eq!(eng_append(1.0, 1.0), 0.0);
        assert_eq!(eng_chunk_len(), SEG_SAMPLES as f64);
        assert_eq!(eng_reserve(2.0, 100_000.0, 2.0), 1.0);
        assert_eq!(eng_reserve(2.0, 1e6, 2.0), 0.0);
        assert_eq!(eng_reserve(2.0, 10.0, 0.5), 0.0);
        assert_eq!(eng_quantize(0.5), 16384.0);
        assert_eq!(eng_quantize(-1.5 / 32768.0), -2.0);
        assert_eq!(eng_quantize(f64::NAN), 0.0);
        assert_eq!(
            eng_readings_len(),
            1.0 + (web_audio_kit::READING_STRIDE * 33) as f64
        );
        // A built-in sound, loaded into the pads (block 27) at the engine's rate only.
        let n = eng_kit(2.0, 48_000.0);
        assert!(n > 1000.0 && eng_kit_ptr() != 0.0);
        assert_eq!(
            (eng_kit(16.0, 48_000.0), eng_kit(0.5, 48_000.0)),
            (0.0, 0.0)
        );
        assert_eq!(eng_load_sound(27.0, 0.0, 100.0, 1.0, 44_100.0), 0.0);
        assert_eq!(eng_load_sound(27.0, 32.0, 100.0, 1.0, 48_000.0), 0.0);
        assert_eq!(eng_load_sound(1.0, 0.0, 100.0, 1.0, 48_000.0), 0.0);
        assert_eq!(eng_load_sound(27.0, 3.0, 100.0, 1.0, 48_000.0), 1.0);
        assert_eq!(eng_append(27.0, 100.0), 1.0);
        assert_eq!((eng_note_hz(69.0), eng_note_hz(81.0)), (440.0, 880.0));
        assert!(eng_note_hz(f64::NAN).is_nan());
        assert_ne!(eng_readings(), 0.0);
        assert_ne!(eng_material(48_000.0, 100.0), 0.0);
        for rig in [0.0, 1.0, 2.0, 3.0] {
            assert!(
                eng_bench(48_000.0, 0.0, rig).is_finite()
                    && eng_bench(48_000.0, 2.0, rig).is_finite()
            );
        }
        assert!(eng_bench(48_000.0, 0.5, 0.0).is_nan() && eng_bench(48_000.0, 1.0, 4.0).is_nan());
    }
}
