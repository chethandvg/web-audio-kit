// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The engine: a fixed pool of blocks, wired into a graph by messages and
//! rendered in the order of that graph, 128 frames at a time.

use crate::clock::Clock;
use crate::deck::{Deck, Room, key_stage};
use crate::glide::{Glide, glide_frames};
use crate::looper::Looper;
use crate::sampler::{Sampler, Steps};
use crate::signal::sin_turns;
use crate::synth::Synth;
use crate::table::{Control, Kind};
use crate::track::{MAX_TRACK_SAMPLES, SEG_SAMPLES};
use mixing_core::{
    Band, Crossfader, Curve, DjFilter, Effect, FxUnit, LOOKAHEAD_SECONDS, Limiter, MixError,
    RELEASE_SECONDS, Split as BandSplit, ThreeBandEq,
};
use std::collections::VecDeque;
use std::fmt;

/// Frames per render quantum of the Web Audio API (mixing-core's `BLOCK_FRAMES`).
pub const BLOCK: usize = mixing_core::BLOCK_FRAMES;
/// Channels of every block's output: stereo, interleaved.
pub const CHANNELS: usize = 2;
/// Channels of the engine's output ([`Engine::out`]): 1 and 2 the main output (the master in
/// stereo, or in Split the master in mono and the headphones in mono), 3 and 4 the headphones in stereo.
pub const OUTPUTS: usize = 4;
pub(crate) const BUF: usize = BLOCK * CHANNELS;
/// The most blocks one engine holds.
pub const MAX_BLOCKS: usize = 64;
/// The most messages that can wait in the queue.
pub const EVENT_CAP: usize = 1024;
/// Numbers per block in a reading: the low, mid and high level, the play
/// position, the peak (the largest absolute sample), the level of the whole
/// output, the level of its left and of its right channel, then its state (a
/// looper's layers; 0 for other kinds).
pub const READING_STRIDE: usize = 9;
/// The largest deck speed in track frames per output frame (the rate times the
/// track's sample rate over the engine's); faster is held at this.
pub const MAX_SPEED: f64 = 16.0;
/// A track's sample rate may be at most this many times the engine's, or as many times below it.
pub const MAX_RATE_RATIO: f64 = 4.0;
/// The limiter's ceiling, in dBFS.
pub const LIMITER_CEILING_DB: f64 = -0.3;
/// Seconds of stereo sound one pad holds in [`Limits::DEFAULT`].
pub const PAD_SECONDS: usize = 8;
/// Sounds of one set of pads (two banks of sixteen).
pub const PAD_SOUNDS: usize = 32;
/// Voices of one set of pads: two for each sound, a hit and the one it fades out, so a hit
/// never has to cut a sounding voice dead.
const PAD_VOICES: usize = 2 * PAD_SOUNDS;
/// Rows of the drum machine, each with its own sound.
pub const DRUM_ROWS: usize = 4;
/// Seconds of stereo sound one layer of a looper holds in [`Limits::DEFAULT`] (its room is the take of a
/// loop this long: 2 frames more): 8 bars down to 60 beats a minute.
pub const LOOP_SECONDS: usize = 32;
/// A removed limiter that has come to rest (see [`Engine::render`]).
const AT_REST: usize = usize::MAX;

/// How many blocks of each kind the engine holds, and how large a track may
/// be: the device limits, set before the first block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Decks.
    pub decks: usize,
    /// Tones.
    pub tones: usize,
    /// Gains.
    pub gains: usize,
    /// Three-band splits.
    pub splits: usize,
    /// Crossfaders.
    pub crossfaders: usize,
    /// Limiters.
    pub limiters: usize,
    /// DJ filters.
    pub filters: usize,
    /// Sets of sampler pads.
    pub pads: usize,
    /// Drum machines.
    pub drums: usize,
    /// Synths.
    pub synths: usize,
    /// Effects units (each holds 3 s of stereo sound for its echo: 2.3 MB at 48 kHz).
    pub fx: usize,
    /// Loopers.
    pub loopers: usize,
    /// The most 16-bit samples one deck may hold (frames times channels).
    pub track_samples: usize,
    /// The most 16-bit samples one sound of the pads or the drum machine may hold.
    pub sound_samples: usize,
    /// The most 32-bit float samples one layer of a looper may hold (frames times 2). Its room is
    /// made after the engine is set up, when the looper is added ([`Engine::reserve_layer`]).
    pub loop_samples: usize,
}

impl Limits {
    /// Four decks and room for a 10-minute stereo track at 48 kHz in each: the
    /// engine's limits for scripts and tests. A page in a browser takes its
    /// limits from the device settings table (`bindings/wasm/js/device.js`).
    pub const DEFAULT: Limits = Limits {
        decks: 4,
        tones: 2,
        gains: 8,
        splits: 4,
        crossfaders: 2,
        limiters: 2,
        filters: 4,
        pads: 1,
        drums: 1,
        synths: 1,
        fx: 2,
        loopers: 1,
        track_samples: 10 * 60 * 48_000 * 2,
        sound_samples: PAD_SECONDS * 48_000 * 2,
        loop_samples: (LOOP_SECONDS * 48_000 + 2) * 2,
    };

    /// Blocks of `kind` (always 1 output).
    pub fn count(&self, kind: Kind) -> usize {
        match kind {
            Kind::Output => 1,
            Kind::Deck => self.decks,
            Kind::Tone => self.tones,
            Kind::Gain => self.gains,
            Kind::Split => self.splits,
            Kind::Crossfader => self.crossfaders,
            Kind::Limiter => self.limiters,
            Kind::Filter => self.filters,
            Kind::Pads => self.pads,
            Kind::Drums => self.drums,
            Kind::Synth => self.synths,
            Kind::Fx => self.fx,
            Kind::Looper => self.loopers,
        }
    }

    /// All blocks, the output included.
    pub fn blocks(&self) -> usize {
        Kind::ALL.iter().map(|&k| self.count(k)).sum()
    }

    /// The id of the first block of `kind`: block 0 is the output, then come
    /// the decks, tones, gains, splits, crossfaders, limiters, filters, pads,
    /// drum machines, synths, effects units and loopers.
    pub fn first(&self, kind: Kind) -> usize {
        Kind::ALL
            .iter()
            .take_while(|&&k| k != kind)
            .map(|&k| self.count(k))
            .sum()
    }

    /// The kind of block `block`.
    pub fn kind_of(&self, block: usize) -> Option<Kind> {
        let mut end = 0;
        Kind::ALL.into_iter().find(|&k| {
            end += self.count(k);
            block < end
        })
    }

    fn valid(&self) -> bool {
        self.blocks() <= MAX_BLOCKS
            && self.track_samples <= MAX_TRACK_SAMPLES
            && self.sound_samples <= MAX_TRACK_SAMPLES
            && self.loop_samples <= MAX_TRACK_SAMPLES
    }
}

/// "Set this control of this block to this value, at this frame."
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Message {
    /// The engine frame it lands on; a frame that has passed means the start of the next block.
    pub frame: u64,
    /// The block.
    pub block: usize,
    /// The control.
    pub control: Control,
    /// The value.
    pub value: f64,
}

impl Message {
    /// True when this message and `other` name a block in common: each names
    /// its own block and, for a wiring, the block it feeds from.
    fn shares_a_block(&self, other: &Message) -> bool {
        let names = |m: &Message| {
            let wiring = matches!(m.control, Control::InA | Control::InB) && m.value >= 0.0;
            [Some(m.block), wiring.then_some(m.value as usize)]
        };
        let theirs = names(other);
        names(self)
            .iter()
            .flatten()
            .any(|b| theirs.contains(&Some(*b)))
    }
}

/// Why an engine could not be set up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SetupError {
    /// More than [`MAX_BLOCKS`] blocks, or a track, sound or loop limit over 2^28 samples.
    Limits,
    /// A processor of mixing-core refused its setup (a sample rate below 8 kHz, say).
    Mix(MixError),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SetupError::Limits => write!(
                f,
                "at most {MAX_BLOCKS} blocks and 2^28 samples a track, a sound or a loop's layer"
            ),
            SetupError::Mix(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for SetupError {}

impl From<MixError> for SetupError {
    fn from(e: MixError) -> Self {
        SetupError::Mix(e)
    }
}

/// A track for [`Engine::with_script`]: interleaved 16-bit samples for a deck.
#[derive(Clone, Copy, Debug)]
pub struct TrackInput<'a> {
    /// The deck block.
    pub block: usize,
    /// Interleaved samples.
    pub pcm: &'a [i16],
    /// 1 or 2.
    pub channels: usize,
    /// The track's sample rate in Hz.
    pub sample_rate: f64,
}

