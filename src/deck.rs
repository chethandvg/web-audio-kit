// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! A deck: a held track played at a rate, forwards or backwards, with a loop,
//! and with its key kept by a stretch stage.
//!
//! * **The place** is the deck's own mixing-core `Playhead`. Each block copies
//!   the frames it needs out of the track's pieces and reads them through
//!   `Player::render_offset`, which counts the place in frames of the whole
//!   track: the sound is the same bit for bit however the stream is cut.
//! * **A loop** sends the place back by whole loop lengths instead of letting
//!   it pass the loop's end (backwards: its start). The way back is a
//!   crossfade over one glide (5 ms): the new place starts a glide before the
//!   loop's start and the old one plays on to the loop's end, so the two meet
//!   exactly there. The loop repeats with no gap and no click, and its length
//!   is exact (each wrap rounds the place to an `f64`: under 2⁻²⁸ of a frame
//!   for places within 2²⁵ frames, 11.6 minutes at 48 kHz).
//! * **Keep key** plays the deck through a stretch stage ([`Stretch`]; now
//!   mixing-core's `KeyLock`) at 0.5 to 2 times the speed, forwards. The
//!   stage reads the track forward from the deck's place through a second
//!   reader, which loops as the deck does and moves at the track's own speed
//!   (so a track at another sample rate keeps its pitch too); the place comes
//!   from the stage. A stage starts with a delay (2048 frames, 43 ms at
//!   48 kHz), which is hidden: a stopped deck's stage runs through it in the
//!   background at the place; after a start or a jump the plain speed change
//!   plays at once while the stage runs through its delay from the place the
//!   deck will then be at, and the deck crossfades to the stage over one glide.
//!   Backwards, scratching and tempos outside the stage's range crossfade back
//!   to the plain speed change.
//! * **The stage keeps to the plain place.** A tempo change reaches the stage
//!   `rate_change_frames` late (mixing-core), and a tempo change during its
//!   start delay lets it take over a little away from the plain place. So the
//!   deck counts where the stage's input should be (`want`, moving at the rate)
//!   and every [`STEER`] frames gives the stage the rate plus what it owes,
//!   made up over about a second: a key-kept deck ends where a plain deck at
//!   the same tempo would be, and Sync between the two keeps the beat.
//! * **A loop changed** while the stage plays the deck: if the stage has read
//!   ahead past a place where the old and the new loop differ, the plain
//!   reader (which applies the loop at once) takes over through the crossfade,
//!   and the stage starts again from there.

use crate::engine::{BLOCK, BUF, CHANNELS, MAX_SPEED};
use crate::glide::Glide;
use crate::signal::{floor_i, sin_turns};
use crate::table::{Control, MAX_SEEK};
use crate::track::Track;
use mixing_core::{
    Interpolation, KEYLOCK_MAX_RATE, KEYLOCK_MIN_RATE, KeyLock, MixError, Player, Playhead,
};

/// Frames of the track window one read of at most [`BLOCK`] frames at
/// [`MAX_SPEED`] needs, with a margin of one frame on each side.
pub(crate) const WINDOW_FRAMES: usize = MAX_SPEED as usize * BLOCK + 8;
/// Blocks a new stage plays after its start delay before a deck may use it.
const WARM_BLOCKS: usize = 8;
/// Places in the track where the stage's input jumped (a loop's wraps) that
/// the deck remembers until the stage plays them. The stage reads at most
/// 17 923 frames ahead (mixing-core, at 48 kHz and rate 2) and a wrap comes at
/// most once a glide (221 frames at 44.1 kHz), so 128 cover every case.
const MARKS: usize = 128;
/// Output frames between two steps of the tempo a stage that plays the deck
/// is given ([`Deck::steer`]); they count from the stage's reset, so they fall
/// on the same frames however the stream is cut.
const STEER: u64 = 1024;
/// Glides over which a stage makes up what it owes (200: about a second, so
/// 266 frames owed play 0.55 % faster at first; with mixing-core's delay of a
/// tempo change, 6 656 frames at 48 kHz, the catching up does not overshoot).
const CATCH_UP_GLIDES: f64 = 200.0;
/// Glides of output time by which the plain speed change may have moved away
/// from where a starting stage expected it (a tempo change during its start
/// delay) for the stage still to take over; it then makes the difference up.
const SLACK_GLIDES: f64 = 2.0;
/// Input frames a stage may owe and still be given the rate itself.
const OWED_EPS: f64 = 0.25;

