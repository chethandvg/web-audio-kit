// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The glide that every on/off switch, gain and transport of the engine uses:
//! mixing-core's `Ramp` (the one 5 ms glide of every processor in the project)
//! with a wait added, which the engine needs and mixing-core does not.

use crate::engine::CHANNELS;
use mixing_core::Ramp;

/// The glide time in frames at `sample_rate`: mixing-core's `ramp_frames`
/// (`RAMP_SECONDS`, 5 ms, rounded), 240 frames at 48 kHz, 221 at 44.1 kHz; 1
/// for a rate mixing-core refuses (an engine refuses it too).
pub fn glide_frames(sample_rate: u32) -> u32 {
    mixing_core::ramp_frames(sample_rate).unwrap_or(1)
}

/// mixing-core's `Ramp`, which can first hold its value for a number of frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Glide {
    ramp: Ramp,
    /// Frames to wait before the glide starts moving.
    wait: u32,
}

impl Glide {
    /// A glide resting at `value`, moving over `len` frames (at least 1).
    pub(crate) fn new(value: f64, len: u32) -> Self {
        Self {
            ramp: Ramp::new(value, len),
            wait: 0,
        }
    }

    /// Move from the current value to `target`.
    pub(crate) fn set(&mut self, target: f64) {
        if target != self.ramp.target() {
            self.ramp.set(target);
            self.wait = 0;
        }
    }

    /// Move to `target` after holding the current value for `wait` frames.
    pub(crate) fn set_after(&mut self, target: f64, wait: u32) {
        self.ramp.reset(self.ramp.value());
        self.ramp.set(target);
        self.wait = wait;
    }

    /// Jump to `value` at once.
    pub(crate) fn reset(&mut self, value: f64) {
        self.ramp.reset(value);
        self.wait = 0;
    }

    /// The value for the next frame.
    #[inline]
    pub(crate) fn next_value(&mut self) -> f64 {
        if self.wait > 0 {
            self.wait -= 1;
            self.ramp.value()
        } else {
            self.ramp.next_value()
        }
    }

    /// Where the glide is going.
    pub(crate) fn target(&self) -> f64 {
        self.ramp.target()
    }

    /// Frames until the glide sits on its target.
    pub(crate) fn left(&self) -> u32 {
        self.wait + self.ramp.left()
    }

    /// True when the value sits on `v` and is not moving.
    pub(crate) fn rests_at(&self, v: f64) -> bool {
        self.wait == 0 && self.ramp.steady() && self.ramp.value() == v
    }
}

/// Moves interleaved stereo `out` toward `other` frame by frame by the glide's
/// share (0 keeps `out`, 1 gives `other`): the engine's one crossfade, for a
/// deck's wrap and its stage, and for the end of a looper's turn.
pub(crate) fn mix_toward(out: &mut [f64], other: &[f64], glide: &mut Glide) {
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
        // A glide that waits starts from where the value is, even towards the target it had.
        g.set(0.5);
        g.next_value();
        g.set_after(0.5, 1);
        assert_eq!(
            (g.left(), g.next_value(), g.next_value()),
            (5, 0.875, 0.78125)
        );
    }
}
