// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The looper: what reaches its inputs, recorded for 1, 2, 4 or 8 bars of the
//! desk's clock in up to four layers, and played back turn after turn.
//!
//! * **Turns on the clock's bars.** Record takes a copy of the desk's clock as
//!   it stands when the message lands, and starts on the first frame of its
//!   next bar (the pads' snap rule, `Clock::snap_beat`). While the take waits
//!   for that bar, the copy follows the desk: a change of the desk's tempo or
//!   place (its `changes` count) takes a new copy and the take waits for the
//!   desk's new next bar, so a take always starts on a bar of the desk and is
//!   recorded at its tempo (one that no longer fits its room is cancelled).
//!   From the take's first frame the copy is kept: turn `n` starts on the
//!   frame of the bar `n` loop lengths later on it, so the loop never drifts
//!   from the bars it was recorded on: where a bar is not a whole number of
//!   frames, turns differ by one frame, as the bars do. The loop keeps that
//!   tempo when the desk's changes: following it would mean resampling the loop
//!   (its pitch would move against the live players) or stretching it (more
//!   work, a start delay, and not the same bit for bit natively and in the
//!   browser).
//! * **Layers.** Each layer is recorded over one whole turn (the first take:
//!   the turn from the bar Record waits for; an overdub: the loop's next turn)
//!   and is heard from the turn after. Layers are kept apart, as 32-bit floats
//!   (the sum of four keeps its headroom), and summed as they play, in the
//!   order of their slots, which an undo keeps: undo needs no subtraction, and
//!   the layers left sound bit for bit as they did before the newest came.
//! * **No gap and no click at the wrap**, by the deck's loop rule: the last
//!   glide (5 ms) of every turn crossfades from the turn's end into the glide of
//!   sound recorded just before each layer's start, so that the next turn's
//!   first frame is the first frame recorded, exactly. A new layer comes in
//!   through that crossfade, and undo and clear glide a layer out over 5 ms.
//! * **No memory on the audio thread.** A layer's room is made beforehand
//!   (`reserve`, outside the render) and a take only writes into it.

use crate::clock::Clock;
use crate::engine::{BLOCK, BUF, CHANNELS};
use crate::glide::{Glide, mix_toward};
use crate::table::{LOOP_BARS, LOOP_LAYERS};

/// Beats in a bar of the desk's clock: a bar starts on every whole multiple of 4 beats.
const BAR: f64 = 4.0;

/// The frames a take of `beats` beats records at `per` frames a beat: the longest a turn can be (the
/// loop's frames rounded up, or one more where rounding puts a bar's frame one late), so the loop's
/// frames rounded down, plus 2.
pub(crate) fn take_frames(beats: f64, per: f64) -> usize {
    (beats * per).floor() as usize + 2
}

/// One layer: its sound, the glide of sound just before it, and its own gain.
struct Layer {
    /// The sound recorded, interleaved stereo, in room reserved beforehand.
    body: Vec<f32>,
    /// Frames of room reserved, as asked for (the allocator may give more).
    room: usize,
    /// The glide's length of input just before the take's first frame.
    pre: Box<[f32]>,
    /// The first frame of its first turn: it is heard in every turn that starts at or after it.
    since: u64,
    /// 1 while it is kept; undo and clear glide it to 0, and it is then dropped.
    gain: Glide,
    /// It holds a layer: waiting, recording, heard or fading out.
    used: bool,
    /// The order its take began in, to find the newest layer.
    age: u64,
}

impl Layer {
    fn new(glide: u32) -> Self {
        Self {
            body: Vec::new(),
            room: 0,
            pre: vec![0.0; glide as usize * CHANNELS].into_boxed_slice(),
            since: u64::MAX,
            gain: Glide::new(1.0, glide),
            used: false,
            age: 0,
        }
    }

    /// Gone: its room stays.
    fn drop_sound(&mut self) {
        self.body.clear();
        self.used = false;
        self.since = u64::MAX;
    }
}

