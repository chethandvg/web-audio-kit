// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! One-shot sounds, for the pads and the drum machine: each sound is a track
//! of 16-bit samples at the engine's rate (loaded like a deck's, in pieces of
//! 64 KB), played from its start by a voice. A voice may wait a number of
//! frames before it sounds, so a hit lands on its exact frame inside a block.
//! A new hit of a sound that still plays fades the old voice out over the
//! glide from the frame the new one starts (a choke), so a retrigger never
//! clicks. Every voice is set up beforehand: playing requests no memory.

use crate::clock::Clock;
use crate::glide::Glide;
use crate::track::Track;

const CHANNELS: usize = 2;

#[derive(Clone, Copy, Debug)]
struct Voice {
    sound: usize,
    /// Frames since the sound's start; negative while the voice waits.
    pos: i64,
    gain: f64,
    /// 1, or gliding to 0 once a newer hit of the same sound starts.
    fade: Glide,
    active: bool,
    /// When it was started, for taking the oldest when every voice is busy.
    order: u64,
}

/// The sounds and the voices that play them.
pub(crate) struct Sampler {
    pub(crate) sounds: Vec<Track>,
    voices: Vec<Voice>,
    glide: u32,
    /// The sound that `append` fills.
    pub(crate) loading: usize,
    /// The engine frame on which the newest voice began to sound (0: none yet).
    pub(crate) started: u64,
    count: u64,
}

impl Sampler {
    /// `sounds` sounds of at most `max_samples` 16-bit samples each, played by `voices` voices.
    pub(crate) fn new(sounds: usize, voices: usize, max_samples: usize, glide: u32) -> Self {
        let idle = Voice {
            sound: 0,
            pos: 0,
            gain: 0.0,
            fade: Glide::new(1.0, glide),
            active: false,
            order: 0,
        };
        Self {
            sounds: (0..sounds).map(|_| Track::new(max_samples)).collect(),
            voices: vec![idle; voices],
            glide,
            loading: 0,
            started: 0,
            count: 0,
        }
    }

    /// No voice plays or waits to play sound `sound`: only then may it be loaded again.
    pub(crate) fn quiet(&self, sound: usize) -> bool {
        !self.voices.iter().any(|v| v.active && v.sound == sound)
    }

    /// Starts sound `sound` in `wait` frames at `gain`. A voice of the same sound that
    /// plays then fades out over the glide from that frame; one that starts on that very
    /// frame stays and the new hit is the same hit. A sound with nothing loaded plays
    /// nothing. When every voice is busy, the oldest is taken.
    pub(crate) fn start(&mut self, sound: usize, wait: u64, gain: f64) {
        if self.sounds.get(sound).is_none_or(|s| s.frames == 0) {
            return;
        }
        // Two hits of one sound on the same frame (two presses snapped to one beat) are one hit.
        let pos = -(wait.min(i64::MAX as u64) as i64);
        if self
            .voices
            .iter()
            .any(|v| v.active && v.sound == sound && v.pos == pos)
        {
            return;
        }
        for v in self
            .voices
            .iter_mut()
            .filter(|v| v.active && v.sound == sound)
        {
            // A voice that waits too ends where the new one starts: it has not sounded yet.
            let left = wait.saturating_sub(v.pos.min(0).unsigned_abs());
            v.fade.set_after(0.0, left.min(u64::from(u32::MAX)) as u32);
        }
        // There are two voices a sound, a hit and the one it fades out, so a free one is found unless
        // more hits than sounds come inside one glide; then the oldest fading voice, else the oldest.
        let at = match self.voices.iter().position(|v| !v.active) {
            Some(i) => i,
            None => (0..self.voices.len())
                .min_by_key(|&i| {
                    let v = &self.voices[i];
                    (v.fade.target() != 0.0, v.order)
                })
                .unwrap_or(0),
        };
        self.count += 1;
        self.voices[at] = Voice {
            sound,
            pos,
            gain,
            fade: Glide::new(1.0, self.glide),
            active: true,
            order: self.count,
        };
    }