struct Tone {
    phase: f64,
    step: f64,
    level: Glide,
}

impl Tone {
    fn render(&mut self, out: &mut [f64]) {
        for f in out.chunks_exact_mut(CHANNELS) {
            let v = sin_turns(self.phase) * self.level.next_value();
            f.fill(v);
            self.phase += self.step;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
        }
    }
}

/// The largest move of the filter control that glides; a larger one is a
/// crossfade (see [`Filter`]). 0.1 of the control is about one octave.
const FILTER_STEP: f64 = 0.1;
/// Frames of the filter's input it keeps, to give the filter that takes over
/// in a crossfade the memory of the sound so far (see [`Filter`]).
const FILTER_PAST: usize = 4096;
/// The older frames of those, which fade in when the memory is given.
const FILTER_RISE: usize = FILTER_PAST / 2;

/// mixing-core's DjFilter, hosted so that no move of its control clicks. A
/// small move on one side of the middle glides, as a hand's sweep does: that is
/// the filter's own sound. Any other move is a crossfade over the glide from the
/// filter as it is to a second one set at the new place: old sound to new sound,
/// as every other change of the engine. That covers a move across the middle
/// (below it a low-pass whose cutoff falls from the top, above it a high-pass
/// whose cutoff rises from 20 Hz: two filters one memory cannot serve, and the
/// way between them leads through the open middle) and any move larger than
/// [`FILTER_STEP`] (a 5 ms glide over many octaves fades a tone in or out in
/// about 1 ms). Before it is heard, the second filter runs over the last
/// [`FILTER_PAST`] frames of the input, so that its memory holds the sound so
/// far, as if it had been set there all along. Until the block has heard that
/// many frames since it was added (85 ms at 48 kHz), a move that crossfades
/// waits for them, so that the memory is never primed from the silence before
/// the block was there (a value given in the frame the block is added waits
/// too, while the block fades in at the middle, where it passes its input).
/// The crossing rule is the engine's own; mixing-core's DjFilter does not have
/// it (README, "Open items").
pub(crate) struct Filter {
    /// Two filters: `f[live]` is heard, the other takes over in a crossfade.
    f: [DjFilter; 2],
    live: usize,
    /// The control asked for.
    want: f64,
    /// The control the heard filter is set to.
    at: f64,
    /// The share of the filter taking over: rests at 1 when no crossfade runs.
    fade: Glide,
    /// The input's last [`FILTER_PAST`] frames, a ring whose oldest frame is at `pos`.
    past: Box<[f64]>,
    pos: usize,
    /// Frames of input heard since the block was added, up to [`FILTER_PAST`].
    heard: usize,
}

impl Filter {
    pub(crate) fn new(sample_rate: u32, glide: u32) -> Result<Self, MixError> {
        let f = DjFilter::new(sample_rate, CHANNELS)?;
        Ok(Self {
            f: [f.clone(), f],
            live: 0,
            want: 0.0,
            at: 0.0,
            fade: Glide::new(1.0, glide),
            past: vec![0.0; FILTER_PAST * CHANNELS].into_boxed_slice(),
            pos: 0,
            heard: 0,
        })
    }

    /// A value given in the frame the block is added (`snap`) is handled as a move from the
    /// middle, where the block starts: it glides there, or waits for the block's memory (see
    /// [`Filter`]), while the block fades in.
    pub(crate) fn set(&mut self, v: f64) -> bool {
        self.want = v;
        if self.fade.left() == 0 {
            self.aim();
        }
        true
    }

    /// Edge goes to both filters, so that the one taking over has it too.
    pub(crate) fn set_edge(&mut self, e: f64, snap: bool) -> bool {
        self.f.iter_mut().all(|f| {
            let ok = f.set_edge(e).is_ok();
            if snap {
                f.snap();
            }
            ok
        })
    }

    /// Sends the control toward `want`: a glide, or a crossfade to the other filter.
    fn aim(&mut self) {
        let v = self.want;
        if v == self.at {
            return;
        }
        let glides = (v > 0.0) == (self.at > 0.0) && (v - self.at).abs() <= FILTER_STEP;
        if !glides && self.heard < FILTER_PAST {
            return; // the crossfade waits for the block's memory (process calls this again then)
        }
        self.at = v;
        if glides {
            let _ = self.f[self.live].set_control(v);
            return;
        }
        let next = &mut self.f[1 - self.live];
        next.reset();
        let _ = next.set_control(v);
        next.snap();
        // The oldest frames first: from `pos` to the end of the ring, then from its start. The
        // older half fades in (a raised cosine), so that the memory holds no trace of a sudden start.
        let (new, old) = self.past.split_at(self.pos * CHANNELS);
        let k = (std::f64::consts::PI / FILTER_RISE as f64).cos();
        let (mut prev, mut c, mut i) = (k, 1.0, 0);
        let mut buf = [0.0; BUF];
        for part in old.chunks(BUF).chain(new.chunks(BUF)) {
            let b = &mut buf[..part.len()];
            b.copy_from_slice(part);
            for frame in b
                .chunks_exact_mut(CHANNELS)
                .take(FILTER_RISE.saturating_sub(i))
            {
                let w = 0.5 * (1.0 - c);
                frame.iter_mut().for_each(|v| *v *= w);
                (prev, c, i) = (c, 2.0 * k * c - prev, i + 1);
            }
            let _ = next.process(b);
        }
        self.fade.reset(0.0);
        self.fade.set(1.0);
    }

    /// Keeps `x`, the input about to be filtered, in the ring.
    fn remember(&mut self, mut x: &[f64]) {
        while !x.is_empty() {
            let at = self.pos * CHANNELS;
            let n = x.len().min(self.past.len() - at);
            self.past[at..at + n].copy_from_slice(&x[..n]);
            self.pos = (self.pos + n / CHANNELS) % FILTER_PAST;
            self.heard = (self.heard + n / CHANNELS).min(FILTER_PAST);
            x = &x[n..];
        }
    }

    pub(crate) fn process(&mut self, buf: &mut [f64]) -> Result<(), MixError> {
        // A move that waits for the block's memory starts on the very frame the memory is full,
        // whatever the block size.
        let mut at = 0;
        if self.fade.left() == 0 && self.want != self.at && self.heard < FILTER_PAST {
            let n = ((FILTER_PAST - self.heard) * CHANNELS).min(buf.len());
            let first = &mut buf[..n];
            self.remember(first);
            self.f[self.live].process(first)?;
            at = n;
            self.aim();
        }
        while self.fade.left() > 0 && at < buf.len() {
            let n = (self.fade.left() as usize).min((buf.len() - at) / CHANNELS) * CHANNELS;
            let old = &mut buf[at..at + n];
            self.remember(old);
            let mut new = [0.0; BUF];
            let new = &mut new[..n];
            new.copy_from_slice(old);
            let [a, b] = &mut self.f;
            let (heard, next) = if self.live == 0 { (a, b) } else { (b, a) };
            heard.process(old)?;
            next.process(new)?;
            for (o, w) in old
                .chunks_exact_mut(CHANNELS)
                .zip(new.chunks_exact(CHANNELS))
            {
                let g = self.fade.next_value();
                for c in 0..CHANNELS {
                    o[c] += g * (w[c] - o[c]);
                }
            }
            at += n;
            if self.fade.left() == 0 {
                self.live = 1 - self.live;
                self.aim();
            }
        }
        let rest = &mut buf[at..];
        self.remember(rest);
        self.f[self.live].process(rest)
    }

    pub(crate) fn clear(&mut self) {
        self.f.iter_mut().for_each(DjFilter::reset);
        self.fade.reset(1.0);
        self.past.fill(0.0);
        (self.live, self.want, self.at, self.pos, self.heard) = (0, 0.0, 0.0, 0, 0);
    }
}

/// Sampler pads: their sounds, the grid a hit waits for, and their level.
struct Pads {
    s: Sampler,
    snap: f64,
    level: Glide,
}

/// The drum machine: a sound for each row, the steps, and the level.
struct Drums {
    s: Sampler,
    steps: Steps,
    level: Glide,
}