/// The loop's turns: the desk's clock as it stood on the take's first frame, the beat of the first
/// turn's bar on it, the loop's length in beats, and the turn the looper is in.
#[derive(Clone, Copy, Debug)]
struct Turns {
    clock: Clock,
    first: f64,
    beats: f64,
    /// Frames each take records ([`take_frames`]).
    frames: usize,
    turn: u64,
    /// The first frame of the turn the looper is in, and of the next one.
    start: u64,
    end: u64,
}

impl Turns {
    fn new(clock: Clock, start: u64, first: f64, beats: f64) -> Self {
        let frames = take_frames(beats, clock.frames_per_beat());
        let mut t = Self {
            clock,
            first,
            beats,
            frames,
            turn: 0,
            start,
            end: 0,
        };
        t.end = t.at(1);
        t
    }

    /// The first frame of turn `n`: the frame of its bar on the clock's copy.
    fn at(&self, n: u64) -> u64 {
        self.clock
            .frame_of(self.first + n as f64 * self.beats)
            .max(0) as u64
    }

    /// Moves on to the turn frame `f` lies in (frames before the first turn stay in turn 0).
    fn advance(&mut self, f: u64) {
        while f >= self.end {
            self.turn += 1;
            self.start = self.end;
            self.end = self.at(self.turn + 1);
        }
    }
}

/// The layer being recorded and its first frame (ahead while it waits).
#[derive(Clone, Copy, Debug)]
struct Take {
    layer: usize,
    from: u64,
}

/// The looper block (see the module's notes).
pub(crate) struct Looper {
    layers: [Layer; LOOP_LAYERS],
    /// The input's last glide of frames, a ring whose oldest frame is at `pos`: a take's `pre`.
    ring: Box<[f32]>,
    pos: usize,
    turns: Option<Turns>,
    take: Option<Take>,
    /// The level, and Play: what is heard is the layers times both.
    pub(crate) level: Glide,
    pub(crate) play: Glide,
    /// The crossfade at the end of each turn: from the turn's end (1) to the sound before the start (0).
    fade: Glide,
    ages: u64,
}

impl Looper {
    pub(crate) fn new(glide: u32) -> Self {
        Self {
            layers: std::array::from_fn(|_| Layer::new(glide)),
            ring: vec![0.0; glide as usize * CHANNELS].into_boxed_slice(),
            pos: 0,
            turns: None,
            take: None,
            level: Glide::new(0.0, glide),
            play: Glide::new(0.0, glide),
            fade: Glide::new(0.0, glide),
            ages: 0,
        }
    }

    /// Frames in a glide (the length of the ring and of every `pre`).
    fn glide(&self) -> usize {
        self.ring.len() / CHANNELS
    }

    /// Back to a new block: no loop, no layers; the room stays.
    pub(crate) fn reset(&mut self) {
        for l in &mut self.layers {
            l.drop_sound();
            l.gain.reset(1.0);
        }
        self.ring.fill(0.0);
        (self.pos, self.turns, self.take, self.ages) = (0, None, None, 0);
        self.fade.reset(0.0);
    }

    /// Makes room for `frames` frames in the next layer that has less, outside the render (this is
    /// where its memory is requested). True when it is made, or every layer already has it.
    pub(crate) fn reserve(&mut self, frames: usize) -> bool {
        let Some(l) = self.layers.iter_mut().find(|l| l.room < frames) else {
            return true;
        };
        let need = frames * CHANNELS;
        if l.body.capacity() < need && l.body.try_reserve_exact(need - l.body.len()).is_err() {
            return false;
        }
        l.room = frames;
        true
    }

    /// The frames every layer has room for.
    pub(crate) fn room(&self) -> usize {
        self.layers.iter().map(|l| l.room).min().unwrap_or(0)
    }

    /// The sound of layer `k` as recorded so far, while it holds one.
    pub(crate) fn layer(&self, k: usize) -> Option<&[f32]> {
        self.layers.get(k).filter(|l| l.used).map(|l| &l.body[..])
    }