    /// Silences every voice at once (the block is off and at rest: nothing is heard).
    pub(crate) fn hush(&mut self) {
        self.voices.iter_mut().for_each(|v| v.active = false);
    }

    /// Mixes the voices into `out` (interleaved stereo, overwritten), the block
    /// starting at engine frame `frame`. `window` holds the frames read from a sound.
    pub(crate) fn render(&mut self, out: &mut [f64], window: &mut [i16], frame: u64) {
        out.fill(0.0);
        let len = out.len() / CHANNELS;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            let sound = &self.sounds[v.sound];
            let skip = (v.pos.min(0).unsigned_abs() as usize).min(len);
            let from = v.pos + skip as i64;
            if skip < len {
                if v.pos <= 0 {
                    self.started = frame + skip as u64;
                }
                let ch = sound.channels.max(1);
                let n = (sound.frames as i64 - from).clamp(0, (len - skip) as i64) as usize;
                let w = &mut window[..n * ch];
                sound.window(from, w);
                let o = &mut out[skip * CHANNELS..(skip + n) * CHANNELS];
                for (f, s) in o.chunks_exact_mut(CHANNELS).zip(w.chunks_exact(ch)) {
                    let g = v.gain * v.fade.next_value() / 32768.0;
                    f[0] += g * f64::from(s[0]);
                    f[1] += g * f64::from(s[ch - 1]);
                }
                if from + n as i64 >= sound.frames as i64 || v.fade.rests_at(0.0) {
                    v.active = false;
                }
            }
            v.pos += len as i64;
        }
    }
}

/// The drum machine's sequence: four rows of sixteen steps on the desk's clock.
/// Step `k` (counted from beat 0) plays at beat `k / 4`, every odd one late by
/// `swing / 12` of a beat (up to a third of a step), on the first frame at or
/// after that time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Steps {
    pub(crate) rows: [u16; 4],
    pub(crate) swing: f64,
    pub(crate) mute: u8,
    pub(crate) fill: bool,
    /// The next step to play, counted from beat 0, and its frame.
    next: i64,
    at: i64,
    /// The clock's counts when `next` and `at` were found.
    changes: u32,
    jumps: u32,
    /// False when `next` must be found again (the block was silent, or just added).
    synced: bool,
    /// The swing changed: `next` keeps its number and takes its new frame.
    retime: bool,
    /// The step that played last (0 to 15), -1 at rest: the block's reading.
    pub(crate) now: i32,
}

/// The strength of a step: full on the beat, 0.8 between.
fn strength(step: usize) -> f64 {
    if step % 4 == 0 { 1.0 } else { 0.8 }
}

impl Steps {
    pub(crate) fn new() -> Self {
        Self {
            rows: [0; 4],
            swing: 0.0,
            mute: 0,
            fill: false,
            next: 0,
            at: 0,
            changes: 0,
            jumps: 0,
            synced: false,
            retime: false,
            now: -1,
        }
    }

    /// The beat on which step `k` plays.
    pub(crate) fn beat_of(&self, k: i64) -> f64 {
        let late = if k & 1 == 1 { self.swing / 12.0 } else { 0.0 };
        k as f64 / 4.0 + late
    }

    /// The swing changed: the next step keeps its number and takes its new frame
    /// (at once, if that has passed), so no step is skipped or played twice.
    pub(crate) fn set_swing(&mut self, swing: f64) {
        self.swing = swing;
        self.retime = true;
    }

    /// The block went silent or was just added: the next step is found from the clock again.
    pub(crate) fn rest(&mut self) {
        self.synced = false;
        self.now = -1;
    }