/// An effects unit that is off or removed hears silence (in `buf`) until it is at rest, so that it
/// is clean when it is on or added again.
fn rest(f: &mut FxUnit, buf: &mut [f64]) {
    if !f.idle() {
        buf.fill(0.0);
        let _ = f.process(buf);
    }
}

/// Multiplies interleaved stereo `out` by the glide, frame by frame.
fn level(out: &mut [f64], g: &mut Glide) {
    for f in out.chunks_exact_mut(CHANNELS) {
        let v = g.next_value();
        f[0] *= v;
        f[1] *= v;
    }
}

/// The headphones, kept by the output block: what they hear of the cue mix (the sum of every
/// block's cue send) and of the master, their level, their limiter, and the route of channels 1 and 2.
struct Phones {
    /// mixing-core's crossfader: input a the cue mix, input b the master.
    blend: Crossfader,
    level: Glide,
    /// 0 the master in stereo on channels 1 and 2, 1 Split; a change crossfades.
    route: Glide,
    /// The cue mix of the last frames, a limiter's look-ahead long (interleaved), and the frame to
    /// write next. The master leaves the limiter nearest the output that much later than it went
    /// in, so the cue mix is delayed by as much, by that limiter's on/off glide
    /// ([`Engine::lookahead`]): a cued block is then heard in line with itself in the master.
    line: Vec<f64>,
    at: usize,
    /// The headphones' own limiter, after their level: no sample of theirs passes the ceiling.
    limiter: Limiter,
}

/// A limiter as every limiter of the engine is: the ceiling, look-ahead and release of mixing-core.
fn limiter(sample_rate: u32) -> Result<Limiter, MixError> {
    Limiter::new(
        sample_rate,
        CHANNELS,
        LIMITER_CEILING_DB,
        LOOKAHEAD_SECONDS,
        RELEASE_SECONDS,
    )
}

enum Unit {
    Output(Box<Phones>),
    Tone(Tone),
    Deck(Box<Deck>),
    Gain(Glide),
    Split(Box<ThreeBandEq>),
    Crossfader(Box<Crossfader>),
    /// The limiter and, once removed, the silent frames fed to it since ([`AT_REST`] when done).
    Limiter(Box<Limiter>, usize),
    Filter(Box<Filter>),
    Pads(Box<Pads>),
    Drums(Box<Drums>),
    Synth(Box<Synth>),
    /// mixing-core's effects unit: a message never snaps its controls, not even in the frame the
    /// block is added, so what enters its memory always fades in. Adding it silences its memory and
    /// ends its glides, which is silent: a block is removed only once it is off, so its send rests
    /// at 0. Off or removed it hears silence until it is at rest.
    Fx(Box<FxUnit>),
    /// The looper (looper.rs): its layers, its turns on a copy of the desk's clock, its take.
    Looper(Box<Looper>),
}

const BANDS: [Band; 3] = [Band::Low, Band::Mid, Band::High];

impl Unit {
    fn new(kind: Kind, sample_rate: u32, limits: &Limits, glide: u32) -> Result<Self, MixError> {
        Ok(match kind {
            Kind::Output => {
                let limiter = limiter(sample_rate)?;
                Unit::Output(Box::new(Phones {
                    blend: Crossfader::new(sample_rate, CHANNELS)?,
                    level: Glide::new(1.0, glide),
                    route: Glide::new(0.0, glide),
                    line: vec![0.0; limiter.latency() * CHANNELS],
                    at: 0,
                    limiter,
                }))
            }
            Kind::Tone => Unit::Tone(Tone {
                phase: 0.0,
                step: 0.0,
                level: Glide::new(0.0, glide),
            }),
            Kind::Deck => Unit::Deck(Box::new(Deck::new(
                limits.track_samples,
                glide,
                key_stage(sample_rate)?,
            )?)),
            Kind::Gain => Unit::Gain(Glide::new(1.0, glide)),
            Kind::Split => Unit::Split(Box::new(ThreeBandEq::new(sample_rate, CHANNELS)?)),
            Kind::Crossfader => Unit::Crossfader(Box::new(Crossfader::new(sample_rate, CHANNELS)?)),
            Kind::Limiter => Unit::Limiter(Box::new(limiter(sample_rate)?), AT_REST),
            Kind::Filter => Unit::Filter(Box::new(Filter::new(sample_rate, glide)?)),
            Kind::Pads => Unit::Pads(Box::new(Pads {
                s: Sampler::new(PAD_SOUNDS, PAD_VOICES, limits.sound_samples, glide),
                snap: 0.0,
                level: Glide::new(0.0, glide),
            })),
            Kind::Drums => Unit::Drums(Box::new(Drums {
                // Two voices a row: a hit and the one it fades out.
                s: Sampler::new(DRUM_ROWS, 2 * DRUM_ROWS, limits.sound_samples, glide),
                steps: Steps::new(),
                level: Glide::new(0.0, glide),
            })),
            Kind::Synth => Unit::Synth(Box::new(Synth::new(sample_rate, glide)?)),
            Kind::Fx => Unit::Fx(Box::new(FxUnit::new(sample_rate, CHANNELS)?)),
            Kind::Looper => Unit::Looper(Box::new(Looper::new(glide))),
        })
    }

    /// The sampler of pads or a drum machine.
    fn sampler(&mut self) -> Option<&mut Sampler> {
        match self {
            Unit::Pads(p) => Some(&mut p.s),
            Unit::Drums(d) => Some(&mut d.s),
            _ => None,
        }
    }

    /// The fourth number of the block's reading: a deck's place in its track, the step the
    /// drum machine played last (-1 at rest), the engine frame on which the newest hit of the
    /// pads or note of the synth began to sound, the first frame of a looper's turn or of the take
    /// that waits (-1 with no loop); 0 for the rest (the output's is the clock's).
    fn place(&self) -> f64 {
        match self {
            Unit::Deck(d) => d.here(),
            Unit::Drums(d) => f64::from(d.steps.now),
            Unit::Pads(p) => p.s.started as f64,
            Unit::Synth(s) => s.started as f64,
            Unit::Fx(f) => f.sweep(),
            Unit::Looper(l) => l.place(),
            _ => 0.0,
        }
    }

    /// The ninth number of the block's reading: a looper's layers (the layers it keeps, negative
    /// while the newest is a take: [`Looper::state`]); 0 for the rest.
    fn state(&self) -> f64 {
        match self {
            Unit::Looper(l) => l.state(),
            _ => 0.0,
        }
    }

    /// A source that is off and at rest: its voices stop at once (nothing is heard of them),
    /// and the drum machine finds its next step from the clock when it is on again.
    fn rest(&mut self) {
        match self {
            Unit::Pads(p) => p.s.hush(),
            Unit::Drums(d) => {
                d.s.hush();
                d.steps.rest();
            }
            Unit::Synth(s) => s.hush(),
            _ => {}
        }
    }