    /// The reading's place: the first frame of the turn the looper is in, or of the take that waits for
    /// its bar or its turn (ahead of the frame read), or -1 with no loop.
    pub(crate) fn place(&self) -> f64 {
        let Some(t) = self.turns else { return -1.0 };
        match self.take {
            Some(k) if k.from > t.start => k.from as f64,
            _ => t.start as f64,
        }
    }

    /// The reading's ninth number: the layers it keeps (heard, or the take's: waiting or recording),
    /// negative while the newest is a take; a layer gliding out (undo, clear) is not counted.
    pub(crate) fn state(&self) -> f64 {
        let kept = self
            .layers
            .iter()
            .filter(|l| l.used && l.gain.target() != 0.0)
            .count() as f64;
        if self.take.is_some() { -kept } else { kept }
    }

    /// Layer `layer` takes from frame `from` on and is heard from frame `since`.
    fn begin(&mut self, layer: usize, from: u64, since: u64) {
        self.ages += 1;
        let l = &mut self.layers[layer];
        l.body.clear();
        (l.used, l.since, l.age) = (true, since, self.ages);
        l.gain.reset(1.0);
        self.take = Some(Take { layer, from });
    }

    /// Record `bars` bars from the desk's next bar on `clock`, at frame `frame` (see the `record` control).
    pub(crate) fn record(&mut self, bars: f64, frame: u64, clock: &Clock) -> bool {
        let beats = bars * BAR;
        let free = self.turns.is_none() && self.take.is_none();
        if !free
            || !LOOP_BARS.contains(&(bars as u32))
            || self.room() < take_frames(beats, clock.frames_per_beat())
        {
            return false;
        }
        let turns = Self::first_turns(frame, clock, beats);
        self.begin(0, turns.start, turns.end);
        self.turns = Some(turns);
        true
    }

    /// The turns of a first take of `beats` beats asked for at frame `frame`: from the next bar on `clock`.
    fn first_turns(frame: u64, clock: &Clock, beats: f64) -> Turns {
        let (start, first) = clock.snap_beat(frame, BAR);
        Turns::new(*clock, start, first, beats)
    }

    /// At frame `frame`, while the first take waits for its bar: if the desk's clock changed since
    /// the copy (its tempo or its place), the take waits for the desk's next bar on the clock as it
    /// is now, and the loop takes that tempo; a take that no longer fits the room is cancelled.
    fn follow(&mut self, frame: u64, clock: &Clock) {
        let (Some(t), Some(k)) = (self.turns, self.take) else {
            return;
        };
        // (on the take's own first frame nothing of it is taken yet: render follows before it keeps)
        if t.turn != 0 || frame > t.start || t.clock.changes == clock.changes {
            return;
        }
        if self.room() < take_frames(t.beats, clock.frames_per_beat()) {
            self.cancel();
            return;
        }
        let turns = Self::first_turns(frame, clock, t.beats);
        self.layers[k.layer].since = turns.end;
        self.take = Some(Take {
            layer: k.layer,
            from: turns.start,
        });
        self.turns = Some(turns);
    }

    /// One more layer over the first turn that starts at or after `frame` (see the `overdub` control).
    pub(crate) fn overdub(&mut self, frame: u64) -> bool {
        // a loop is a layer that is kept (one gliding out after an undo, a clear or a cancelled first take is not)
        if !self.layers.iter().any(|l| l.used && l.gain.target() != 0.0) {
            return false;
        }
        let free = self.layers.iter().position(|l| !l.used);
        let (Some(t), None, Some(layer)) = (self.turns.as_mut(), self.take, free) else {
            return false;
        };
        t.advance(frame);
        let (from, since) = if frame == t.start {
            (t.start, t.end)
        } else {
            (t.end, t.at(t.turn + 2))
        };
        self.begin(layer, from, since);
        true
    }

    /// Cancels the take, if there is one: its layer glides out and is dropped.
    pub(crate) fn cancel(&mut self) -> bool {
        let Some(t) = self.take.take() else {
            return false;
        };
        self.layers[t.layer].gain.set(0.0);
        true
    }

