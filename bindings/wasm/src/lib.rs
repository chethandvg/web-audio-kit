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
    BLOCK, Control, Engine, Limits, MAX_BLOCKS, MAX_TRACK_SAMPLES, Message, SEG_SAMPLES, quantize,
    rig, test_material, to_pcm,
};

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
static BENCH: Global<Option<Engine>> = Global::new(None);
static CHUNK: Global<[i16; SEG_SAMPLES]> = Global::new([0; SEG_SAMPLES]);
static READINGS: Global<Vec<f64>> = Global::new(Vec::new());
static MATERIAL: Global<Vec<i16>> = Global::new(Vec::new());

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
/// (the device limits, in the order of the kinds) and the most 16-bit samples
/// a deck may hold. Call once, before anything else: this is where memory is set up.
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
    track_samples: f64,
) -> f64 {
    let counts = [decks, tones, gains, splits, crossfaders, limiters, filters]
        .map(|v| whole(v, 0, MAX_BLOCKS as u64).map(|x| x as usize));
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
        ],
        Some(track_samples),
    ) = (
        rate(sample_rate),
        counts,
        whole(track_samples, 0, MAX_TRACK_SAMPLES as u64),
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
        track_samples: track_samples as usize,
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

/// Address of the output block: 128 left samples, then 128 right samples (f32).
#[unsafe(no_mangle)]
pub extern "C" fn eng_out_ptr() -> f64 {
    engine().map_or(0.0, |e| address(e.out.as_ptr()))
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

/// Appends `frames` frames from the loading buffer to the track loading in deck `block`.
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

/// Renders `blocks` blocks of the full two-deck rig on a second engine and
/// returns a sum of samples (so the work cannot be skipped). `blocks` = 0
/// only builds the rig, which requests memory: call it before timing. NaN when refused.
#[unsafe(no_mangle)]
pub extern "C" fn eng_bench(sample_rate: f64, blocks: f64) -> f64 {
    let (Some(sr), Some(n)) = (rate(sample_rate), whole(blocks, 0, 1 << 24)) else {
        return f64::NAN;
    };
    let rig = BENCH.get();
    if n == 0 || rig.as_ref().is_none_or(|e| e.sample_rate() != sr) {
        *rig = rig::two_deck_engine(sr).ok();
    }
    let Some(e) = rig.as_mut() else {
        return f64::NAN;
    };
    let mut sum = 0.0;
    for _ in 0..n {
        e.render(BLOCK);
        sum += f64::from(e.out[0][0]);
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exports_check_their_numbers() {
        assert_eq!(
            eng_init(44_100.5, 4.0, 2.0, 8.0, 4.0, 2.0, 2.0, 4.0, 1e6),
            0.0
        );
        assert_eq!(
            eng_init(48_000.0, 65.0, 2.0, 8.0, 4.0, 2.0, 2.0, 4.0, 1e6),
            0.0
        );
        assert_eq!(
            eng_init(48_000.0, 4.0, 2.0, 8.0, 4.0, 2.0, 2.0, 0.5, 1e6),
            0.0
        );
        assert_eq!(
            eng_init(48_000.0, 4.0, 2.0, 8.0, 4.0, 2.0, 2.0, 4.0, 1e6),
            1.0
        );
        assert_eq!(eng_blocks(), 27.0);
        assert_eq!(
            (
                eng_kind(0.0),
                eng_kind(1.0),
                eng_kind(5.0),
                eng_kind(23.0),
                eng_kind(27.0)
            ),
            (0.0, 1.0, 2.0, 7.0, -1.0)
        );
        assert_eq!(eng_glide_frames(), 240.0);
        for bad in [0.0, 128.5, 129.0, -1.0, f64::INFINITY] {
            assert_eq!(eng_render(bad), 0.0, "{bad}");
        }
        assert_eq!(eng_render(128.0), 1.0);
        assert_eq!(eng_frame(), 128.0);
        assert_eq!(eng_event(0.0, 27.0, 0.0, 1.0), 0.0);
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
            1.0 + (web_audio_kit::READING_STRIDE * 27) as f64
        );
        assert_ne!(eng_readings(), 0.0);
        assert_ne!(eng_material(48_000.0, 100.0), 0.0);
        assert!(eng_bench(48_000.0, 0.0).is_finite() && eng_bench(48_000.0, 2.0).is_finite());
        assert!(eng_bench(48_000.0, 0.5).is_nan());
    }
}
