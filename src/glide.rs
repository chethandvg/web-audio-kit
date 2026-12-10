// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The glide that every on/off switch, gain and transport of the engine uses.
//!
//! mixing-core glides its own controls the same way (a straight line over
//! `RAMP_SECONDS`, counted in frames) but keeps that glide private, and it has
//! no gain processor of its own yet. So the engine has this small one, with
//! mixing-core's time: one glide time for every control in the project.
//! It repeats mixing-core's private `Ramp` and `ramp_frames`, with a wait
//! added. Open item: mixing maths 0.2 (the next wave) will export its ramp;
//! then this file uses it and keeps only the wait (README, "Open items").

/// The glide time in frames at `sample_rate`: `RAMP_SECONDS` (5 ms) rounded, at least 1.
/// 240 frames at 48 kHz, 221 at 44.1 kHz.
pub fn glide_frames(sample_rate: u32) -> u32 {
    (f64::from(sample_rate) * mixing_core::RAMP_SECONDS)
        .round()
        .max(1.0) as u32
}

/// A value that moves in a straight line to each new target over a fixed
/// number of frames and then sits exactly on it. It counts frames, not blocks,
/// so the sound does not depend on how the stream is cut into blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glide {
    value: f64,
    target: f64,
    step: f64,
    left: u32,
    /// Frames to wait before the glide starts moving.
    wait: u32,
    len: u32,
}

impl Glide {
    /// A glide resting at `value`, moving over `len` frames (at least 1).
    pub(crate) fn new(value: f64, len: u32) -> Self {
        Self {
            value,
            target: value,
            step: 0.0,
            left: 0,
            wait: 0,
            len: len.max(1),
        }
    }

    /// Move from the current value to `target`.
    pub(crate) fn set(&mut self, target: f64) {
        if target == self.target {
            return;
        }
        self.target = target;
        self.step = (target - self.value) / f64::from(self.len);
        (self.left, self.wait) = (self.len, 0);
    }

    /// Move to `target` after holding the current value for `wait` frames.
    pub(crate) fn set_after(&mut self, target: f64, wait: u32) {
        self.target = f64::NAN;
        self.set(target);
        self.wait = wait;
    }

    /// Jump to `value` at once.
    pub(crate) fn reset(&mut self, value: f64) {
        (self.value, self.target, self.left, self.wait) = (value, value, 0, 0);
    }

    /// The value for the next frame.
    #[inline]
    pub(crate) fn next_value(&mut self) -> f64 {
        if self.wait > 0 {
            self.wait -= 1;
        } else if self.left > 0 {
            self.left -= 1;
            self.value = if self.left == 0 {
                self.target
            } else {
                self.value + self.step
            };
        }
        self.value
    }

    /// Where the glide is going.
    pub(crate) fn target(&self) -> f64 {
        self.target
    }

    /// Frames until the glide sits on its target.
    pub(crate) fn left(&self) -> u32 {
        self.wait + self.left
    }

    /// True when the value sits on `v` and is not moving.
    pub(crate) fn rests_at(&self, v: f64) -> bool {
        self.left == 0 && self.wait == 0 && self.value == v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_ends_exactly_on_its_target() {
        assert_eq!((glide_frames(48_000), glide_frames(44_100)), (240, 221));
        let mut g = Glide::new(0.0, 4);
        g.set(1.0);
        let v: Vec<f64> = (0..6).map(|_| g.next_value()).collect();
        assert_eq!(v, [0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
        assert!(g.rests_at(1.0));
        g.set(0.3);
        assert_eq!((g.left(), g.target()), (4, 0.3));
        g.reset(0.0);
        assert!(g.rests_at(0.0));
        g.set_after(1.0, 2);
        assert_eq!(g.left(), 6);
        let v: Vec<f64> = (0..7).map(|_| g.next_value()).collect();
        assert_eq!(v, [0.0, 0.0, 0.25, 0.5, 0.75, 1.0, 1.0]);
    }
}