    /// Cancels the take; without one, the newest layer glides out (see the `undo` control).
    pub(crate) fn undo(&mut self) -> bool {
        if self.cancel() {
            return true;
        }
        let newest = self
            .layers
            .iter_mut()
            .filter(|l| l.used && l.gain.target() != 0.0)
            .max_by_key(|l| l.age);
        newest.is_some_and(|l| {
            l.gain.set(0.0);
            true
        })
    }

    /// Cancels the take, and every layer glides out.
    pub(crate) fn clear(&mut self) {
        self.cancel();
        for l in self.layers.iter_mut().filter(|l| l.used) {
            l.gain.set(0.0);
        }
    }

    /// Renders `out` (interleaved stereo, as long as `input`) from frame `frame` on: records what
    /// `input` brings where a take runs, keeps its last glide, and plays the layers. `clock` is the
    /// desk's clock now (it changes only between renders: a message splits the render at its frame).
    pub(crate) fn render(&mut self, input: &[f64], out: &mut [f64], frame: u64, clock: &Clock) {
        self.follow(frame, clock);
        let len = input.len() / CHANNELS;
        let g = self.glide() as u64;
        let mut at = 0;
        while at < len {
            let f = frame + at as u64;
            // The frames until something changes: the first turn, the crossfade, the next turn, a take.
            let mut n = (len - at) as u64;
            if let Some(t) = self.turns.as_mut() {
                t.advance(f);
                let seam = t.end - g;
                n = n.min(match f {
                    f if f < t.start => t.start - f,
                    f if f < seam => seam - f,
                    f => t.end - f,
                });
                if f == seam {
                    self.fade.reset(1.0);
                    self.fade.set(0.0);
                }
            }
            if let Some(t) = self.take {
                if f < t.from {
                    n = n.min(t.from - f);
                } else if f == t.from {
                    self.keep_pre(t.layer);
                }
            }
            let span = at * CHANNELS..(at + n as usize) * CHANNELS;
            let x = &input[span.clone()];
            self.write(x, f);
            self.remember(x);
            self.sound(&mut out[span], f);
            self.settle();
            at += n as usize;
        }
        for o in out.chunks_exact_mut(CHANNELS) {
            let v = self.level.next_value() * self.play.next_value();
            o[0] *= v;
            o[1] *= v;
        }
    }

    /// The ring (the input's last glide of frames) becomes the `pre` of layer `k`, oldest first.
    fn keep_pre(&mut self, k: usize) {
        let (newer, older) = self.ring.split_at(self.pos * CHANNELS);
        let pre = &mut self.layers[k].pre;
        pre[..older.len()].copy_from_slice(older);
        pre[older.len()..].copy_from_slice(newer);
    }

    /// The take writes `x`, which starts at frame `f`, until it holds its frames.
    fn write(&mut self, x: &[f64], f: u64) {
        let (Some(take), Some(turns)) = (self.take, self.turns) else {
            return;
        };
        if f < take.from {
            return;
        }
        let body = &mut self.layers[take.layer].body;
        let want = turns.frames * CHANNELS;
        let k = x
            .len()
            .min(want - body.len())
            .min(body.capacity() - body.len());
        body.extend(x[..k].iter().map(|&v| v as f32));
        if body.len() == want || k < x.len() {
            self.take = None;
        }
    }

    /// Keeps `x` in the ring.
    fn remember(&mut self, mut x: &[f64]) {
        while !x.is_empty() {
            let at = self.pos * CHANNELS;
            let n = x.len().min(self.ring.len() - at);
            for (r, &v) in self.ring[at..at + n].iter_mut().zip(&x[..n]) {
                *r = v as f32;
            }
            self.pos = (self.pos + n / CHANNELS) % self.glide();
            x = &x[n..];
        }
    }