/// A way of keeping a deck's key while its tempo changes. The deck uses only
/// this, so that another method can take the place of mixing-core's `KeyLock`.
/// Everything is set up beforehand; `render` requests no memory.
pub(crate) trait Stretch {
    /// Starts again from nothing: the next [`start_frames`](Self::start_frames)
    /// output frames are silence, then the source plays from its first frame.
    fn reset(&mut self);
    /// The tempo (1.08: 8 % faster, the same pitch). Set before the first
    /// render after a reset, it applies from the start.
    fn set_rate(&mut self, rate: f64);
    /// The slowest and the fastest tempo it plays.
    fn rates(&self) -> (f64, f64);
    /// Output frames of silence after a reset.
    fn start_frames(&self) -> usize;
    /// Fills `out` (interleaved stereo) with the next frames; `source` fills
    /// each buffer it is given with the next input frames, in order.
    fn render(&mut self, source: &mut dyn FnMut(&mut [f64]), out: &mut [f64]);
    /// The input position, in frames since the reset, that the next output
    /// frame plays: whole frames and the fraction; negative during the delay.
    fn position(&self) -> (i64, f64);
}

impl Stretch for KeyLock {
    fn reset(&mut self) {
        KeyLock::reset(self);
    }

    fn set_rate(&mut self, rate: f64) {
        let _ = KeyLock::set_rate(self, rate);
    }

    fn rates(&self) -> (f64, f64) {
        (KEYLOCK_MIN_RATE, KEYLOCK_MAX_RATE)
    }

    fn start_frames(&self) -> usize {
        self.timing().start_frames
    }

    fn render(&mut self, source: &mut dyn FnMut(&mut [f64]), out: &mut [f64]) {
        if KeyLock::render(self, source, out).is_err() {
            out.fill(0.0);
        }
    }

    fn position(&self) -> (i64, f64) {
        KeyLock::position(self)
    }
}

/// mixing-core's KeyLock for a deck, run once through its start delay and
/// [`WARM_BLOCKS`] more blocks of a tone, then reset: the first frames of a
/// new stage cost the most (up to 60 % of a block in WebAssembly with four new
/// decks, mixing-core's README), so they are spent here, before any deck plays.
pub(crate) fn key_stage(sample_rate: u32) -> Result<Box<dyn Stretch>, MixError> {
    let mut stage = KeyLock::new(sample_rate, CHANNELS)?;
    let step = 440.0 / f64::from(sample_rate);
    let mut phase = 0.0;
    let mut tone = |buf: &mut [f64]| {
        for f in buf.chunks_exact_mut(CHANNELS) {
            f.fill(0.25 * sin_turns(phase));
            phase += step;
            if phase >= 1.0 {
                phase -= 1.0;
            }
        }
    };
    let mut out = [0.0; BUF];
    for _ in 0..Stretch::start_frames(&stage) / BLOCK + WARM_BLOCKS {
        Stretch::render(&mut stage, &mut tone, &mut out);
    }
    Stretch::reset(&mut stage);
    Ok(Box::new(stage))
}

/// A deck's loop: while `on` and `to` is past `from`, the place goes back by
/// whole loop lengths instead of passing `to` (backwards: `from`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Loop {
    on: bool,
    from: f64,
    to: f64,
}

impl Loop {
    fn active(&self) -> bool {
        self.on && self.to > self.from
    }
}

/// The buffers a reader uses (shared by every deck, rendered one after another).
pub(crate) struct Bufs {
    window: Vec<i16>,
    mono: [f64; BLOCK],
    ghost: [f64; BUF],
}

/// [`Bufs`], and the stage's output.
pub(crate) struct Room {
    bufs: Bufs,
    stage: [f64; BUF],
}

impl Room {
    /// Set up beforehand (this is where its memory is requested).
    pub(crate) fn new() -> Box<Self> {
        Box::new(Self {
            bufs: Bufs {
                window: vec![0; WINDOW_FRAMES * CHANNELS],
                mono: [0.0; BLOCK],
                ghost: [0.0; BUF],
            },
            stage: [0.0; BUF],
        })
    }

    /// The shared window of 16-bit frames, for any reader that renders between the decks (the pads).
    pub(crate) fn window(&mut self) -> &mut [i16] {
        &mut self.bufs.window
    }
}

/// What a reader reads: the track, how it reads between samples, the loop and the glide.
#[derive(Clone, Copy)]
struct Way<'a> {
    track: &'a Track,
    interp: Interpolation,
    lp: Loop,
    glide: u32,
}

/// The place `h` is at, in frames.
fn place_of(h: &Playhead) -> f64 {
    let (whole, frac) = h.position();
    whole as f64 + frac
}