    /// Sets a control of the block's own (not present, on or an input).
    /// `snap`: take the value at once instead of gliding (the block was added in this frame).
    fn set(&mut self, control: Control, v: f64, snap: bool, sample_rate: u32) -> bool {
        let glide = |g: &mut Glide| {
            if snap {
                g.reset(v)
            } else {
                g.set(v)
            }
            true
        };
        match (self, control) {
            (Unit::Tone(t), Control::Level) => glide(&mut t.level),
            (Unit::Pads(p), Control::Level) => glide(&mut p.level),
            (Unit::Drums(d), Control::Level) => glide(&mut d.level),
            (Unit::Synth(s), Control::Level) => glide(&mut s.level),
            (Unit::Looper(l), Control::Level) => glide(&mut l.level),
            (Unit::Looper(l), Control::Play) => glide(&mut l.play),
            // Record, overdub, undo and clear are applied by the engine, which knows the frame and the
            // clock (`Engine::loop_message`); here (a block's defaults) they do nothing.
            (
                Unit::Looper(_),
                Control::Record | Control::Overdub | Control::Undo | Control::Clear,
            ) => true,
            // A hit is played by the engine, which knows the frame and the clock (`Engine::hit`).
            (Unit::Pads(_), Control::Hit) => true,
            (Unit::Pads(p), Control::Snap) => {
                p.snap = v;
                true
            }
            (
                Unit::Drums(d),
                c @ (Control::Steps1 | Control::Steps2 | Control::Steps3 | Control::Steps4),
            ) => {
                d.steps.rows[(c.id() - Control::Steps1.id()) as usize] = v as u16;
                true
            }
            (Unit::Drums(d), Control::Swing) => {
                d.steps.set_swing(v);
                true
            }
            (Unit::Drums(d), Control::Mute) => {
                d.steps.mute = v as u8;
                true
            }
            (Unit::Drums(d), Control::Fill) => {
                d.steps.fill = v == 1.0;
                true
            }
            (Unit::Synth(s), Control::Filter) => s.filter.set(v),
            (Unit::Synth(s), Control::Edge) => s.filter.set_edge(v, snap),
            (Unit::Synth(s), c) => s.set(c, v, snap),
            (Unit::Tone(t), Control::Freq) => {
                t.step = v / f64::from(sample_rate);
                true
            }
            (Unit::Deck(d), c) => d.set(c, v, snap),
            (Unit::Gain(g), Control::Gain) => glide(g),
            (Unit::Split(eq), c @ (Control::Low | Control::Mid | Control::High)) => {
                let band = BANDS[(c.id() - Control::Low.id()) as usize];
                let ok = eq.set_gain(band, v).is_ok();
                if snap {
                    eq.snap();
                }
                ok
            }
            (Unit::Split(eq), c @ (Control::KillLow | Control::KillMid | Control::KillHigh)) => {
                eq.set_kill(BANDS[(c.id() - Control::KillLow.id()) as usize], v == 1.0);
                if snap {
                    eq.snap();
                }
                true
            }
            (Unit::Crossfader(x), Control::X) => {
                let ok = x.set_position(v).is_ok();
                if snap {
                    x.snap();
                }
                ok
            }
            (Unit::Filter(f), Control::Filter) => f.set(v),
            (Unit::Fx(f), Control::Effect) => {
                Effect::from_index(v as usize).is_some_and(|e| f.set_effect(e).is_ok())
            }
            (Unit::Fx(f), Control::Beats) => f.set_beats(v).is_ok(),
            (Unit::Fx(f), Control::Amount) => f.set_amount(v).is_ok(),
            (Unit::Fx(f), Control::Engage) => f.set_engaged(v == 1.0).is_ok(),
            (Unit::Filter(f), Control::Edge) => f.set_edge(v, snap),
            (Unit::Output(p), Control::Blend) => {
                let ok = p.blend.set_position(v).is_ok();
                if snap {
                    p.blend.snap();
                }
                ok
            }
            (Unit::Output(p), Control::Phones) => glide(&mut p.level),
            (Unit::Output(p), Control::Route) => glide(&mut p.route),
            (Unit::Crossfader(x), Control::Curve) => {
                x.set_curve(if v == 0.0 {
                    Curve::Smooth
                } else {
                    Curve::Sharp
                });
                if snap {
                    x.snap();
                }
                true
            }
            _ => false,
        }
    }

    /// Back to the state of a new block (filter memory, phase, position);
    /// the controls are set to their defaults separately.
    fn clear(&mut self) {
        match self {
            Unit::Tone(t) => t.phase = 0.0,
            Unit::Deck(d) => d.clear(),
            Unit::Split(eq) => eq.reset(),
            Unit::Filter(f) => f.clear(),
            Unit::Synth(s) => {
                s.hush();
                s.filter.clear();
            }
            Unit::Fx(f) => {
                f.reset();
                let _ = f.set_power(true);
            }
            Unit::Looper(l) => l.reset(),
            u => u.rest(),
        }
    }
}

struct Slot {
    kind: Kind,
    present: bool,
    added_at: u64,
    inputs: [Option<u8>; 2],
    on: Glide,
    /// The weight of inputs a and b in what an effect gives when off: 1, except
    /// while a block just added starts from some of them (`start`).
    feed: [Glide; 2],
    /// The share of its output the block sends to the cue mix (`cue`), times its on/off glide.
    cue: Glide,
    out: [f64; BUF],
    meter: BandSplit,
    level: [f64; 3],
    /// The largest absolute sample of the output since the last reading.
    peak: f64,
    /// The sum of the squares of each channel of the output since the last reading.
    power: [f64; CHANNELS],
    unit: Unit,
}

/// Buffers shared by all blocks while they are rendered one after the other.
struct Scratch {
    a: [f64; BUF],
    b: [f64; BUF],
    dry: [f64; BUF],
    wet: [f64; BUF],
    bands: [[f64; BUF]; 3],
    room: Box<Room>,
    /// The cue mix: every block's cue send, summed while the blocks render.
    cue: [f64; BUF],
    /// What the headphones hear.
    phones: [f64; BUF],
    /// A block's on/off glide, frame by frame, while it moves and the block sends to the cue mix.
    gate: [f64; BLOCK],
    /// The on/off glide of the limiter nearest the output, frame by frame (0 without one): how much
    /// of the cue mix the headphones take delayed.
    late: [f64; BLOCK],
}

/// The engine: blocks of every kind in a fixed pool, set up by [`Engine::new`],
/// changed only by messages and rendered by [`Engine::render`], which requests
/// no memory, takes no lock and handles no text.
pub struct Engine {
    sample_rate: u32,
    glide: u32,
    limits: Limits,
    frame: u64,
    since_reading: usize,
    refused: u64,
    clock: Clock,
    slots: Vec<Slot>,
    order: Vec<u8>,
    /// The limiter nearest the output on the master's way to it (found from the output upstream,
    /// [`Engine::reorder`]): its look-ahead delays the master, so the cue mix copies it.
    lookahead: Option<u8>,
    events: VecDeque<Message>,
    s: Box<Scratch>,
    /// The last rendered block, one row per channel of the output ([`OUTPUTS`]): 1 and 2 the
    /// main output (left and right), 3 and 4 the headphones (left and right).
    pub out: [[f32; BLOCK]; OUTPUTS],
    /// The master of the last rendered block, left and right, clamped to full scale as the main
    /// output is: in every route it is what channels 1 and 2 carry while the route rests at 0 (the
    /// recording tap reads it; in Split channels 1 and 2 carry the master in mono and the headphones).
    pub master: [[f32; BLOCK]; CHANNELS],
}

/// An effect that works in place: `w` takes the dry input, then `process` runs on it.
fn through(w: &mut [f64], dry: &[f64], process: impl FnOnce(&mut [f64]) -> Result<(), MixError>) {
    w.copy_from_slice(dry);
    let _ = process(w);
}

/// Copies `src` into `dst`, or silence when there is no source.
fn gather(dst: &mut [f64], src: Option<&[f64]>) {
    match src {
        Some(s) => dst.copy_from_slice(s),
        None => dst.fill(0.0),
    }
}

impl Engine {
    /// An engine at `sample_rate` with the blocks `limits` allows, all set up
    /// here (this is where memory is requested). Only the output (block 0) is
    /// present at first.
    pub fn new(sample_rate: u32, limits: Limits) -> Result<Self, SetupError> {
        if !limits.valid() {
            return Err(SetupError::Limits);
        }
        // The synth's wave tables are set up here too, once per synth.
        let glide = glide_frames(sample_rate);
        let mut slots = Vec::with_capacity(limits.blocks());
        for id in 0..limits.blocks() {
            let kind = limits.kind_of(id).ok_or(SetupError::Limits)?;
            slots.push(Slot {
                kind,
                present: id == 0,
                added_at: 0,
                inputs: [None; 2],
                on: Glide::new(if id == 0 { 1.0 } else { 0.0 }, glide),
                feed: [Glide::new(1.0, glide); 2],
                cue: Glide::new(0.0, glide),
                out: [0.0; BUF],
                meter: BandSplit::new(sample_rate, CHANNELS)?,
                level: [0.0; 3],
                peak: 0.0,
                power: [0.0; CHANNELS],
                unit: Unit::new(kind, sample_rate, &limits, glide)?,
            });
        }
        let mut e = Self {
            sample_rate,
            glide,
            limits,
            frame: 0,
            since_reading: 0,
            refused: 0,
            clock: Clock::new(sample_rate),
            slots,
            order: Vec::with_capacity(MAX_BLOCKS),
            lookahead: None,
            events: VecDeque::with_capacity(EVENT_CAP),
            s: Box::new(Scratch {
                a: [0.0; BUF],
                b: [0.0; BUF],
                dry: [0.0; BUF],
                wet: [0.0; BUF],
                bands: [[0.0; BUF]; 3],
                room: Room::new(),
                cue: [0.0; BUF],
                phones: [0.0; BUF],
                gate: [0.0; BLOCK],
                late: [0.0; BLOCK],
            }),
            out: [[0.0; BLOCK]; OUTPUTS],
            master: [[0.0; BLOCK]; CHANNELS],
        };
        for id in 0..e.slots.len() {
            e.defaults(id);
        }
        e.reorder();
        Ok(e)
    }