    /// The layers' sound over `out`, which starts at frame `f` and lies within one stretch of a turn
    /// (before the first, inside a turn, or inside its crossfade). Each layer's gain moves on by the
    /// span whether it is heard or not, so that a layer glides out in exactly one glide.
    fn sound(&mut self, out: &mut [f64], f: u64) {
        let (m, n) = (out.len(), out.len() / CHANNELS);
        out.fill(0.0);
        // Where the span lies: in which turn's frames, and how far into its crossfade.
        let place = self.turns.filter(|t| f >= t.start).map(|t| {
            let seam = t.end - self.glide() as u64;
            (
                t,
                (f - t.start) as usize,
                (f >= seam).then(|| (f - seam) as usize),
            )
        });
        let mut tail = [0.0; BUF];
        let mut gains = [1.0; BLOCK];
        for l in self.layers.iter_mut().filter(|l| l.used) {
            let resting = l.gain.rests_at(1.0);
            if !resting {
                gains[..n].iter_mut().for_each(|v| *v = l.gain.next_value());
            }
            let Some((t, i, seam)) = place else {
                continue;
            };
            let g = (!resting).then_some(&gains[..n]);
            if l.since <= t.start {
                let body = l.body.get(i * CHANNELS..).unwrap_or_default();
                // Inside the crossfade the turn's end goes to `tail` and what comes next to `out`.
                add(
                    if seam.is_some() {
                        &mut tail[..m]
                    } else {
                        &mut *out
                    },
                    body,
                    g,
                );
            }
            if let Some(j) = seam.filter(|_| l.since <= t.end) {
                add(out, &l.pre[j * CHANNELS..], g);
            }
        }
        if let Some((_, _, Some(_))) = place {
            mix_toward(out, &tail[..m], &mut self.fade);
        }
    }

    /// Drops every layer that has glided out; with none left and no take, the loop ends.
    fn settle(&mut self) {
        for l in self.layers.iter_mut() {
            if l.used && l.gain.rests_at(0.0) {
                l.drop_sound();
                l.gain.reset(1.0);
            }
        }
        if self.take.is_none() && self.layers.iter().all(|l| !l.used) {
            self.turns = None;
        }
    }
}

/// Adds `src` (32-bit, interleaved stereo; as much of it as there is) to `acc`, times `gains` frame
/// by frame, or as it is.
fn add(acc: &mut [f64], src: &[f32], gains: Option<&[f64]>) {
    let m = acc.len().min(src.len());
    match gains {
        None => {
            for (a, &s) in acc[..m].iter_mut().zip(&src[..m]) {
                *a += f64::from(s);
            }
        }
        Some(gains) => {
            for ((a, s), &g) in acc[..m]
                .chunks_exact_mut(CHANNELS)
                .zip(src[..m].chunks_exact(CHANNELS))
                .zip(gains)
            {
                a[0] += g * f64::from(s[0]);
                a[1] += g * f64::from(s[1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_fall_on_the_bars_of_the_clock_as_it_stood() {
        // 126 beats a minute at 48 kHz: a bar is 91 428.571... frames, so turns are 91 428 or 91 429
        // frames, and turn 7 starts on frame 640 000 exactly; a take records 91 430 frames.
        let mut c = Clock::new(48_000);
        c.set_tempo(126.0, 0);
        let mut t = Turns::new(c, 0, 0.0, 4.0);
        assert_eq!(t.frames, 91_430);
        let starts: Vec<u64> = (0..8).map(|n| t.at(n)).collect();
        assert_eq!(
            starts,
            [
                0, 91_429, 182_858, 274_286, 365_715, 457_143, 548_572, 640_000
            ]
        );
        t.advance(274_286);
        assert_eq!((t.turn, t.start, t.end), (3, 274_286, 365_715));
        // A record that lands mid-bar waits for the next bar; refused without room or with 3 bars.
        let mut l = Looper::new(240);
        assert!(!l.record(1.0, 30_000, &c));
        assert!((0..LOOP_LAYERS).all(|_| l.reserve(take_frames(8.0, 22_857.2))));
        assert!(!l.record(3.0, 30_000, &c) && !l.record(4.0, 30_000, &c));
        assert!(l.record(2.0, 30_000, &c));
        assert_eq!(l.place(), 91_429.0);
        assert!(!l.record(1.0, 30_001, &c) && !l.overdub(30_001));
        assert!(l.undo() && !l.undo());
    }
}