/// The frames of the track from `head` on into `out` (interleaved stereo, at
/// most [`BLOCK`] frames), through mixing-core's Player with the deck's own
/// Playhead, which moves on by the frames read. The frames the Player needs are
/// first copied out of the track's pieces into `window`; `render_offset` counts
/// the place in frames of the whole track, so the sound does not depend on how
/// the stream is cut. A mono track goes to both channels.
fn read(way: &Way, head: &mut Playhead, out: &mut [f64], window: &mut [i16], mono: &mut [f64]) {
    let ch = way.track.channels;
    let len = out.len() / CHANNELS;
    let player = Player::new(ch.max(1), way.interp);
    let Ok(mut p) = player.map(|mut p| {
        p.head = *head;
        p
    }) else {
        return;
    };
    head.advance(len as u64);
    if ch == 0 || len == 0 {
        out.fill(0.0);
        return;
    }
    // The frames it reads, with one frame to spare on each side (the Playhead
    // rounds its own way; outside the window the Player would read silence).
    let (whole, frac) = p.head.position();
    let span = (len as f64 - 1.0) * p.head.rate();
    let lo = floor_i(frac + span.min(0.0)) - 2;
    let hi = floor_i(frac + span.max(0.0)) + 3;
    let first = whole.saturating_add(lo);
    let w = &mut window[..(hi - lo + 1) as usize * ch];
    way.track.window(first, w);
    let ok = if ch == CHANNELS {
        p.render_offset(&*w, first, out).is_ok()
    } else {
        let m = &mut mono[..len];
        let ok = p.render_offset(&*w, first, m).is_ok();
        for (f, &v) in out.chunks_exact_mut(CHANNELS).zip(m.iter()) {
            f.fill(v);
        }
        ok
    };
    if !ok {
        out.fill(0.0);
    }
}

/// Moves interleaved stereo `out` toward `other` frame by frame by the glide's
/// share (0 keeps `out`, 1 gives `other`): the one crossfade of a deck, for a
/// wrap's ghost and for the stage.
fn mix_toward(out: &mut [f64], other: &[f64], glide: &mut Glide) {
    for (o, x) in out
        .chunks_exact_mut(CHANNELS)
        .zip(other.chunks_exact(CHANNELS))
    {
        let w = glide.next_value();
        for c in 0..CHANNELS {
            o[c] += w * (x[c] - o[c]);
        }
    }
}

/// A way through the track: the place, and during a loop's wrap the place it
/// is leaving (`ghost`) with its share of the sound (`fade`, resting at 0
/// when no wrap runs).
#[derive(Clone, Copy)]
struct Reader {
    head: Playhead,
    ghost: Playhead,
    fade: Glide,
}

impl Reader {
    fn new(glide: u32) -> Result<Self, MixError> {
        let head = Playhead::new(0.0)?;
        Ok(Self {
            head,
            ghost: head,
            fade: Glide::new(0.0, glide),
        })
    }

    /// Jumps to `place`, keeping the speed; a wrap that runs ends.
    fn seek(&mut self, place: f64) -> bool {
        self.fade.reset(0.0);
        self.head.seek(place).is_ok()
    }

    /// The speed in track frames per output frame.
    fn set_rate(&mut self, speed: f64) -> bool {
        let _ = self.ghost.set_rate(speed);
        self.head.set_rate(speed).is_ok()
    }

    /// True when the place, `n` output frames and a glide from now, has
    /// passed the loop's end (backwards: its start).
    fn beyond(&self, lp: &Loop, glide: u32, n: u64) -> bool {
        let mut h = self.head;
        h.advance(n.saturating_add(u64::from(glide)));
        let p = place_of(&h);
        if self.head.rate() > 0.0 {
            p >= lp.to
        } else {
            p < lp.from
        }
    }

    /// Output frames until the next wrap starts (`usize::MAX` for none in reach).
    fn frames_to_wrap(&self, lp: &Loop, glide: u32) -> usize {
        let s = self.head.rate();
        if !lp.active() || s == 0.0 {
            return usize::MAX;
        }
        let edge = if s > 0.0 { lp.to } else { lp.from };
        let estimate = ((edge - place_of(&self.head)) / s).ceil() - f64::from(glide);
        if estimate > 1e12 {
            return usize::MAX;
        }
        // The estimate is off by a frame at most (rounding): step to the exact frame.
        let mut n = estimate.max(0.0) as u64;
        while n > 0 && self.beyond(lp, glide, n - 1) {
            n -= 1;
        }
        while !self.beyond(lp, glide, n) {
            n += 1;
        }
        n as usize
    }

