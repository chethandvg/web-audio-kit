// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The desk's clock: its tempo and its place in beats, counted on the
//! engine's frames (the engine's one clock). The pads' snap and the drum
//! machine's steps read it, so a hit lands on the frame of its beat exactly.
//!
//! A beat `x` falls at frame `mark + (x - at) · per`, where `per` is the frames
//! per beat (60 · sample rate / tempo) and `at` the place at frame `mark`. A
//! hit "on beat x" sounds from the first whole frame at or after that time.

/// The slack under which a beat's time counts as a whole frame: the place of a
/// beat at a whole tempo in a whole sample rate is a fraction with a
/// denominator of at most 300 (`MAX_TEMPO`), so no true time lies this close
/// above a whole frame, while floating point can put a whole one a hair above.
const SLACK: f64 = 1e-6;

/// The desk's clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clock {
    sample_rate: f64,
    /// Frames per beat.
    per: f64,
    /// The tempo in beats a minute, as it was set (so a reader gets exactly the value sent).
    bpm: f64,
    /// The frame where the place was last set.
    mark: u64,
    /// The place in beats at `mark`.
    at: f64,
    /// Counts every change of the tempo or the place.
    pub(crate) changes: u32,
    /// Counts every jump of the place (a tempo change keeps the place).
    pub(crate) jumps: u32,
}

impl Clock {
    /// 120 beats a minute, at beat 0 on frame 0 (the controls' defaults).
    pub(crate) fn new(sample_rate: u32) -> Self {
        let sample_rate = f64::from(sample_rate);
        Self {
            sample_rate,
            per: 60.0 * sample_rate / 120.0,
            bpm: 120.0,
            mark: 0,
            at: 0.0,
            changes: 0,
            jumps: 0,
        }
    }

    /// The place in beats at `frame`.
    pub(crate) fn beat_at(&self, frame: u64) -> f64 {
        self.at + (frame as f64 - self.mark as f64) / self.per
    }

    /// The tempo now, in beats a minute.
    pub(crate) fn tempo(&self) -> f64 {
        self.bpm
    }

    /// Frames per beat at the tempo now.
    pub(crate) fn frames_per_beat(&self) -> f64 {
        self.per
    }

    /// The first frame at or after the time of beat `x` (negative before the engine started).
    pub(crate) fn frame_of(&self, x: f64) -> i64 {
        let t = self.mark as f64 + (x - self.at) * self.per;
        (t - SLACK).ceil() as i64
    }

    /// From frame `now` on, the desk runs at `bpm`; the place goes on from where it is.
    pub(crate) fn set_tempo(&mut self, bpm: f64, now: u64) {
        self.at = self.beat_at(now);
        self.mark = now;
        self.per = 60.0 * self.sample_rate / bpm;
        self.bpm = bpm;
        self.changes = self.changes.wrapping_add(1);
    }

    /// At frame `now` the desk is at beat `beat` (`now` may have passed: the place counts on from it).
    pub(crate) fn set_beat(&mut self, beat: f64, now: u64) {
        (self.at, self.mark) = (beat, now);
        self.changes = self.changes.wrapping_add(1);
        self.jumps = self.jumps.wrapping_add(1);
    }

    /// The first frame at or after `now` on which a whole multiple of `grid` beats falls.
    pub(crate) fn snap(&self, now: u64, grid: f64) -> u64 {
        self.snap_beat(now, grid).0
    }

    /// The first frame at or after `now` on which a whole multiple of `grid` beats falls, and
    /// that beat: the one snap rule of the pads and the looper.
    pub(crate) fn snap_beat(&self, now: u64, grid: f64) -> (u64, f64) {
        let mut k = (self.beat_at(now) / grid).floor() - 1.0;
        loop {
            let f = self.frame_of(k * grid);
            if f >= now as i64 {
                return (f as u64, k * grid);
            }
            k += 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_fall_on_their_frames() {
        let mut c = Clock::new(48_000);
        assert_eq!(
            (c.frame_of(0.0), c.frame_of(1.0), c.frame_of(0.25)),
            (0, 24_000, 6000)
        );
        assert_eq!(c.snap(1, 1.0), 24_000);
        assert_eq!(c.snap(24_000, 1.0), 24_000);
        assert_eq!(c.snap(24_001, 0.25), 30_000);
        assert_eq!(c.snap_beat(24_001, 4.0), (96_000, 4.0));
        // 128 beats a minute at 44.1 kHz: a beat is 20671.875 frames, so beat 1 sounds from frame 20672.
        let mut d = Clock::new(44_100);
        d.set_tempo(128.0, 0);
        assert_eq!((d.frame_of(1.0), d.frame_of(8.0)), (20_672, 165_375));
        // A tempo change keeps the place; a beat set moves it.
        c.set_tempo(60.0, 12_000);
        assert_eq!((c.beat_at(12_000), c.frame_of(1.0)), (0.5, 36_000));
        c.set_beat(3.0, 50_000);
        assert_eq!((c.frame_of(4.0), c.jumps, c.changes), (98_000, 1, 2));
    }
}