    /// Sets up an engine, loads the tracks and queues the messages: the
    /// native side of the script test. Messages that the queue refuses are an error.
    pub fn with_script(
        sample_rate: u32,
        limits: Limits,
        tracks: &[TrackInput],
        messages: &[Message],
    ) -> Result<Self, String> {
        let mut e = Self::new(sample_rate, limits).map_err(|e| e.to_string())?;
        for t in tracks {
            let ch = t.channels.max(1);
            let loaded = e.load(t.block, t.pcm.len() / ch, ch, t.sample_rate)
                && t.pcm
                    .chunks(SEG_SAMPLES / ch * ch)
                    .all(|c| e.append(t.block, c));
            if !loaded {
                return Err(format!("the track for block {} does not load", t.block));
            }
        }
        for (i, m) in messages.iter().enumerate() {
            if !e.send(*m) {
                return Err(format!("message {} was refused: {m:?}", i + 1));
            }
        }
        Ok(e)
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The limits the engine was made with.
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// The glide time of every switch and control, in frames.
    pub fn glide_frames(&self) -> u32 {
        self.glide
    }

    /// Frames rendered so far: the engine's clock.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Messages refused when they came to be applied (adding a block that is
    /// there, removing one that is still on or still read, a loop in the wiring).
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// The number of blocks.
    pub fn blocks(&self) -> usize {
        self.slots.len()
    }

    /// The kind of block `block`.
    pub fn kind(&self, block: usize) -> Option<Kind> {
        self.slots.get(block).map(|s| s.kind)
    }

    /// True when block `block` is present.
    pub fn is_present(&self, block: usize) -> bool {
        self.slots.get(block).is_some_and(|s| s.present)
    }

    /// The blocks feeding inputs a and b of block `block`.
    pub fn inputs(&self, block: usize) -> [Option<usize>; 2] {
        self.slots
            .get(block)
            .map_or([None; 2], |s| s.inputs.map(|i| i.map(usize::from)))
    }

    /// The desk's place in beats now (its clock: the output's `tempo` and `beat`).
    pub fn beat(&self) -> f64 {
        self.clock.beat_at(self.frame)
    }

    /// The play position of deck `block`, in track frames.
    pub fn position(&self, block: usize) -> Option<f64> {
        match &self.slots.get(block)?.unit {
            Unit::Deck(d) => Some(d.here()),
            _ => None,
        }
    }

    /// The order the present blocks are rendered in: each after its inputs.
    pub fn order(&self) -> impl Iterator<Item = usize> + '_ {
        self.order.iter().map(|&b| b as usize)
    }

    /// Queues "set `control` of `block` to `value` at `frame`". Returns false,
    /// and changes nothing, when the block or control does not exist, the
    /// block's kind has no such control, the value is out of range or the
    /// queue is full. Whether the change fits the engine's state then (a block
    /// to add must be absent, say) is checked when it is applied ([`Engine::refused`]).
    pub fn event(&mut self, frame: u64, block: usize, control: u32, value: f64) -> bool {
        let (Some(kind), Some(c)) = (self.kind(block), Control::from_id(control)) else {
            return false;
        };
        if !c.applies_to(kind) || !c.accepts(value) || self.events.len() == EVENT_CAP {
            return false;
        }
        let frame = match c {
            Control::Seek | Control::Shift => self.jump_start(frame),
            _ => frame,
        };
        // Sorted by frame; messages for the same frame keep their order.
        let at = self
            .events
            .iter()
            .rposition(|e| e.frame <= frame)
            .map_or(0, |i| i + 1);
        self.events.insert(
            at,
            Message {
                frame,
                block,
                control: c,
                value,
            },
        );
        true
    }

    /// The frame a deck's `seek` or `shift` for `frame` is applied on, so that it lands on `frame`:
    /// the place it goes to plays at full level there. Two glides before (the fade-out, then the
    /// switch to the place less one glide of track, then the fade-in), or now when that has passed
    /// (frame 0 is at once): it then lands two glides from now, the place it goes to still at full
    /// level. One rule for every jump: a cue point, a loop roll's repeat and its return.
    fn jump_start(&self, frame: u64) -> u64 {
        let lead = 2 * u64::from(glide_frames(self.sample_rate));
        frame.saturating_sub(lead).max(self.frame)
    }

    /// [`Engine::event`] for a [`Message`].
    pub fn send(&mut self, m: Message) -> bool {
        self.event(m.frame, m.block, m.control.id(), m.value)
    }

    /// The frame of the last queued message that names a block `m` names (its
    /// own block, or the block a wiring feeds from), or 0 when none does. A
    /// host that starts a batch no earlier than this for every message in it
    /// keeps batches in the order they were sent: a later batch never lands
    /// before what an earlier one still has queued for the same blocks (the
    /// rewiring a removal sends one glide later, say).
    pub fn wait(&self, m: &Message) -> u64 {
        self.events
            .iter()
            .rev()
            .find(|q| q.shares_a_block(m))
            .map_or(0, |q| q.frame)
    }

    fn deck(&mut self, block: usize) -> Option<&mut Deck> {
        match &mut self.slots.get_mut(block)?.unit {
            Unit::Deck(d) => Some(d),
            _ => None,
        }
    }

    /// True when deck `block` can be heard: present, not off, and playing or fading.
    fn sounding(&self, block: usize) -> bool {
        self.slots.get(block).is_some_and(|s| {
            s.present && !s.on.rests_at(0.0) && matches!(&s.unit, Unit::Deck(d) if d.sounding())
        })
    }

    /// Sets up room in deck `block` for a track of `frames` frames of
    /// `channels` channels, beforehand: loading a track up to that size then
    /// requests no memory. False when memory runs out or it is over the limit.
    pub fn reserve(&mut self, block: usize, frames: usize, channels: usize) -> bool {
        self.deck(block)
            .is_some_and(|d| d.track.reserve(frames.saturating_mul(channels)))
    }

    fn looper(&mut self, block: usize) -> Option<&mut Looper> {
        match &mut self.slots.get_mut(block)?.unit {
            Unit::Looper(l) => Some(l),
            _ => None,
        }
    }

    /// Makes room in looper `block` for `frames` frames in the next of its layers that has less
    /// (call it once per layer, [`LOOP_LAYERS`](crate::LOOP_LAYERS) times, outside the render: this
    /// is where the memory is requested; a host calls it when the looper is added). The room stays
    /// when the looper is removed. False for a block that is no looper, more than the limits'
    /// `loop_samples`, or when memory runs out.
    pub fn reserve_layer(&mut self, block: usize, frames: usize) -> bool {
        let most = self.limits.loop_samples / CHANNELS;
        frames <= most && self.looper(block).is_some_and(|l| l.reserve(frames))
    }

    /// The frames every layer of looper `block` has room for (0 for any other block).
    pub fn loop_room(&self, block: usize) -> usize {
        match self.slots.get(block).map(|s| &s.unit) {
            Some(Unit::Looper(l)) => l.room(),
            _ => 0,
        }
    }

    /// Layer `layer` of looper `block` as recorded so far (interleaved stereo), while it holds one.
    pub fn loop_layer(&self, block: usize, layer: usize) -> Option<&[f32]> {
        match &self.slots.get(block)?.unit {
            Unit::Looper(l) => l.layer(layer),
            _ => None,
        }
    }

    /// Starts loading a track of `frames` frames of 1 or 2 channels at
    /// `track_rate` Hz into deck `block`, at position 0. The old track is
    /// dropped and its memory kept. Refused while the deck can be heard (pause
    /// it first, so that the change makes no click) and for a track rate more
    /// than [`MAX_RATE_RATIO`] times off the engine's. Requests no memory.
    pub fn load(&mut self, block: usize, frames: usize, channels: usize, track_rate: f64) -> bool {
        let ratio = track_rate / f64::from(self.sample_rate);
        let ok_ratio = (1.0 / MAX_RATE_RATIO..=MAX_RATE_RATIO).contains(&ratio);
        if self.sounding(block) || !ok_ratio {
            return false;
        }
        self.deck(block)
            .is_some_and(|d| d.load(frames, channels, ratio))
    }