    /// Starts a wrap: the place goes back (backwards: on) by whole loop
    /// lengths, so that a glide from now it is inside the loop, and the old
    /// place plays on, fading out over the glide.
    fn wrap(&mut self, lp: &Loop, glide: u32) {
        let s = self.head.rate();
        let mut h = self.head;
        h.advance(u64::from(glide));
        let (ahead, len) = (place_of(&h), lp.to - lp.from);
        let by = if s > 0.0 {
            -((ahead - lp.from) / len).floor().max(1.0) * len
        } else {
            ((lp.from - ahead) / len).ceil().max(1.0) * len
        };
        self.ghost = self.head;
        let _ = self.head.seek((place_of(&self.head) + by).max(0.0));
        self.fade.reset(1.0);
        self.fade.set(0.0);
    }

    /// The frames that can be read next in one go (at most `left` and
    /// [`BLOCK`]), after starting a wrap if one is due now; true when one started.
    fn span(&mut self, lp: &Loop, glide: u32, left: usize) -> (usize, bool) {
        let mut wrapped = false;
        let n = if self.fade.rests_at(0.0) {
            let mut n = self.frames_to_wrap(lp, glide);
            if n == 0 {
                self.wrap(lp, glide);
                (wrapped, n) = (true, glide as usize);
            }
            n
        } else {
            self.fade.left() as usize
        };
        (n.min(left).min(BLOCK), wrapped)
    }

    /// Reads the next frames into `out`; each wrap is noted in `map` at its input frame.
    fn render(&mut self, way: &Way, out: &mut [f64], bufs: &mut Bufs, mut map: Option<&mut Map>) {
        let Bufs {
            window,
            mono,
            ghost,
        } = bufs;
        let len = out.len() / CHANNELS;
        let mut at = 0;
        while at < len {
            let (n, wrapped) = self.span(&way.lp, way.glide, len - at);
            if let (true, Some(m)) = (wrapped, map.as_deref_mut()) {
                m.note(m.pulled + at as u64, self.head);
            }
            let o = &mut out[at * CHANNELS..(at + n) * CHANNELS];
            read(way, &mut self.head, o, window, mono);
            if !self.fade.rests_at(0.0) {
                let g = &mut ghost[..n * CHANNELS];
                read(way, &mut self.ghost, g, window, mono);
                mix_toward(o, g, &mut self.fade);
            }
            at += n;
        }
    }

    /// Moves on `left` frames as [`render`](Self::render) would, reading nothing.
    fn skip(&mut self, mut left: usize, lp: &Loop, glide: u32) {
        while left > 0 {
            let (n, _) = self.span(lp, glide, left);
            self.head.advance(n as u64);
            if !self.fade.rests_at(0.0) {
                self.ghost.advance(n as u64);
                for _ in 0..n {
                    self.fade.next_value();
                }
            }
            left -= n;
        }
    }
}

/// Where the stage's input came from: the source reader's place at its first
/// input frame and at each input frame where it wrapped, so that the stage's
/// input position gives the place in the track.
pub(crate) struct Map {
    at: [u64; MARKS],
    head: [Playhead; MARKS],
    first: usize,
    len: usize,
    /// Input frames the stage has taken since its reset.
    pulled: u64,
}

impl Map {
    fn new() -> Result<Self, MixError> {
        let h = Playhead::new(0.0)?;
        Ok(Self {
            at: [0; MARKS],
            head: [h; MARKS],
            first: 0,
            len: 1,
            pulled: 0,
        })
    }

    fn reset(&mut self, head: Playhead) {
        (self.first, self.len, self.pulled) = (0, 1, 0);
        (self.at[0], self.head[0]) = (0, head);
    }

    fn note(&mut self, at: u64, head: Playhead) {
        if self.len == MARKS {
            (self.first, self.len) = ((self.first + 1) % MARKS, self.len - 1);
        }
        let k = (self.first + self.len) % MARKS;
        (self.at[k], self.head[k], self.len) = (at, head, self.len + 1);
    }

    /// True when the source wrapped at an input frame after `input`: a wrap the
    /// stage has read but not played yet.
    fn wraps_after(&self, input: i64) -> bool {
        (1..self.len).any(|j| self.at[(self.first + j) % MARKS] as i64 > input)
    }