    /// Calls `hit(row, wait, strength)` for every row that plays on a step whose frame
    /// falls in the `len` frames from `frame`. A jump of the clock's place by half a step
    /// or more finds the next step again; a smaller one (the desk lined up with a deck)
    /// and a tempo change keep its number and give it its new frame, at once if that has
    /// passed, so a small line-up never plays a step twice or skips one.
    pub(crate) fn run(
        &mut self,
        clock: &Clock,
        frame: u64,
        len: usize,
        mut hit: impl FnMut(usize, u64, f64),
    ) {
        let small = |s: &Self| {
            let moved = clock.frame_of(s.beat_of(s.next)) - s.at;
            (moved.unsigned_abs() as f64) < clock.frames_per_beat() / 8.0
        };
        if !self.synced || (clock.jumps != self.jumps && !small(self)) {
            let mut k = (clock.beat_at(frame) * 4.0).floor() as i64 - 1;
            while clock.frame_of(self.beat_of(k)) < frame as i64 {
                k += 1;
            }
            self.next = k;
            self.synced = true;
            self.retime = true;
        }
        if self.retime || clock.changes != self.changes {
            self.at = clock.frame_of(self.beat_of(self.next)).max(frame as i64);
            (self.changes, self.jumps, self.retime) = (clock.changes, clock.jumps, false);
        }
        let end = (frame + len as u64) as i64;
        while self.at < end {
            let step = self.next.rem_euclid(16) as usize;
            for row in 0..4 {
                let plays = self.rows[row] >> step & 1 == 1 || (self.fill && row == 1);
                if plays && self.mute >> row & 1 == 0 {
                    hit(row, (self.at - frame as i64) as u64, strength(step));
                }
            }
            self.now = step as i32;
            self.next += 1;
            self.at = clock.frame_of(self.beat_of(self.next)).max(self.at + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click() -> Track {
        let mut t = Track::new(1 << 16);
        assert!(t.start(3, 1) && t.append(&[16384, 0, 0]));
        t
    }

    #[test]
    fn a_voice_starts_on_its_frame_and_a_retrigger_fades_the_old_one() {
        let mut s = Sampler::new(2, 4, 1 << 16, 8);
        s.sounds[0] = click();
        let mut window = vec![0i16; 512];
        let mut out = vec![0.0; 256];
        s.start(0, 70, 1.0);
        s.render(&mut out, &mut window, 1000);
        let hits: Vec<usize> = (0..128).filter(|&i| out[2 * i] != 0.0).collect();
        assert_eq!((hits, s.started), (vec![70], 1070));
        assert!(s.quiet(0) && s.quiet(1));
        s.start(1, 0, 1.0); // nothing loaded there: nothing plays
        assert!(s.quiet(1));
        // A long sound, hit twice: the first fades out over 8 frames from the second's start.
        let mut long = Track::new(1 << 16);
        assert!(long.start(400, 1) && long.append(&[8192; 400]));
        s.sounds[1] = long;
        s.start(1, 0, 1.0);
        s.start(1, 20, 1.0);
        s.render(&mut out, &mut window, 0);
        assert_eq!(
            (out[0], out[2 * 19], out[2 * 20]),
            (0.25, 0.25, 0.25 * (1.0 + 7.0 / 8.0))
        );
        assert_eq!(out[2 * 27], 0.25);
        assert!(!s.quiet(1));
        s.hush();
        assert!(s.quiet(1));
    }

    #[test]
    fn steps_swing_and_follow_the_clock() {
        let clock = Clock::new(48_000); // 120 bpm: a step is 6000 frames
        let mut st = Steps::new();
        st.rows[0] = 0xFFFF;
        st.set_swing(0.5);
        let mut got = Vec::new();
        for b in 0..200 {
            st.run(&clock, b * 128, 128, |row, wait, _| {
                got.push((row, b * 128 + wait))
            });
        }
        // Odd steps are late by 0.5 / 12 of a beat: 1000 frames.
        assert_eq!(&got[..4], &[(0, 0), (0, 7000), (0, 12_000), (0, 19_000)]);
        assert_eq!(st.now, 4);
    }
}