    /// Appends interleaved 16-bit samples to the track loading in deck
    /// `block`. The deck can play while it loads. Memory is requested only
    /// when the track outgrows the pieces the deck has: one 64 KB piece at a time.
    pub fn append(&mut self, block: usize, pcm: &[i16]) -> bool {
        if let Some(s) = self.slots.get_mut(block).and_then(|s| s.unit.sampler()) {
            let at = s.loading;
            return s.sounds[at].append(pcm);
        }
        self.deck(block).is_some_and(|d| d.track.append(pcm))
    }

    /// Channels of the track in deck `block`, or of the sound loading in pads
    /// or a drum machine `block` (0 when none).
    pub fn channels(&self, block: usize) -> usize {
        match self.slots.get(block).map(|s| &s.unit) {
            Some(Unit::Deck(d)) => d.track.channels,
            Some(Unit::Pads(p)) => p.s.sounds[p.s.loading].channels,
            Some(Unit::Drums(d)) => d.s.sounds[d.s.loading].channels,
            _ => 0,
        }
    }

    /// Starts loading sound `sound` of pads or a drum machine `block`: `frames`
    /// frames of 1 or 2 channels at the engine's own rate (`sound_rate`; a sound
    /// at another rate is refused: the page converts it, so that a hit stays
    /// exact to the frame). Then [`Engine::append`] fills it. Refused while that
    /// sound plays or waits to play. Requests no memory until it is filled.
    pub fn load_sound(
        &mut self,
        block: usize,
        sound: usize,
        frames: usize,
        channels: usize,
        sound_rate: f64,
    ) -> bool {
        let rate = f64::from(self.sample_rate);
        let Some(s) = self.slots.get_mut(block).and_then(|s| s.unit.sampler()) else {
            return false;
        };
        if sound >= s.sounds.len() || sound_rate != rate || !s.quiet(sound) {
            return false;
        }
        s.loading = sound;
        s.sounds[sound].start(frames, channels)
    }

    /// Renders `n` frames (at most [`BLOCK`]) into [`Engine::out`]. Messages
    /// take effect on their exact frame: the block is split there.
    pub fn render(&mut self, n: usize) {
        let n = n.min(BLOCK);
        let mut done = 0;
        while done < n {
            while let Some(m) = self
                .events
                .front()
                .copied()
                .filter(|m| m.frame <= self.frame)
            {
                self.events.pop_front();
                if !self.apply(m) {
                    self.refused += 1;
                }
            }
            let until = self.events.front().map_or(u64::MAX, |m| m.frame);
            let len = ((n - done) as u64).min(until - self.frame) as usize;
            self.run(done, len);
            self.frame += len as u64;
            done += len;
        }
        self.since_reading += n;
    }

    /// Renders `frames` more frames and appends them to `out`, interleaved stereo.
    pub fn render_into(&mut self, frames: usize, out: &mut Vec<f32>) {
        let mut left = frames;
        while left > 0 {
            let n = left.min(BLOCK);
            self.render(n);
            for (&l, &r) in self.out[0][..n].iter().zip(&self.out[1][..n]) {
                out.extend([l, r]);
            }
            left -= n;
        }
    }

    /// Renders `frames` more frames and appends the master ([`Engine::master`]) to `out`, interleaved stereo.
    pub fn render_master_into(&mut self, frames: usize, out: &mut Vec<f32>) {
        let mut left = frames;
        while left > 0 {
            let n = left.min(BLOCK);
            self.render(n);
            for (&l, &r) in self.master[0][..n].iter().zip(&self.master[1][..n]) {
                out.extend([l, r]);
            }
            left -= n;
        }
    }

    /// Numbers in one reading: `1 + READING_STRIDE · blocks`.
    pub fn reading_len(&self) -> usize {
        1 + READING_STRIDE * self.slots.len()
    }

    /// Takes the readings since the last take into `out` (at least
    /// [`Engine::reading_len`] long): the engine frame, then per block the RMS
    /// level of the low, mid and high band of its output, for a deck its play
    /// position in track frames (other kinds: see `Unit::place`), the largest
    /// absolute sample of its output (above 1 is over full scale), the RMS level
    /// of its whole output, the RMS level of its left and of its right channel
    /// (a master's two meters), and its state (a looper's layers, negative while
    /// the newest is a take; 0 for other kinds). The bands' powers do not add up to the whole
    /// where two bands overlap (each carries half the sound at a crossover), so
    /// the whole is measured on its own.
    pub fn readings(&mut self, out: &mut [f64]) {
        if out.len() < self.reading_len() {
            return;
        }
        out[0] = self.frame as f64;
        let n = self.since_reading.max(1) as f64;
        for (slot, r) in self
            .slots
            .iter_mut()
            .zip(out[1..].chunks_exact_mut(READING_STRIDE))
        {
            for (v, level) in r.iter_mut().zip(&mut slot.level) {
                *v = (*level / n).sqrt();
                *level = 0.0;
            }
            r[3] = match &slot.unit {
                Unit::Output(_) => self.clock.beat_at(self.frame),
                u => u.place(),
            };
            r[4] = std::mem::take(&mut slot.peak);
            let [left, right] = std::mem::take(&mut slot.power);
            r[5] = ((left + right) / (2.0 * n)).sqrt();
            r[6] = (left / n).sqrt();
            r[7] = (right / n).sqrt();
            r[8] = slot.unit.state();
        }
        self.since_reading = 0;
    }

    /// Applies one message at its frame; false when the state refuses it.
    fn apply(&mut self, m: Message) -> bool {
        let id = m.block;
        match m.control {
            Control::Present if m.value == 1.0 => self.add(id),
            Control::Present => self.remove(id),
            _ if !self.slots[id].present => false,
            Control::On => {
                let slot = &mut self.slots[id];
                if slot.on.target() != m.value {
                    slot.on.set(m.value);
                    // An effects unit switched off takes its effects out over the same glide, so
                    // that its memory stops growing and rings out unheard; a looper switched off
                    // cancels its take.
                    match &mut slot.unit {
                        Unit::Fx(f) => {
                            let _ = f.set_power(m.value == 1.0);
                        }
                        Unit::Looper(l) if m.value == 0.0 => {
                            l.cancel();
                        }
                        _ => {}
                    }
                    // A block still starting from some of its inputs takes them all back now.
                    for f in slot.feed.iter_mut().filter(|f| !f.rests_at(1.0)) {
                        f.set_after(1.0, 0);
                    }
                }
                true
            }
            Control::Start => self.start(id, m.value as u8),
            Control::Tempo => {
                self.clock.set_tempo(m.value, self.frame);
                true
            }
            Control::Beat => {
                // The place at the message's frame. One that arrives after its frame has passed (a
                // page held up past it) counts on from that frame, so the place is still right; a
                // frame of 0 means at once.
                let from = if m.frame > 0 && m.frame < self.frame {
                    m.frame
                } else {
                    self.frame
                };
                self.clock.set_beat(m.value, from);
                true
            }
            Control::Hit => self.hit(id, m.value),
            Control::Record | Control::Overdub | Control::Undo | Control::Clear => {
                self.loop_message(id, m.control, m.value)
            }
            Control::Cue => {
                let snap = self.slots[id].added_at == self.frame;
                let cue = &mut self.slots[id].cue;
                if snap {
                    cue.reset(m.value);
                } else {
                    cue.set(m.value);
                }
                true
            }
            Control::InA => self.wire(id, 0, m.value),
            Control::InB => self.wire(id, 1, m.value),
            c => {
                let snap = self.slots[id].added_at == self.frame;
                self.slots[id].unit.set(c, m.value, snap, self.sample_rate)
            }
        }
    }

    /// Pads `id` play sound `v` (none for -1): at once, or on the first frame of the
    /// desk's next snapped beat. A block that is switched off plays nothing.
    fn hit(&mut self, id: usize, v: f64) -> bool {
        let (frame, clock) = (self.frame, self.clock);
        let slot = &mut self.slots[id];
        let Unit::Pads(p) = &mut slot.unit else {
            return false;
        };
        if v >= 0.0 && slot.on.target() != 0.0 {
            let wait = if p.snap > 0.0 {
                clock.snap(frame, p.snap) - frame
            } else {
                0
            };
            p.s.start(v as usize, wait, 1.0);
        }
        true
    }