    /// Forgets the marks before the one in force at input frame `input`.
    fn prune(&mut self, input: i64) {
        while self.len > 1 && self.at[(self.first + 1) % MARKS] as i64 <= input {
            (self.first, self.len) = ((self.first + 1) % MARKS, self.len - 1);
        }
    }

    /// The place in the track of the stage's input position, the source
    /// reader moving `speed` track frames per input frame.
    fn place(&self, (i, f): (i64, f64), speed: f64) -> f64 {
        let mut k = self.first;
        for j in 1..self.len {
            let c = (self.first + j) % MARKS;
            if self.at[c] as i64 > i {
                break;
            }
            k = c;
        }
        let d = i - self.at[k] as i64;
        let p = if d >= 0 {
            let mut h = self.head[k];
            h.advance(d as u64);
            place_of(&h) + f * speed
        } else {
            place_of(&self.head[k]) + (d as f64 + f) * speed
        };
        p.max(0.0)
    }
}

/// A jump of a deck's place: `seek` goes to a place, `shift` moves by an amount.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Jump {
    /// To this place, in track frames.
    To(f64),
    /// By this many track frames, from where the deck is at the jump.
    By(f64),
}

impl Jump {
    /// The place it lands on from `here`; a move stops at the start of the track.
    fn from(self, here: f64) -> f64 {
        match self {
            Jump::To(p) => p,
            Jump::By(d) => (here + d).clamp(0.0, MAX_SEEK),
        }
    }

    /// Where a sounding deck switches to at the end of its fade-out, one glide (`lead` track
    /// frames at its speed) before the jump lands: a seek one glide of track short of its place,
    /// so that the place itself plays at full level as the fade-in ends; a move by its amount from
    /// `here`, so that from then on the deck plays what it would have played, moved.
    fn switch(self, here: f64, lead: f64) -> f64 {
        match self {
            Jump::To(p) => (p - lead).clamp(0.0, MAX_SEEK),
            Jump::By(_) => self.from(here),
        }
    }

    /// This jump, then `next` (both before the deck has faded out).
    fn then(self, next: Jump) -> Jump {
        match (self, next) {
            (Jump::To(p), Jump::By(_)) => Jump::To(next.from(p)),
            (Jump::By(a), Jump::By(b)) => Jump::By(a + b),
            (_, Jump::To(_)) => next,
        }
    }
}

/// Where the stage stands for a deck with Keep key.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Key {
    /// Not in use: the plain speed change is the deck's place and sound.
    Idle,
    /// Running through its start delay (the deck's `made` frames of it so far)
    /// from the place the plain reader is expected at when the delay ends.
    Priming { expect: Playhead },
    /// It plays the deck's place: heard, or waiting with a stopped deck.
    Ready,
    /// The plain speed change takes over: the stage plays on under the crossfade.
    Leaving,
}

/// A deck block.
pub(crate) struct Deck {
    pub(crate) track: Track,
    /// The plain speed change, through the deck's own Playhead.
    plain: Reader,
    rate: f64,
    /// The track's sample rate over the engine's.
    ratio: f64,
    interp: Interpolation,
    playing: bool,
    play: Glide,
    /// The jump a sounding deck makes once it has faded out.
    jump: Option<Jump>,
    lp: Loop,
    keep: bool,
    key: Key,
    stage: Box<dyn Stretch>,
    /// The stage's source: the track read forward from the deck's place.
    src: Reader,
    map: Map,
    /// The stage's share of what is heard: 0 the plain speed change, 1 the stage.
    blend: Glide,
    glide: u32,
    /// Output frames the stage has given since its reset.
    made: u64,
    /// While the stage plays the deck: the input position it should play,
    /// moving at the rate (where a plain deck would be, in the stage's input).
    want: Playhead,
    /// The last rate the stage was given.
    told: f64,
}

impl Deck {
    pub(crate) fn new(
        track_samples: usize,
        glide: u32,
        stage: Box<dyn Stretch>,
    ) -> Result<Self, MixError> {
        Ok(Self {
            track: Track::new(track_samples),
            plain: Reader::new(glide)?,
            rate: 1.0,
            ratio: 1.0,
            interp: Interpolation::Cubic,
            playing: false,
            play: Glide::new(0.0, glide),
            jump: None,
            lp: Loop::default(),
            keep: false,
            key: Key::Idle,
            stage,
            src: Reader::new(glide)?,
            map: Map::new()?,
            blend: Glide::new(0.0, glide),
            glide,
            made: 0,
            want: Playhead::new(0.0)?,
            told: 1.0,
        })
    }

    fn speed(&self) -> f64 {
        (self.rate * self.ratio).clamp(-MAX_SPEED, MAX_SPEED)
    }