    /// Looper `id`: record, overdub, undo or clear at this frame (0 does nothing). Record and overdub
    /// are refused while it is switched off.
    fn loop_message(&mut self, id: usize, control: Control, v: f64) -> bool {
        let (frame, clock) = (self.frame, self.clock);
        let slot = &mut self.slots[id];
        let on = slot.on.target() != 0.0;
        let Unit::Looper(l) = &mut slot.unit else {
            return false;
        };
        v == 0.0
            || match control {
                Control::Record => on && l.record(v, frame, &clock),
                Control::Overdub => on && l.overdub(frame),
                Control::Undo => l.undo(),
                _ => {
                    l.clear();
                    true
                }
            }
    }

    /// Every control of the block's own back to its default, at once.
    fn defaults(&mut self, id: usize) {
        let slot = &mut self.slots[id];
        slot.unit.clear();
        slot.cue.reset(0.0);
        for c in Control::ALL {
            if c.applies_to(slot.kind)
                && !matches!(
                    c,
                    Control::Present
                        | Control::On
                        | Control::InA
                        | Control::InB
                        | Control::Start
                        | Control::Cue
                )
            {
                slot.unit.set(c, c.spec().default, true, self.sample_rate);
            }
        }
    }

    /// Adds a block: it starts off (its output is exactly its dry input, or
    /// silence; or the inputs a `start` in the same frame names) and fades in
    /// over the glide, after the length of its delay line if it has one.
    fn add(&mut self, id: usize) -> bool {
        let frame = self.frame;
        let slot = &mut self.slots[id];
        if slot.present {
            return false;
        }
        slot.present = true;
        slot.added_at = frame;
        slot.inputs = [None; 2];
        // A block with a delay line (the limiter's look-ahead) first holds off
        // for that long, so that its line is full of the sound before it fades
        // in: an empty line would start the delayed sound with a jump.
        let hold = match &slot.unit {
            Unit::Limiter(l, _) => l.latency() as u32,
            _ => 0,
        };
        slot.on.reset(0.0);
        slot.on.set_after(1.0, hold);
        slot.feed.iter_mut().for_each(|f| f.reset(1.0));
        slot.meter.reset();
        slot.level = [0.0; 3];
        slot.peak = 0.0;
        slot.power = [0.0; CHANNELS];
        self.defaults(id);
        self.reorder();
        true
    }

    /// In the frame block `id` is added: it fades in from the inputs in `mask`
    /// (bit 0 input a, bit 1 input b) instead of both, so that a reader that
    /// heard only one of them, or nothing, hears no jump. Each input left out
    /// joins over the glide once the block has faded in (it is not heard then).
    /// Refused in any later frame.
    fn start(&mut self, id: usize, mask: u8) -> bool {
        let frame = self.frame;
        let slot = &mut self.slots[id];
        if slot.added_at != frame {
            return false;
        }
        let wait = slot.on.left();
        for (q, f) in slot.feed.iter_mut().enumerate() {
            if mask & (1 << q) == 0 {
                f.reset(0.0);
                f.set_after(1.0, wait);
            } else {
                f.reset(1.0);
            }
        }
        true
    }

    /// Removes a block that is fully off and that no present block reads.
    fn remove(&mut self, id: usize) -> bool {
        let read = self
            .slots
            .iter()
            .any(|s| s.present && s.inputs.contains(&Some(id as u8)));
        let slot = &mut self.slots[id];
        if !slot.present || !slot.on.rests_at(0.0) || read {
            return false;
        }
        slot.present = false;
        if let Unit::Limiter(_, fed) = &mut slot.unit {
            *fed = 0;
        }
        self.reorder();
        true
    }

    /// Feeds block `id`'s input `port` from block `value` (-1: from nothing).
    fn wire(&mut self, id: usize, port: usize, value: f64) -> bool {
        let src = if value < 0.0 {
            None
        } else {
            let s = value as usize;
            if s >= self.slots.len() || !self.slots[s].present || self.reaches(s, id) {
                return false;
            }
            Some(s as u8)
        };
        self.slots[id].inputs[port] = src;
        self.reorder();
        true
    }

    /// True when `to` is `from` or lies upstream of it: wiring `from` into `to` would close a loop.
    fn reaches(&self, from: usize, to: usize) -> bool {
        let mut stack = [0u8; 2 * MAX_BLOCKS + 1];
        let (mut top, mut seen) = (1, 0u64);
        stack[0] = from as u8;
        while top > 0 {
            top -= 1;
            let b = stack[top] as usize;
            if b == to {
                return true;
            }
            if seen & (1 << b) != 0 {
                continue;
            }
            seen |= 1 << b;
            for i in self.slots[b].inputs.into_iter().flatten() {
                stack[top] = i;
                top += 1;
            }
        }
        false
    }

    /// The render order: every present block after the blocks it reads (Kahn's method).
    fn reorder(&mut self) {
        let mut waiting = [0u8; MAX_BLOCKS];
        for (w, s) in waiting.iter_mut().zip(&self.slots) {
            *w = s.inputs.iter().flatten().count() as u8;
        }
        self.order.clear();
        for (i, s) in self.slots.iter().enumerate() {
            if s.present && waiting[i] == 0 {
                self.order.push(i as u8);
            }
        }
        let mut k = 0;
        while k < self.order.len() {
            let u = self.order[k];
            k += 1;
            for (v, s) in self.slots.iter().enumerate() {
                if !s.present {
                    continue;
                }
                let hits = s.inputs.iter().filter(|&&i| i == Some(u)).count() as u8;
                if hits > 0 {
                    waiting[v] -= hits;
                    if waiting[v] == 0 {
                        self.order.push(v as u8);
                    }
                }
            }
        }
        // The limiter nearest the output: from the output upstream, breadth first.
        self.lookahead = None;
        let mut queue = [0u8; MAX_BLOCKS];
        let (mut head, mut tail, mut seen) = (0, 1, 1u64);
        while head < tail {
            let b = queue[head] as usize;
            head += 1;
            if self.slots[b].kind == Kind::Limiter {
                self.lookahead = Some(b as u8);
                break;
            }
            for i in self.slots[b].inputs.into_iter().flatten() {
                if seen & (1 << i) == 0 {
                    seen |= 1 << i;
                    queue[tail] = i;
                    tail += 1;
                }
            }
        }
    }

    /// Renders `len` frames of every present block, then the removed limiters
    /// that are still coming to rest, and writes the output at `at`.
    fn run(&mut self, at: usize, len: usize) {
        let m = len * CHANNELS;
        self.s.cue[..m].fill(0.0);
        // without a limiter before the output the cue mix is not delayed (one fills it while it renders)
        self.s.late[..len].fill(0.0);
        for k in 0..self.order.len() {
            let id = self.order[k] as usize;
            self.process(id, m);
        }
        // A removed limiter is fed silence until its delay line is empty and
        // its gain is back at exactly 1, so that it is clean when added again.
        // A removed effects unit hears silence until it is at rest, so that it is clean when added again.
        for slot in self.slots.iter_mut().filter(|s| !s.present) {
            if let Unit::Fx(f) = &mut slot.unit {
                rest(f, &mut self.s.wet[..m]);
                continue;
            }
            let Unit::Limiter(l, fed) = &mut slot.unit else {
                continue;
            };
            if *fed != AT_REST {
                let buf = &mut self.s.wet[..m];
                buf.fill(0.0);
                let _ = l.process(buf);
                *fed += len;
                if *fed >= l.latency() && l.gain() == 1.0 {
                    *fed = AT_REST;
                }
            }
        }
        self.output(at, m);
    }

    /// Writes `m` samples of the output at `at`: the master (the output block's sound) on
    /// channels 1 and 2, or in Split the master and the headphones each summed to mono; the
    /// headphones on channels 3 and 4: the cue mix, delayed as the master is by the limiter
    /// nearest the output, blended with the master, at their level, through their own limiter.
    /// While the route rests at 0, channels 1 and 2 are the master exactly as without headphones.
    /// The master itself, clamped the same way, goes to [`Engine::master`] in every route.
    fn output(&mut self, at: usize, m: usize) {
        let Self {
            slots,
            s,
            out,
            master: rows,
            ..
        } = self;
        let slot = &mut slots[0];
        let Unit::Output(p) = &mut slot.unit else {
            return;
        };
        let master = &slot.out[..m];
        let (cue, phones) = (&mut s.cue[..m], &mut s.phones[..m]);
        // Exact at both ends: the cue mix as it is while that limiter is off, a look-ahead later while it is on.
        let look = p.line.len() / CHANNELS;
        for (f, &w) in cue.chunks_exact_mut(CHANNELS).zip(&s.late) {
            let d = p.at * CHANNELS;
            for (v, kept) in f.iter_mut().zip(&mut p.line[d..d + CHANNELS]) {
                let late = std::mem::replace(kept, *v);
                *v = w * late + (1.0 - w) * *v;
            }
            p.at = (p.at + 1) % look;
        }
        let _ = p.blend.process(cue, master, phones);
        for f in phones.chunks_exact_mut(CHANNELS) {
            let g = p.level.next_value();
            f[0] *= g;
            f[1] *= g;
        }
        let _ = p.limiter.process(phones);
        let [l, r, pl, pr] = out;
        let to = |v: f64| v.clamp(-1.0, 1.0) as f32;
        let [ml, mr] = rows;
        for (i, f) in master.chunks_exact(CHANNELS).enumerate() {
            ml[at + i] = to(f[0]);
            mr[at + i] = to(f[1]);
        }
        if p.route.rests_at(0.0) {
            l[at..at + m / CHANNELS].copy_from_slice(&ml[at..at + m / CHANNELS]);
            r[at..at + m / CHANNELS].copy_from_slice(&mr[at..at + m / CHANNELS]);
        } else {
            for (i, (f, h)) in master
                .chunks_exact(CHANNELS)
                .zip(phones.chunks_exact(CHANNELS))
                .enumerate()
            {
                let k = p.route.next_value();
                let (mono, ears) = (0.5 * (f[0] + f[1]), 0.5 * (h[0] + h[1]));
                // exact at both ends: the master's channel at 0, the mono sum at 1
                l[at + i] = to((1.0 - k) * f[0] + k * mono);
                r[at + i] = to((1.0 - k) * f[1] + k * ears);
            }
        }
        for (i, h) in phones.chunks_exact(CHANNELS).enumerate() {
            pl[at + i] = to(h[0]);
            pr[at + i] = to(h[1]);
        }
    }

    /// Renders `m` samples of block `id` into its output and meters them.
    fn process(&mut self, id: usize, m: usize) {
        let Self {
            slots,
            s,
            clock,
            frame,
            lookahead,
            ..
        } = self;
        let frame = *frame;
        let [ia, ib] = slots[id].inputs;
        gather(&mut s.a[..m], ia.map(|i| &slots[i as usize].out[..m]));
        gather(&mut s.b[..m], ib.map(|i| &slots[i as usize].out[..m]));
        for ((d, &a), &b) in s.dry[..m].iter_mut().zip(&s.a[..m]).zip(&s.b[..m]) {
            *d = a + b;
        }
        let slot = &mut slots[id];
        let len = m / CHANNELS;
        // A source runs only while it is on or fading out: once off it stands still.
        let active = match (slot.kind.is_source(), slot.on.target() == 0.0) {
            (true, true) => (slot.on.left() as usize).min(len),
            _ => len,
        };
        let (dry, wet) = (&s.dry[..m], &mut s.wet[..m]);
        wet[active * CHANNELS..].fill(0.0);
        let w = &mut wet[..active * CHANNELS];
        match &mut slot.unit {
            Unit::Output(_) => w.copy_from_slice(dry),
            Unit::Tone(t) => t.render(w),
            Unit::Deck(d) => d.render(w, &mut s.room),
            Unit::Gain(g) => {
                for (o, i) in w.chunks_exact_mut(CHANNELS).zip(dry.chunks_exact(CHANNELS)) {
                    let v = g.next_value();
                    o[0] = i[0] * v;
                    o[1] = i[1] * v;
                }
            }
            Unit::Split(eq) => through(w, dry, |b| eq.process(b)),
            Unit::Crossfader(x) => {
                let _ = x.process(&s.a[..m], &s.b[..m], w);
            }
            Unit::Limiter(l, _) => through(w, dry, |b| l.process(b)),
            Unit::Filter(f) => through(w, dry, |b| f.process(b)),
            Unit::Pads(p) => {
                p.s.render(w, s.room.window(), frame);
                level(w, &mut p.level);
            }
            Unit::Drums(d) => {
                let Drums {
                    s: voices, steps, ..
                } = &mut **d;
                steps.run(clock, frame, active, |row, wait, g| {
                    voices.start(row, wait, g)
                });
                voices.render(w, s.room.window(), frame);
                level(w, &mut d.level);
            }
            Unit::Synth(syn) => {
                let _ = syn.render(w, frame);
            }
            Unit::Looper(l) => l.render(dry, w, frame, clock),
            Unit::Fx(f) => {
                // The desk's one tempo; under the effects' slowest they keep time at it.
                let _ = f.set_bpm(clock.tempo().max(mixing_core::FX_MIN_BPM));
                if slot.on.rests_at(0.0) {
                    // Off, it gives its dry input; its memory hears silence until it is at rest.
                    rest(f, w);
                } else {
                    through(w, dry, |b| f.process(b));
                }
            }
        }
        // A source that is off and at rest stops its voices (nothing is heard of them).
        if active < len {
            slot.unit.rest();
        }
        // What the block gives when off: silence for a source and the output
        // (`passes` false); for an effect its inputs, each by its weight: both
        // whole, its dry input, unless it was just added and starts from some of them.
        let passes = slot.kind.off_is_dry();
        let off = if !passes || slot.feed.iter().all(|f| f.rests_at(1.0)) {
            dry
        } else {
            let [fa, fb] = &mut slot.feed;
            for (a, b) in s.a[..m]
                .chunks_exact_mut(CHANNELS)
                .zip(s.b[..m].chunks_exact(CHANNELS))
            {
                let (wa, wb) = (fa.next_value(), fb.next_value());
                for c in 0..CHANNELS {
                    a[c] = wa * a[c] + wb * b[c];
                }
            }
            &s.a[..m]
        };
        // The on/off glide: a straight crossfade between the block's sound and that.
        let out = &mut slot.out[..m];
        let sends = !slot.cue.rests_at(0.0);
        // The on/off glide as it is for the cue send: 1 or 0 while it rests, else frame by frame in `gate`.
        let resting = if slot.on.rests_at(1.0) {
            out.copy_from_slice(wet);
            Some(1.0)
        } else if slot.on.rests_at(0.0) {
            if passes {
                out.copy_from_slice(off);
            } else {
                out.fill(0.0);
            }
            Some(0.0)
        } else {
            for (((o, w), d), gate) in out
                .chunks_exact_mut(CHANNELS)
                .zip(wet.chunks_exact(CHANNELS))
                .zip(off.chunks_exact(CHANNELS))
                .zip(s.gate.iter_mut())
            {
                let g = slot.on.next_value();
                *gate = g;
                for c in 0..CHANNELS {
                    let off = if passes { d[c] } else { 0.0 };
                    o[c] = g * w[c] + (1.0 - g) * off;
                }
            }
            None
        };
        // The limiter nearest the output: its on/off glide says how much of the cue mix comes delayed.
        if *lookahead == Some(id as u8) {
            match resting {
                Some(v) => s.late[..len].fill(v),
                None => s.late[..len].copy_from_slice(&s.gate[..len]),
            }
        }
        // The cue send: the output times the cue glide times the on/off glide, added to the cue mix.
        if sends {
            for (i, (q, o)) in s.cue[..m]
                .chunks_exact_mut(CHANNELS)
                .zip(out.chunks_exact(CHANNELS))
                .enumerate()
            {
                let g = slot.cue.next_value() * resting.unwrap_or(s.gate[i]);
                for c in 0..CHANNELS {
                    q[c] += g * o[c];
                }
            }
        }
        let [b0, b1, b2] = &mut s.bands;
        let (b0, b1, b2) = (&mut b0[..m], &mut b1[..m], &mut b2[..m]);
        let mut peak = slot.peak;
        for frame in out.chunks_exact(CHANNELS) {
            for (power, v) in slot.power.iter_mut().zip(frame) {
                peak = peak.max(v.abs());
                *power += v * v;
            }
        }
        slot.peak = peak;
        if slot.meter.process(out, b0, b1, b2).is_ok() {
            for (level, band) in slot.level.iter_mut().zip([&*b0, &*b1, &*b2]) {
                *level += 0.5 * band.iter().map(|v| v * v).sum::<f64>();
            }
        }
    }
}