    fn way(&self) -> Way<'_> {
        Way {
            track: &self.track,
            interp: self.interp,
            lp: self.lp,
            glide: self.glide,
        }
    }

    /// Playing, or still fading out.
    pub(crate) fn sounding(&self) -> bool {
        self.playing || !self.play.rests_at(0.0)
    }

    /// The stage can play the deck: Keep key is on, a track is there and the
    /// tempo is in the stage's range (so not backwards, stopped or scratching).
    fn usable(&self) -> bool {
        let (lo, hi) = self.stage.rates();
        self.keep && self.track.channels > 0 && (lo..=hi).contains(&self.rate)
    }

    /// The place, in track frames: the stage's while it plays the deck, else the plain reader's.
    pub(crate) fn here(&self) -> f64 {
        if self.key == Key::Ready {
            self.map.place(self.stage.position(), self.ratio)
        } else {
            place_of(&self.plain.head)
        }
    }

    /// The place a plain deck would be at: while the stage plays the deck, the
    /// place of the input position it should play (`want`), else the plain reader's.
    fn wanted(&self) -> f64 {
        if self.key == Key::Ready {
            self.map.place(self.want.position(), self.ratio)
        } else {
            place_of(&self.plain.head)
        }
    }

    /// The plain reader goes to the place a plain deck would be at.
    fn plain_to_wanted(&mut self) {
        let p = self.wanted();
        let _ = self.plain.seek(p);
    }

    /// The stage stops being in use at once (the deck is silent).
    fn leave_stage(&mut self) {
        self.plain_to_wanted();
        self.key = Key::Idle;
        self.blend.reset(0.0);
    }

    /// The plain speed change takes over from a stage that plays a sounding
    /// deck, through the crossfade; the stage plays on under it.
    fn hand_over(&mut self) {
        self.plain_to_wanted();
        self.key = Key::Leaving;
        self.blend.set(0.0);
    }

    /// Gives a stage that plays the deck the tempo that brings it to the place
    /// a plain deck would be at: the rate, plus what it owes made up over
    /// [`CATCH_UP_GLIDES`] glides, within the stage's range.
    fn steer(&mut self) {
        let ((w, f), (s, g)) = (self.want.position(), self.stage.position());
        let owed = (w - s) as f64 + (f - g);
        let r = if owed.abs() < OWED_EPS {
            self.rate
        } else {
            let (lo, hi) = self.stage.rates();
            (self.rate + owed / (CATCH_UP_GLIDES * f64::from(self.glide))).clamp(lo, hi)
        };
        if r != self.told {
            self.stage.set_rate(r);
            self.told = r;
        }
    }

    /// True when what the stage has read ahead differs from what the loop now
    /// plays: the source wrapped in it (the loop before the change), or the
    /// loop now wraps before the place the source has read to.
    fn read_ahead_differs(&self) -> bool {
        let i = self.stage.position().0;
        if self.map.wraps_after(i) {
            return true;
        }
        let mut probe = self.src;
        let _ = probe.seek(self.here());
        let ahead = self.map.pulled.saturating_sub(i.max(0) as u64);
        (probe.frames_to_wrap(&self.lp, self.glide) as u64) < ahead
    }

    /// Jumps at once, or, while the deck can be heard, fades out, switches and fades in, so that
    /// the jump lands two glides after it is applied (see `part`; the engine applies it that much
    /// before its frame, [`crate::Engine::event`]).
    fn jump_by(&mut self, jump: Jump) -> bool {
        if self.sounding() {
            self.jump = Some(self.jump.map_or(jump, |before| before.then(jump)));
            self.play.set(0.0);
            true
        } else {
            let to = jump.from(self.here());
            self.leave_stage();
            self.plain.seek(to)
        }
    }

    /// A change that the stage of a stopped deck, or one still in its start
    /// delay, did not read ahead with: it starts again.
    fn restart_stage(&mut self) {
        match self.key {
            Key::Priming { .. } => self.key = Key::Idle,
            Key::Ready if !self.sounding() => self.leave_stage(),
            _ => {}
        }
    }

    /// Sets a deck control. `snap`: the block was added in this frame.
    pub(crate) fn set(&mut self, control: Control, v: f64, snap: bool) -> bool {
        match control {
            Control::Play => {
                let changed = (v == 1.0) != self.playing;
                self.playing = v == 1.0;
                if self.jump.is_none() {
                    if snap {
                        self.play.reset(v);
                    } else {
                        self.play.set(v);
                    }
                }
                if changed && matches!(self.key, Key::Priming { .. }) {
                    self.key = Key::Idle;
                }
                true
            }
            // The same rate again changes nothing (a synced deck is sent its tempo on every frame).
            Control::Rate if v == self.rate => true,
            Control::Rate => {
                self.rate = v;
                let ok = self.plain.set_rate(self.speed());
                let usable = self.usable();
                match self.key {
                    Key::Ready if self.sounding() && usable => {
                        let _ = self.want.set_rate(v);
                        self.steer();
                    }
                    Key::Ready if self.sounding() => {} // part() hands over to the plain speed change
                    // A starting stage goes on at the rate it started with: once it plays the deck
                    // it is steered to the new rate and makes up the difference. (A rate given to
                    // it during its start delay would apply from the start or later, depending on
                    // how far its start-up work has got, which depends on the block sizes.)
                    Key::Priming { .. } if usable => {}
                    _ => self.restart_stage(),
                }
                ok
            }
            Control::Seek => self.jump_by(Jump::To(v)),
            // A move by nothing is no jump (the default, set when a block is added, is 0).
            Control::Shift => v == 0.0 || self.jump_by(Jump::By(v)),
            Control::Interp => {
                self.interp = if v == 0.0 {
                    Interpolation::Linear
                } else {
                    Interpolation::Cubic
                };
                true
            }
            Control::Keep => {
                if (v == 1.0) != self.keep {
                    self.keep = v == 1.0;
                    if !self.keep {
                        self.restart_stage();
                    }
                }
                true
            }
            Control::LoopIn | Control::LoopOut | Control::Loop => {
                let was = self.lp;
                match control {
                    Control::LoopIn => self.lp.from = v,
                    Control::LoopOut => self.lp.to = v,
                    _ => self.lp.on = v == 1.0,
                }
                if self.lp != was && (was.active() || self.lp.active()) {
                    match self.key {
                        Key::Ready if self.sounding() => {
                            if self.read_ahead_differs() {
                                self.hand_over();
                            }
                        }
                        _ => self.restart_stage(),
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// Back to the state of a new block; the controls are set to their defaults separately.
    pub(crate) fn clear(&mut self) {
        self.jump = None;
        self.playing = false;
        self.play.reset(0.0);
        self.key = Key::Idle;
        self.blend.reset(0.0);
        let _ = self.plain.seek(0.0);
    }

    /// Starts a track of `frames` frames of `channels` channels whose rate is
    /// `ratio` times the engine's, at its start (the deck is silent).
    pub(crate) fn load(&mut self, frames: usize, channels: usize, ratio: f64) -> bool {
        self.ratio = ratio;
        self.jump = None;
        self.key = Key::Idle;
        self.blend.reset(0.0);
        let placed = self.plain.seek(0.0) && self.plain.set_rate(self.speed());
        placed && self.track.start(frames, channels)
    }

    pub(crate) fn render(&mut self, out: &mut [f64], room: &mut Room) {
        let mut at = 0;
        while at < out.len() {
            at += CHANNELS * self.part(&mut out[at..], room);
        }
    }

    /// Starts or stops using the stage as Keep key, the tempo and the track allow.
    fn keep_up(&mut self) {
        // A hand-over ends on an exact frame (see `part`), and a stage that can be used again starts
        // there too, not at the next block's start.
        if self.key == Key::Leaving && self.blend.rests_at(0.0) {
            self.key = Key::Idle;
        }
        let usable = self.usable();
        let steady = self.jump.is_none() && (self.play.rests_at(0.0) || self.play.rests_at(1.0));
        match self.key {
            Key::Idle if usable && steady => self.prime(),
            Key::Priming { .. } if !usable => self.key = Key::Idle,
            Key::Ready if !usable && self.sounding() => self.hand_over(),
            Key::Ready if !usable => self.leave_stage(),
            _ => {}
        }
    }

    /// The stage starts again, its source at the place the plain reader will
    /// be at once the start delay has passed (where it is, for a stopped deck).
    fn prime(&mut self) {
        let mut ahead = self.plain;
        if self.sounding() {
            ahead.skip(self.stage.start_frames(), &self.lp, self.glide);
        }
        self.stage.reset();
        self.stage.set_rate(self.rate);
        (self.told, self.made) = (self.rate, 0);
        let _ = self.src.seek(place_of(&ahead.head));
        let _ = self.src.set_rate(self.ratio);
        self.map.reset(self.src.head);
        self.key = Key::Priming { expect: ahead.head };
    }

    /// Renders `n` frames of the stage into the room's stage buffer.
    fn run_stage(&mut self, n: usize, room: &mut Room) {
        let Room { bufs, stage: buf } = room;
        {
            let way = Way {
                track: &self.track,
                interp: self.interp,
                lp: self.lp,
                glide: self.glide,
            };
            let (src, map) = (&mut self.src, &mut self.map);
            let mut source = |b: &mut [f64]| {
                src.render(&way, b, bufs, Some(map));
                map.pulled += (b.len() / CHANNELS) as u64;
            };
            self.stage.render(&mut source, &mut buf[..n * CHANNELS]);
        }
        self.map.prune(self.stage.position().0);
        self.made += n as u64;
        if self.key == Key::Ready {
            self.want.advance(n as u64);
        }
    }

    /// After a part: a stage at the end of its start delay plays the deck if
    /// the deck is where it was expected, or within [`SLACK_GLIDES`] of it (a
    /// tempo change during the delay; the stage then owes the difference), and
    /// starts again otherwise.
    fn primed(&mut self, sounding: bool) {
        let Key::Priming { expect } = self.key else {
            return;
        };
        if self.made < self.stage.start_frames() as u64 {
            return;
        }
        let off = place_of(&self.plain.head) - place_of(&expect);
        let slack = SLACK_GLIDES * f64::from(self.glide) * self.speed().abs();
        match Playhead::new(off / self.ratio) {
            Ok(mut want) if off.abs() <= slack => {
                let _ = want.set_rate(self.rate);
                self.want = want;
                self.key = Key::Ready;
                if sounding {
                    self.blend.set(1.0);
                } else {
                    self.blend.reset(1.0);
                }
            }
            _ => self.key = Key::Idle,
        }
    }

    /// Renders up to the end of `out`, or up to the frame where a fade-out or
    /// the stage's start delay ends; returns the frames done. The place moves
    /// one frame for every frame rendered while playing or fading, so it never
    /// depends on how the stream is cut into blocks.
    fn part(&mut self, out: &mut [f64], room: &mut Room) -> usize {
        self.keep_up();
        let steering = self.key == Key::Ready && self.sounding();
        if steering && self.made % STEER == 0 {
            self.steer();
        }
        let mut n = out.len() / CHANNELS;
        if self.play.target() == 0.0 && self.play.left() > 0 {
            n = n.min(self.play.left() as usize);
        }
        // The stage's state changes only on exact frames, so the sound does not depend on how the
        // stream is cut: the end of its start delay, its steps of tempo, the end of a hand-over to
        // the plain speed change, and of a fade-in it waits for before it starts.
        match self.key {
            Key::Priming { .. } => n = n.min(self.stage.start_frames() - self.made as usize),
            Key::Ready if steering => n = n.min((STEER - self.made % STEER) as usize),
            Key::Leaving => n = n.min((self.blend.left() as usize).max(1)),
            Key::Idle if self.usable() && self.play.left() > 0 => {
                n = n.min(self.play.left() as usize);
            }
            _ => {}
        }
        let out = &mut out[..n * CHANNELS];
        let sounding = self.sounding();
        if !sounding {
            out.fill(0.0);
            if matches!(self.key, Key::Priming { .. }) {
                self.run_stage(n, room);
            }
            self.primed(false);
            return n;
        }
        let heard = matches!(self.key, Key::Ready | Key::Leaving);
        if !(heard && self.blend.rests_at(1.0)) {
            let way = self.way();
            let mut plain = self.plain;
            plain.render(&way, out, &mut room.bufs, None);
            self.plain = plain;
        }
        if !matches!(self.key, Key::Idle) {
            self.run_stage(n, room);
        }
        if heard {
            let s = &room.stage[..n * CHANNELS];
            if self.blend.rests_at(1.0) {
                out.copy_from_slice(s);
            } else {
                mix_toward(out, s, &mut self.blend);
            }
        }
        for f in out.chunks_exact_mut(CHANNELS) {
            let g = self.play.next_value();
            f[0] *= g;
            f[1] *= g;
        }
        if self.play.rests_at(0.0) {
            // Faded out: a jump switches (it lands as the fade-in ends), and a stage that played the
            // deck waits again at its place.
            let lead = self.speed() * f64::from(self.glide);
            let to = self.jump.take().map(|j| j.switch(self.here(), lead));
            self.leave_stage();
            if let Some(to) = to {
                let _ = self.plain.seek(to);
                if self.playing {
                    self.play.set(1.0);
                }
            }
        }
        self.primed(true);
        n
    }
}
